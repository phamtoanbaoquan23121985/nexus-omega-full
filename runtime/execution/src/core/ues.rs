//! Layer 2 — Universal Execution Substrate (UES) OS-agnostic traits.
//!
//! Platform-specific adapters implement these traits outside `core`.

use crate::core::capability::{BackendCapabilities, CapabilityEvidence};
use crate::core::error::Result;
use crate::core::instance::{ExecutionInstance, ExitStatus, InstanceId};
use crate::core::manifest::{ExecutionRequest, ExecutionResult};
use crate::core::policy::ExecutionPolicy;
use crate::core::resource::{ResourceAccounting, ResourceBudget};
use std::collections::BTreeMap;

/// High-level adapter translating a universal `ExecutionRequest` into a running instance.
pub trait ExecutionAdapter: Send + Sync {
    fn adapter_name(&self) -> &str;
    fn capabilities(&self) -> BackendCapabilities;
    fn execute(&self, request: &ExecutionRequest) -> Result<Box<dyn ExecutionInstance>>;
}

/// Isolation boundary configuration and verification interface.
pub trait IsolationBackend: Send + Sync {
    fn name(&self) -> &str;
    fn verify_policy(&self, policy: &ExecutionPolicy) -> Result<Vec<CapabilityEvidence>>;
}

/// Resource budget validation, application, and accounting interface.
pub trait ResourceController: Send + Sync {
    fn name(&self) -> &str;
    fn validate_budget(&self, budget: &ResourceBudget) -> Result<()>;
    fn apply_budget(&self, instance_id: &InstanceId, budget: &ResourceBudget) -> Result<()>;
    fn read_accounting(&self, instance_id: &InstanceId) -> Result<ResourceAccounting>;
}

/// Isolated filesystem provisioning and cleanup interface.
pub trait FilesystemBackend: Send + Sync {
    fn name(&self) -> &str;
    fn prepare_root(&self, instance_id: &InstanceId, read_only: bool) -> Result<String>;
    fn cleanup_root(&self, instance_id: &InstanceId) -> Result<()>;
}

/// Isolated networking setup and teardown interface.
pub trait NetworkBackend: Send + Sync {
    fn name(&self) -> &str;
    fn configure_network(&self, instance_id: &InstanceId, isolated: bool) -> Result<()>;
    fn teardown_network(&self, instance_id: &InstanceId) -> Result<()>;
}

/// Process supervision interface covering signaling, reaping, and cleanup verification.
pub trait ProcessSupervisor: Send + Sync {
    fn name(&self) -> &str;
    fn wait_instance(&self, instance_id: &InstanceId) -> Result<ExitStatus>;
    fn terminate_instance(&self, instance_id: &InstanceId) -> Result<()>;
    fn kill_instance(&self, instance_id: &InstanceId) -> Result<()>;
    fn verify_cleaned_up(&self, instance_id: &InstanceId) -> Result<bool>;
}

/// Compute substrate backend interface (non-process compute workloads).
pub trait ComputeBackend: Send + Sync {
    fn name(&self) -> &str;
    fn contract_version(&self) -> &str;
    fn capabilities(&self) -> BackendCapabilities;
    fn submit(
        &self,
        request: &ExecutionRequest,
        inputs: &BTreeMap<String, Vec<u8>>,
    ) -> Result<ExecutionResult>;
}
