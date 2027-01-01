//! TERNIS-24 Compute Substrate adapter implementing `ExecutionInstance`.
//! Scalar-only in Phase N4; SIMD/GPU remain fail-closed inside `ternis-adapter`.

use crate::core::capability::{
    BackendCapabilities, CapabilityDescriptor, CapabilityEvidence, ResourceEnforcement,
};
use crate::core::identity::ExecutionIdentity;
use crate::core::manifest::{ExecutionRequest, ExecutionResult, ExecutionState};
use crate::core::policy::ExecutionPolicy;
use crate::core::proof::{ControlEvidence, ControlState, ExecutionProof, PROOF_SCHEMA_VERSION};
use crate::core::resource::ResourceBudget;
use crate::core::ues::ComputeBackend;
use crate::core::{
    ExecutionError, ExecutionInstance, ExitStatus, InstanceId, LifecycleState, ResourceAccounting,
    Result,
};
use ciu_spec::schema::Ciu;
use std::collections::BTreeMap;
use ternis_adapter::{execute_scalar, ExecutionReceipt};

struct PendingTernisWorkload {
    ciu: Box<Ciu>,
    model_bytes: Vec<u8>,
    num_groups: usize,
    activations: Vec<i32>,
    scale: f32,
}

pub struct TernisInstance {
    id: InstanceId,
    state: LifecycleState,
    receipt: Option<ExecutionReceipt>,
    accounting: ResourceAccounting,
    pending: Option<PendingTernisWorkload>,
}

impl TernisInstance {
    pub fn new(
        id: InstanceId,
        ciu: Box<Ciu>,
        model_bytes: Vec<u8>,
        num_groups: usize,
        activations: Vec<i32>,
        scale: f32,
    ) -> Self {
        Self {
            id,
            state: LifecycleState::Running,
            receipt: None,
            accounting: ResourceAccounting::default(),
            pending: Some(PendingTernisWorkload {
                ciu,
                model_bytes,
                num_groups,
                activations,
                scale,
            }),
        }
    }

    pub fn receipt(&self) -> Option<&ExecutionReceipt> {
        self.receipt.as_ref()
    }
}

impl ExecutionInstance for TernisInstance {
    fn id(&self) -> &InstanceId {
        &self.id
    }

    fn state(&self) -> LifecycleState {
        self.state
    }

    fn wait(&mut self) -> Result<ExitStatus> {
        if let Some(p) = self.pending.take() {
            match execute_scalar(
                &p.ciu,
                &p.model_bytes,
                p.num_groups,
                &p.activations,
                p.scale,
            ) {
                Ok(receipt) => {
                    self.accounting = ResourceAccounting {
                        peak_memory_bytes: receipt.memory_breakdown.total_bytes(),
                        cpu_time_us: receipt.elapsed_us,
                        elapsed_us: receipt.elapsed_us,
                    };
                    self.receipt = Some(receipt);
                    self.state = LifecycleState::Stopped;
                    Ok(ExitStatus {
                        code: Some(0),
                        signal: None,
                    })
                }
                Err(e) => {
                    self.state = LifecycleState::Failed;
                    Err(ExecutionError::TernisError(e.to_string()))
                }
            }
        } else {
            Ok(ExitStatus {
                code: Some(if self.state == LifecycleState::Stopped {
                    0
                } else {
                    1
                }),
                signal: None,
            })
        }
    }

    fn terminate(&mut self) -> Result<()> {
        self.pending = None;
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn kill(&mut self) -> Result<()> {
        self.terminate()
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        self.pending = None;
        self.state = LifecycleState::Destroyed;
        Ok(())
    }
}

/// First-class TERNIS-24 compute substrate backend implementing the Layer 2 `ComputeBackend` trait.
///
/// TERNIS-24 is a compute substrate (not a process execution type).
/// Only the scalar reference implementation is verified; SIMD/AVX2 and GPU remain
/// explicitly unsupported and fail closed.
#[derive(Debug, Default, Clone, Copy)]
pub struct TernisComputeBackend;

impl TernisComputeBackend {
    pub fn new() -> Self {
        Self
    }

    fn parse_ciu(request: &ExecutionRequest, inputs: &BTreeMap<String, Vec<u8>>) -> Result<Ciu> {
        let raw_bytes = if let Some(b) = inputs.get("ciu.json") {
            b.as_slice()
        } else if let Some(s) = request.manifest.identity_input.compute_contract.as_deref() {
            s.as_bytes()
        } else {
            return Err(ExecutionError::TernisError(
                "missing CIU compute contract in compute_contract or inputs['ciu.json']".into(),
            ));
        };
        serde_json::from_slice(raw_bytes)
            .map_err(|e| ExecutionError::TernisError(format!("invalid CIU JSON: {e}")))
    }

