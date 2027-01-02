//! Structured execution proof and 6-state control evidence model.
//!
//! Evidence strictly distinguishes `Requested`, `Supported`, `Configured`,
//! `Enforced`, `Verified`, and `Observed` — never collapsing them into one bool.

use crate::core::capability::CapabilityEvidence;
use crate::core::error::{ExecutionError, Result};
use crate::core::identity::ExecutionIdentity;
use crate::core::instance::ExitStatus;
use crate::core::policy::ExecutionPolicy;
use crate::core::resource::{ResourceAccounting, ResourceBudget};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Schema version for `ExecutionProof` JSON records.
pub const PROOF_SCHEMA_VERSION: &str = "nexus.proof/v1";

/// Distinct evidence state for any security, isolation, or resource control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlState {
    Requested,
    Supported,
    Configured,
    Enforced,
    Verified,
    Observed,
}

/// Per-control evidence entry recorded in an `ExecutionProof`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlEvidence {
    pub control: String,
    pub state: ControlState,
    pub detail: Option<String>,
}

impl ControlEvidence {
    pub fn new(control: impl Into<String>, state: ControlState, detail: Option<String>) -> Self {
        Self {
            control: control.into(),
            state,
            detail,
        }
    }
}

/// Complete, JSON-serializable evidence record produced for an execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionProof {
    pub schema_version: String,
    pub execution_identity: ExecutionIdentity,
    pub backend_identity: String,
    pub host_platform: String,
    pub runtime_version: String,
    pub requested_policy: ExecutionPolicy,
    pub enforced_policy: ExecutionPolicy,
    pub capability_evidence: Vec<CapabilityEvidence>,
    pub controls: Vec<ControlEvidence>,
    pub resource_limits: ResourceBudget,
    pub observed_accounting: ResourceAccounting,
    pub started_at_unix_ms: Option<u64>,
    pub ended_at_unix_ms: Option<u64>,
    pub exit_status: Option<ExitStatus>,
    pub termination_reason: Option<String>,
    pub cleanup_result: Option<String>,
    pub artifact_hashes: BTreeMap<String, String>,
    pub security_events: Vec<String>,
}

impl ExecutionProof {
    /// Serializes this proof to formatted JSON.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| ExecutionError::BackendError(format!("proof serialization failed: {e}")))
    }

    /// Deserializes a proof from JSON.
    pub fn from_json(json: &str) -> Result<Self> {
        serde_json::from_str(json)
            .map_err(|e| ExecutionError::BackendError(format!("proof deserialization failed: {e}")))
    }

    /// Binds a named artifact digest (e.g. binary, input, model) into this proof's
    /// sorted `artifact_hashes` provenance map.
    pub fn bind_artifact(&mut self, name: impl Into<String>, digest: impl Into<String>) {
        self.artifact_hashes.insert(name.into(), digest.into());
    }

    /// Computes a deterministic SHA-256 provenance digest (`sha256:<hex>`) binding
    /// schema version, execution identity, backend, platform, runtime version,
    /// requested/enforced policies, resource limits, exit status, and artifact hashes.
    pub fn provenance_digest(&self) -> Result<String> {
        use sha2::{Digest, Sha256};

        #[derive(Serialize)]
        struct CanonicalProvenance<'a> {
            schema_version: &'a str,
            execution_identity: &'a ExecutionIdentity,
            backend_identity: &'a str,
            host_platform: &'a str,
            runtime_version: &'a str,
            requested_policy: &'a ExecutionPolicy,
            enforced_policy: &'a ExecutionPolicy,
            resource_limits: &'a ResourceBudget,
            exit_status: &'a Option<ExitStatus>,
            artifact_hashes: &'a BTreeMap<String, String>,
        }

        let canonical = CanonicalProvenance {
            schema_version: &self.schema_version,
            execution_identity: &self.execution_identity,
            backend_identity: &self.backend_identity,
            host_platform: &self.host_platform,
            runtime_version: &self.runtime_version,
            requested_policy: &self.requested_policy,
            enforced_policy: &self.enforced_policy,
            resource_limits: &self.resource_limits,
            exit_status: &self.exit_status,
            artifact_hashes: &self.artifact_hashes,
        };
        let bytes = serde_json::to_vec(&canonical).map_err(|e| {
            ExecutionError::BackendError(format!("provenance serialization failed: {e}"))
        })?;
        let digest = Sha256::digest(&bytes);
        Ok(format!("sha256:{}", hex::encode(digest)))
    }

    /// Verifies that this proof's computed provenance digest matches `expected`.
    pub fn verify_provenance_digest(&self, expected: &str) -> Result<bool> {
        let actual = self.provenance_digest()?;
        Ok(actual == expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proof() -> ExecutionProof {
        let mut proof = ExecutionProof {
            schema_version: PROOF_SCHEMA_VERSION.to_string(),
            execution_identity: ExecutionIdentity {
                schema_version: PROOF_SCHEMA_VERSION.to_string(),
                digest: "0000000000000000000000000000000000000000000000000000000000000001"
                    .to_string(),
            },
            backend_identity: "linux-native".to_string(),
            host_platform: "linux-x86_64".to_string(),
            runtime_version: "0.1.0".to_string(),
            requested_policy: ExecutionPolicy::default(),
            enforced_policy: ExecutionPolicy::default(),
            capability_evidence: vec![],
            controls: vec![],
            resource_limits: ResourceBudget::default(),
            observed_accounting: ResourceAccounting::default(),
            started_at_unix_ms: Some(1_000),
            ended_at_unix_ms: Some(2_000),
            exit_status: Some(ExitStatus {
                code: Some(0),
                signal: None,
            }),
            termination_reason: None,
            cleanup_result: Some("clean".to_string()),
            artifact_hashes: BTreeMap::new(),
            security_events: vec![],
        };
        proof.bind_artifact("binary", "sha256:abcd");
        proof
    }

    #[test]
    fn provenance_digest_is_deterministic_and_survives_json_roundtrip() {
        let proof = sample_proof();
        let d1 = proof.provenance_digest().expect("digest 1");
        assert!(d1.starts_with("sha256:"));

        let json = proof.to_json().expect("serialize");
        let parsed = ExecutionProof::from_json(&json).expect("deserialize");
        assert!(parsed.verify_provenance_digest(&d1).expect("verify"));
    }

    #[test]
    fn provenance_digest_detects_tampering() {
        let proof = sample_proof();
        let original = proof.provenance_digest().expect("original digest");

        let mut tampered_backend = proof.clone();
        tampered_backend.backend_identity = "spoofed-backend".to_string();
        assert!(!tampered_backend
            .verify_provenance_digest(&original)
            .expect("verify tampered backend"));

        let mut tampered_artifact = proof.clone();
        tampered_artifact.bind_artifact("binary", "sha256:deadbeef");
        assert!(!tampered_artifact
            .verify_provenance_digest(&original)
            .expect("verify tampered artifact"));

        let mut tampered_exit = proof;
        tampered_exit.exit_status = Some(ExitStatus {
            code: Some(1),
            signal: None,
        });
        assert!(!tampered_exit
            .verify_provenance_digest(&original)
            .expect("verify tampered exit"));
    }
}
