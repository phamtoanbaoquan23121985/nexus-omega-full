//! macOS platform backend abstraction layer (process supervision, sandbox).
//!
//! On non-macOS hosts (or until verified on real macOS hardware), all
//! capabilities honestly report `Unsupported` and `spawn()` fails closed with
//! `ExecutionError::UnsupportedCapability`.

use crate::core::backend::{PlatformBackend, SpawnRequest};
use crate::core::capability::{BackendCapabilities, CapabilityDescriptor, ResourceEnforcement};
use crate::core::error::{ExecutionError, Result};
use crate::core::instance::ExecutionInstance;

#[derive(Debug, Clone, Default)]
pub struct MacOSBackend;

impl MacOSBackend {
    pub fn new() -> Self {
        Self
    }

    fn reason(&self) -> &'static str {
        if cfg!(target_os = "macos") {
            "MacOSBackend (sandbox, process supervision) is not yet verified on this host"
        } else {
            "MacOSBackend is unsupported on non-macOS host OS"
        }
    }
}

impl PlatformBackend for MacOSBackend {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn capabilities(&self) -> BackendCapabilities {
        let reason = self.reason();
        let unsupported =
            || CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, reason);
        BackendCapabilities {
            backend_name: "macos".into(),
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
        Err(ExecutionError::UnsupportedCapability(self.reason().into()))
    }

    fn spawn(&self, _req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>> {
        Err(ExecutionError::UnsupportedCapability(self.reason().into()))
    }
}
