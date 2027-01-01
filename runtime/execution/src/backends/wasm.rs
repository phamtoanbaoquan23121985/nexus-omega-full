//! WASM runtime adapter (`wasmtime` / `wasmer`).
//!
//! Probes for an installed WASM runtime in `PATH`. Because no embedded WASM
//! engine is compiled into `execution`, all capabilities honestly report
//! `Unsupported` and `spawn()` fails closed with
//! `ExecutionError::UnsupportedCapability`.

use crate::core::backend::{PlatformBackend, SpawnRequest};
use crate::core::capability::{BackendCapabilities, CapabilityDescriptor, ResourceEnforcement};
use crate::core::error::{ExecutionError, Result};
use crate::core::instance::ExecutionInstance;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmRuntimeInfo {
    pub binary_path: PathBuf,
    pub runtime_name: String,
    pub version_output: String,
}

#[derive(Debug, Clone)]
pub struct WASMBackend {
    runtime_info: Option<WasmRuntimeInfo>,
}

impl WASMBackend {
    /// Discover an installed WASM runtime (`wasmtime`, then `wasmer`) in `PATH`.
    pub fn discover() -> Self {
        for candidate in ["wasmtime", "wasmer"] {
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

    /// Construct a `WASMBackend` targeting an explicit binary path.
    pub fn with_binary(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let runtime_info = probe_runtime(&path);
        Self { runtime_info }
    }

    pub fn runtime_info(&self) -> Option<&WasmRuntimeInfo> {
        self.runtime_info.as_ref()
    }

    pub fn is_available(&self) -> bool {
        self.runtime_info.is_some()
    }

    fn unavailable_reason(&self) -> String {
        match &self.runtime_info {
            Some(info) => format!(
                "WASM runtime '{}' found at {} but embedded WASM execution is not compiled in",
                info.runtime_name,
                info.binary_path.display()
            ),
            None => "no WASM runtime (wasmtime/wasmer) installed on this host".into(),
        }
    }
}

impl Default for WASMBackend {
    fn default() -> Self {
        Self::discover()
    }
}

impl PlatformBackend for WASMBackend {
    fn name(&self) -> &'static str {
        "wasm"
    }

    fn capabilities(&self) -> BackendCapabilities {
        let reason = self.unavailable_reason();
        let unsupported =
            || CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, &reason);
        BackendCapabilities {
            backend_name: "wasm".into(),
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

    fn validate(&self, _req: &SpawnRequest) -> Result<()> {
        Err(ExecutionError::UnsupportedCapability(
            self.unavailable_reason(),
        ))
    }

    fn spawn(&self, _req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>> {
        Err(ExecutionError::UnsupportedCapability(
            self.unavailable_reason(),
        ))
    }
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

fn probe_runtime(path: &Path) -> Option<WasmRuntimeInfo> {
    let output = Command::new(path).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let version_output = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let runtime_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wasm".into());
    Some(WasmRuntimeInfo {
        binary_path: path.to_path_buf(),
        runtime_name,
        version_output,
    })
}
