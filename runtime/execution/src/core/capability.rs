use serde::{Deserialize, Serialize};

/// Honest enforcement level for any execution or isolation capability.
/// Capabilities that have not been exercised on real hardware MUST NOT report `Verified`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ResourceEnforcement {
    Unsupported,
    BestEffort,
    Enforced,
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityDescriptor {
    pub enforcement: ResourceEnforcement,
    pub requires_privilege: bool,
    pub note: String,
}

impl CapabilityDescriptor {
    pub fn new(
        enforcement: ResourceEnforcement,
        requires_privilege: bool,
        note: impl Into<String>,
    ) -> Self {
        Self {
            enforcement,
            requires_privilege,
            note: note.into(),
        }
    }

    pub fn is_supported(&self) -> bool {
        self.enforcement != ResourceEnforcement::Unsupported
    }
}

/// OS-agnostic capability report exposed by every `PlatformBackend`.
/// Contains zero OS-specific mechanism names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendCapabilities {
    pub backend_name: String,
    pub pid_isolation: CapabilityDescriptor,
    pub net_isolation: CapabilityDescriptor,
    pub fs_isolation: CapabilityDescriptor,
    pub syscall_filter: CapabilityDescriptor,
    pub memory_limit: CapabilityDescriptor,
    pub cpu_limit: CapabilityDescriptor,
    pub pid_limit: CapabilityDescriptor,
    pub resource_controller: CapabilityDescriptor,
    pub gpu_limit: CapabilityDescriptor,
    /// Whether the backend can apply a least-privilege execution token to the child.
    pub identity_restriction: CapabilityDescriptor,
}

/// Structured evidence backing a reported capability state.
/// OS-agnostic; platform-specific probe details are carried as plain text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityEvidence {
    pub capability: String,
    pub enforcement: ResourceEnforcement,
    pub method: String,
    pub verified_at_unix_ms: Option<u64>,
    pub detail: String,
}

impl CapabilityEvidence {
    pub fn new(
        capability: impl Into<String>,
        enforcement: ResourceEnforcement,
        method: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            capability: capability.into(),
            enforcement,
            method: method.into(),
            verified_at_unix_ms: None,
            detail: detail.into(),
        }
    }

    pub fn with_verified_at(mut self, timestamp_unix_ms: u64) -> Self {
        self.verified_at_unix_ms = Some(timestamp_unix_ms);
        self
    }
}
