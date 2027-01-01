//! OCI runtime adapter (`runc` / `crun`).
//!
//! Translates NEXUS Ω `SpawnRequest` / `ResourceBudget` / `ExecutionPolicy`
//! into OCI runtime bundle `config.json` specs and probes an installed OCI
//! runtime binary. Does NOT require Docker Engine and does NOT fake execution.

use crate::core::backend::{PlatformBackend, SpawnRequest, WorkloadSpec};
use crate::core::capability::{BackendCapabilities, CapabilityDescriptor, ResourceEnforcement};
use crate::core::error::{ExecutionError, Result};
use crate::core::instance::ExecutionInstance;
use crate::core::policy::validate_policy;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OciRuntimeInfo {
    pub binary_path: PathBuf,
    pub runtime_name: String,
    pub version_output: String,
}

#[derive(Debug, Clone)]
pub struct OCIBackend {
    runtime_info: Option<OciRuntimeInfo>,
}

impl OCIBackend {
    /// Discover an installed OCI runtime (`runc`, then `crun`) in `PATH` and
    /// probe its `--version` output.
    pub fn discover() -> Self {
        for candidate in ["runc", "crun"] {
            if let Some(path) = find_in_path(candidate) {
                if let Some(info) = probe_runtime(&path) {
                    return Self {
                        runtime_info: Some(info),
                    };
                }
            }
        }
        Self { runtime_info: None }
    }

    /// Construct an `OCIBackend` targeting an explicit binary path.
    /// If the binary does not exist or fails `--version`, the backend reports
    /// itself as unavailable (`Unsupported`).
    pub fn with_binary(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let runtime_info = probe_runtime(&path);
        Self { runtime_info }
    }

    pub fn runtime_info(&self) -> Option<&OciRuntimeInfo> {
        self.runtime_info.as_ref()
    }

    pub fn is_available(&self) -> bool {
        self.runtime_info.is_some()
    }

    /// Create an OCI bundle directory and write `config.json` translating the
    /// given `SpawnRequest` into an OCI runtime spec.
    pub fn create_bundle(
        bundle_dir: &Path,
        req: &SpawnRequest,
        rootfs_path: &str,
    ) -> Result<PathBuf> {
        let spec = generate_oci_config(req, rootfs_path)?;
        std::fs::create_dir_all(bundle_dir).map_err(|e| {
            ExecutionError::BackendError(format!(
                "failed to create OCI bundle directory '{}': {e}",
                bundle_dir.display()
            ))
        })?;
        let config_path = bundle_dir.join("config.json");
        let serialized = serde_json::to_string_pretty(&spec).map_err(|e| {
            ExecutionError::BackendError(format!("failed to serialize OCI config.json: {e}"))
        })?;
        std::fs::write(&config_path, serialized).map_err(|e| {
            ExecutionError::BackendError(format!(
                "failed to write OCI config.json '{}': {e}",
                config_path.display()
            ))
        })?;
        Ok(config_path)
    }
}

impl Default for OCIBackend {
    fn default() -> Self {
        Self::discover()
    }
}

impl PlatformBackend for OCIBackend {
    fn name(&self) -> &'static str {
        "oci"
    }

    fn capabilities(&self) -> BackendCapabilities {
        match &self.runtime_info {
            Some(info) => {
                let note = format!(
                    "OCI runtime '{}' discovered at {} (execution requires prepared rootfs bundle)",
                    info.runtime_name,
                    info.binary_path.display()
                );
                let has_seccomp =
                    info.version_output.contains("libseccomp") || info.runtime_name == "crun";
                let seccomp_cap = if has_seccomp {
                    CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        format!("{note}; seccomp support reported by runtime"),
                    )
                } else {
                    CapabilityDescriptor::new(
                        ResourceEnforcement::Unsupported,
                        false,
                        "runtime did not report libseccomp support",
                    )
                };
                BackendCapabilities {
                    backend_name: "oci".into(),
                    pid_isolation: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    net_isolation: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    fs_isolation: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    syscall_filter: seccomp_cap,
                    memory_limit: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    cpu_limit: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    pid_limit: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    resource_controller: CapabilityDescriptor::new(
                        ResourceEnforcement::BestEffort,
                        false,
                        &note,
                    ),
                    gpu_limit: CapabilityDescriptor::new(
                        ResourceEnforcement::Unsupported,
                        false,
                        "GPU enforcement is not implemented in OCIBackend",
                    ),
                    identity_restriction: CapabilityDescriptor::new(
                        ResourceEnforcement::Unsupported,
                        false,
                        "identity restriction delegated to OCI runtime",
                    ),
                }
            }
            None => {
                let reason = "OCI runtime (runc/crun) not found or failed version probe";
                let unsupported =
                    || CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, reason);
                BackendCapabilities {
                    backend_name: "oci".into(),
                    pid_isolation: unsupported(),
                    net_isolation: unsupported(),
                    fs_isolation: unsupported(),
                    syscall_filter: unsupported(),
                    memory_limit: unsupported(),
                    cpu_limit: unsupported(),
                    pid_limit: unsupported(),
                    resource_controller: unsupported(),
                    gpu_limit: unsupported(),
                    identity_restriction: unsupported(),
                }
            }
        }
    }

    fn validate(&self, req: &SpawnRequest) -> Result<()> {
        if !self.is_available() {
            return Err(ExecutionError::UnsupportedCapability(
                "OCI runtime (runc/crun) not available on this host".into(),
            ));
        }
        if !matches!(req.workload, WorkloadSpec::Native { .. }) {
            return Err(ExecutionError::UnsupportedCapability(
                "OCIBackend only supports native process workloads".into(),
            ));
        }
        validate_policy(&self.capabilities(), &req.policy, &req.budget)
    }

    fn spawn(&self, req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>> {
        self.validate(&req)?;
        Err(ExecutionError::UnsupportedCapability(
            "OCIBackend::spawn requires a prepared rootfs bundle via create_bundle(); \
             direct spawning is not faked"
                .into(),
        ))
    }
}