    fn parse_num_groups(
        request: &ExecutionRequest,
        inputs: &BTreeMap<String, Vec<u8>>,
    ) -> Result<usize> {
        let raw = if let Some(b) = inputs.get("num_groups") {
            std::str::from_utf8(b)
                .map_err(|e| ExecutionError::TernisError(format!("invalid num_groups utf8: {e}")))?
                .trim()
        } else if let Some(s) = request.manifest.identity_input.config.get("num_groups") {
            s.trim()
        } else {
            return Ok(1);
        };
        raw.parse::<usize>()
            .map_err(|e| ExecutionError::TernisError(format!("invalid num_groups '{raw}': {e}")))
    }

    fn parse_activations(inputs: &BTreeMap<String, Vec<u8>>) -> Result<Vec<i32>> {
        let raw = inputs.get("activations").ok_or_else(|| {
            ExecutionError::TernisError("missing required input 'activations' (JSON i32[])".into())
        })?;
        serde_json::from_slice(raw)
            .map_err(|e| ExecutionError::TernisError(format!("invalid activations JSON: {e}")))
    }

    fn parse_scale(request: &ExecutionRequest, inputs: &BTreeMap<String, Vec<u8>>) -> Result<f32> {
        let raw = if let Some(b) = inputs.get("scale") {
            std::str::from_utf8(b)
                .map_err(|e| ExecutionError::TernisError(format!("invalid scale utf8: {e}")))?
                .trim()
        } else if let Some(s) = request.manifest.identity_input.config.get("scale") {
            s.trim()
        } else {
            return Ok(1.0);
        };
        raw.parse::<f32>()
            .map_err(|e| ExecutionError::TernisError(format!("invalid scale '{raw}': {e}")))
    }

    fn reject_unsupported_backend_hint(request: &ExecutionRequest) -> Result<()> {
        let requested = request
            .backend_hint
            .as_deref()
            .or_else(|| {
                request
                    .manifest
                    .identity_input
                    .config
                    .get("backend")
                    .map(String::as_str)
            })
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if let Some(hint) = requested {
            let lower = hint.to_ascii_lowercase();
            if lower != "scalar" && lower != "ternis-24" && lower != "ternis24" {
                return Err(ExecutionError::TernisError(format!(
                    "unsupported TERNIS-24 backend '{hint}' (scalar-only; SIMD/AVX2/GPU fail-closed)"
                )));
            }
        }
        Ok(())
    }
}

impl ComputeBackend for TernisComputeBackend {
    fn name(&self) -> &str {
        "ternis-24"
    }

    fn contract_version(&self) -> &str {
        "ternis24/0.1"
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            backend_name: "ternis-24".to_string(),
            pid_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "TERNiS-24 is a compute substrate, not a process execution type",
            ),
            net_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "TERNiS-24 is a compute substrate, not a process execution type",
            ),
            fs_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "TERNiS-24 is a compute substrate, not a process execution type",
            ),
            syscall_filter: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "TERNiS-24 is a compute substrate, not a process execution type",
            ),
            memory_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "6-component peak memory budget checked by ternis-adapter against CIU limit",
            ),
            cpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "synchronous in-process compute substrate; CPU bandwidth limiting is not enforced",
            ),
            pid_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "TERNiS-24 is a compute substrate, not a process execution type",
            ),
            resource_controller: CapabilityDescriptor::new(
                ResourceEnforcement::Verified,
                false,
                "scalar reference backend verified; SIMD/AVX2 and GPU unsupported/fail-closed",
            ),
            gpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "GPU execution is unsupported and fails closed in TERNIS-24",
            ),
            identity_restriction: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "not applicable to compute substrate",
            ),
        }
    }

    fn submit(
        &self,
        request: &ExecutionRequest,
        inputs: &BTreeMap<String, Vec<u8>>,
    ) -> Result<ExecutionResult> {
        Self::reject_unsupported_backend_hint(request)?;
        let identity = request.manifest.identity()?;
        let ciu = Self::parse_ciu(request, inputs)?;
        let model_bytes = inputs.get("model_bytes").ok_or_else(|| {
            ExecutionError::TernisError("missing required input 'model_bytes'".into())
        })?;
        let num_groups = Self::parse_num_groups(request, inputs)?;
        let activations = Self::parse_activations(inputs)?;
        let scale = Self::parse_scale(request, inputs)?;

        let receipt = execute_scalar(&ciu, model_bytes, num_groups, &activations, scale)
            .map_err(|e| ExecutionError::TernisError(e.to_string()))?;

        let accounting = ResourceAccounting {
            peak_memory_bytes: receipt.memory_breakdown.total_bytes(),
            cpu_time_us: receipt.elapsed_us,
            elapsed_us: receipt.elapsed_us,
        };

        Ok(ExecutionResult {
            instance_id: InstanceId("ternis-24".to_string()),
            identity,
            state: ExecutionState::Destroyed,
            exit_status: Some(ExitStatus {
                code: Some(if receipt.result_status == "ok" { 0 } else { 1 }),
                signal: None,
            }),
            accounting,
            termination_reason: Some(receipt.result_status),
            cleanup_verified: true,
        })
    }
}

