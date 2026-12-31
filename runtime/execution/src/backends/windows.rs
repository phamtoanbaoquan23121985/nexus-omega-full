//! Windows platform backend abstraction layer (Job Objects, Restricted Tokens).
//!
//! On non-Windows hosts (or until verified on real Windows hardware), all
//! capabilities honestly report `Unsupported` and `spawn()` fails closed with
//! `ExecutionError::UnsupportedCapability`.

use crate::core::backend::{PlatformBackend, SpawnRequest};
use crate::core::capability::{BackendCapabilities, CapabilityDescriptor, ResourceEnforcement};
use crate::core::error::{ExecutionError, Result};
use crate::core::instance::ExecutionInstance;

#[derive(Debug, Clone, Default)]
pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }

    fn reason(&self) -> &'static str {
        if cfg!(target_os = "windows") {
            "WindowsBackend (Job Objects, Restricted Tokens) is not yet verified on this host"
        } else {
            "WindowsBackend is unsupported on non-Windows host OS"
        }
    }
}

impl PlatformBackend for WindowsBackend {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn capabilities(&self) -> BackendCapabilities {
        let reason = self.reason();
        let unsupported =
            || CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, reason);
        BackendCapabilities {
            backend_name: "windows".into(),
            pid_isolation: unsupported(),
            net_isolation: unsupported(),
            fs_isolation: unsupported(),
            syscall_filter: unsupported(),
            memory_limit: unsupported(),
            cpu_limit: unsupported(),
            pid_limit: unsupported(),
            resource_controller: unsupported(),
            gpu_limit: unsupported(),
        }
    }

    fn validate(&self, _req: &SpawnRequest) -> Result<()> {
        Err(ExecutionError::UnsupportedCapability(self.reason().into()))
    }

    fn spawn(&self, _req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>> {
        Err(ExecutionError::UnsupportedCapability(self.reason().into()))
    }
}
