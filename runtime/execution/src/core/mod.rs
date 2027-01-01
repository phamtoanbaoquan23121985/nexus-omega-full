//! Universal Core — zero OS-specific imports allowed in this module.

pub mod backend;
pub mod capability;
pub mod error;
pub mod event;
pub mod hellgate;
pub mod identity;
pub mod instance;
pub mod lifecycle;
pub mod manifest;
pub mod policy;
pub mod proof;
pub mod resource;
pub mod ues;

pub use backend::{PlatformBackend, SpawnRequest, WorkloadSpec};
pub use capability::{
    BackendCapabilities, CapabilityDescriptor, CapabilityEvidence, ResourceEnforcement,
};
pub use error::{ExecutionError, Result};
pub use event::{EventKind, EventLog, ExecutionEvent};
pub use hellgate::{evaluate as hellgate_evaluate, HellgateAssessment, HellgateProfile};
pub use identity::{
    ExecutionIdentity, ExecutionIdentityInput, ExecutionMetadata, IDENTITY_SCHEMA_VERSION,
};
pub use instance::{ExecutionInstance, ExitStatus, InstanceId, LifecycleState};
pub use lifecycle::LifecycleManager;
pub use manifest::{
    ExecutionManifest, ExecutionRequest, ExecutionResult, ExecutionState, ExecutionUnit,
};
pub use policy::{validate_policy, ExecutionPolicy, SecurityTier};
pub use proof::{ControlEvidence, ControlState, ExecutionProof, PROOF_SCHEMA_VERSION};
pub use resource::{ResourceAccounting, ResourceBudget};
pub use ues::{
    ComputeBackend, ExecutionAdapter, FilesystemBackend, IsolationBackend, NetworkBackend,
    ProcessSupervisor, ResourceController,
};