/// Generate an OCI runtime `config.json` document from a `SpawnRequest`.
pub fn generate_oci_config(req: &SpawnRequest, rootfs_path: &str) -> Result<Value> {
    let (executable, args, pid_ns, net_ns, no_new_privs) = match &req.workload {
        WorkloadSpec::Native {
            executable,
            args,
            pid_namespace,
            net_namespace,
            no_new_privs,
            ..
        } => (
            executable,
            args,
            *pid_namespace,
            *net_namespace,
            *no_new_privs,
        ),
        WorkloadSpec::TernisScalar { .. } => {
            return Err(ExecutionError::UnsupportedCapability(
                "OCIBackend cannot generate OCI config.json for TernisScalar workloads".into(),
            ));
        }
    };

    let mut process_args = Vec::with_capacity(1 + args.len());
    process_args.push(executable.clone());
    process_args.extend(args.iter().cloned());

    let mut rlimits = Vec::new();
    if let Some(mem) = req.budget.memory_max_bytes {
        rlimits.push(json!({
            "type": "RLIMIT_AS",
            "hard": mem,
            "soft": mem,
        }));
    }
    if let Some(cpu_secs) = req.budget.cpu_time_seconds {
        rlimits.push(json!({
            "type": "RLIMIT_CPU",
            "hard": cpu_secs,
            "soft": cpu_secs,
        }));
    }

    let mut namespaces = vec![
        json!({ "type": "mount" }),
        json!({ "type": "ipc" }),
        json!({ "type": "uts" }),
    ];
    if pid_ns || req.policy.require_pid_isolation {
        namespaces.push(json!({ "type": "pid" }));
    }
    if net_ns || req.policy.require_net_isolation {
        namespaces.push(json!({ "type": "network" }));
    }

    let mut resources = serde_json::Map::new();
    if let Some(hard_mem) = req.budget.hard_memory_max_bytes {
        resources.insert("memory".into(), json!({ "limit": hard_mem }));
    }
    if let (Some(quota), Some(period)) = (req.budget.cpu_quota_us, req.budget.cpu_period_us) {
        resources.insert("cpu".into(), json!({ "quota": quota, "period": period }));
    }
    if let Some(pids_max) = req.budget.pids_max {
        resources.insert("pids".into(), json!({ "limit": pids_max }));
    }

    Ok(json!({
        "ociVersion": "1.0.2",
        "hostname": req.id,
        "process": {
            "terminal": false,
            "cwd": "/",
            "args": process_args,
            "noNewPrivileges": no_new_privs || req.policy.require_syscall_filter,
            "rlimits": rlimits,
        },
        "root": {
            "path": rootfs_path,
            "readonly": true,
        },
        "linux": {
            "namespaces": namespaces,
            "resources": Value::Object(resources),
        },
    }))
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn probe_runtime(path: &Path) -> Option<OciRuntimeInfo> {
    let output = Command::new(path).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let version_output = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let runtime_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "oci".into());
    Some(OciRuntimeInfo {
        binary_path: path.to_path_buf(),
        runtime_name,
        version_output,
    })
}