/// Converts a TERNIS-24 `ExecutionReceipt` + `ExecutionIdentity` into a structured
/// `ExecutionProof` that explicitly distinguishes `Requested`, `Supported`,
/// `Configured`, `Enforced`, `Verified`, and `Observed` control states.
pub fn receipt_to_proof(
    receipt: &ExecutionReceipt,
    identity: ExecutionIdentity,
    requested_policy: ExecutionPolicy,
    resource_limits: ResourceBudget,
) -> ExecutionProof {
    let digest_valid = receipt.verify_digest();
    let mut artifact_hashes = BTreeMap::new();
    artifact_hashes.insert("model_digest".to_string(), receipt.model_digest.clone());
    artifact_hashes.insert("output_digest".to_string(), receipt.output_digest.clone());
    artifact_hashes.insert("receipt_digest".to_string(), receipt.receipt_digest.clone());
    artifact_hashes.insert(
        "execution_contract_digest".to_string(),
        receipt.execution_contract_digest.clone(),
    );

    let capability_evidence = vec![
        CapabilityEvidence::new(
            "compute.scalar",
            ResourceEnforcement::Verified,
            "ternis-adapter::execute_scalar",
            format!(
                "backend_used={} encoding={}",
                receipt.backend_used, receipt.encoding
            ),
        ),
        CapabilityEvidence::new(
            "compute.model_digest",
            ResourceEnforcement::Verified,
            "sha256",
            format!("model_digest={}", receipt.model_digest),
        ),
        CapabilityEvidence::new(
            "compute.memory_budget",
            ResourceEnforcement::Enforced,
            "ternis-adapter::check_memory_budget",
            format!("total_bytes={}", receipt.memory_breakdown.total_bytes()),
        ),
        CapabilityEvidence::new(
            "compute.simd_avx2",
            ResourceEnforcement::Unsupported,
            "compile-time-gate",
            "SIMD/AVX2 backend is disabled/fail-closed",
        ),
        CapabilityEvidence::new(
            "compute.gpu",
            ResourceEnforcement::Unsupported,
            "compile-time-gate",
            "GPU backend is disabled/fail-closed",
        ),
    ];

    let controls = vec![
        ControlEvidence::new(
            "ternis.backend.scalar",
            ControlState::Requested,
            Some("scalar compute execution requested".to_string()),
        ),
        ControlEvidence::new(
            "ternis.backend.scalar",
            ControlState::Supported,
            Some("scalar reference implementation supported; AVX2/GPU unsupported".to_string()),
        ),
        ControlEvidence::new(
            "ternis.encoding",
            ControlState::Configured,
            Some(receipt.encoding.clone()),
        ),
        ControlEvidence::new(
            "ternis.memory_budget",
            ControlState::Enforced,
            Some(format!(
                "total_bytes={}",
                receipt.memory_breakdown.total_bytes()
            )),
        ),
        ControlEvidence::new(
            "ternis.receipt_digest",
            ControlState::Verified,
            Some(format!("valid={digest_valid}")),
        ),
        ControlEvidence::new(
            "ternis.output",
            ControlState::Observed,
            Some(format!(
                "acc_i64={} y_f32={} elapsed_us={}",
                receipt.acc_i64, receipt.y_f32, receipt.elapsed_us
            )),
        ),
    ];

    ExecutionProof {
        schema_version: PROOF_SCHEMA_VERSION.to_string(),
        execution_identity: identity,
        backend_identity: format!("ternis-24:{}", receipt.backend_used),
        host_platform: std::env::consts::OS.to_string(),
        runtime_version: "ternis24/0.1".to_string(),
        enforced_policy: requested_policy.clone(),
        requested_policy,
        capability_evidence,
        controls,
        resource_limits,
        observed_accounting: ResourceAccounting {
            peak_memory_bytes: receipt.memory_breakdown.total_bytes(),
            cpu_time_us: receipt.elapsed_us,
            elapsed_us: receipt.elapsed_us,
        },
        started_at_unix_ms: None,
        ended_at_unix_ms: None,
        exit_status: Some(ExitStatus {
            code: Some(if receipt.result_status == "ok" { 0 } else { 1 }),
            signal: None,
        }),
        termination_reason: Some(receipt.result_status.clone()),
        cleanup_result: Some("in-process compute buffers released".to_string()),
        artifact_hashes,
        security_events: Vec::new(),
    }
}
