//! Universal Core — zero OS-specific imports allowed in this module.

pub mod backend;
pub mod capability;
pub mod error;
pub mod hellgate;
pub mod instance;
pub mod lifecycle;
pub mod policy;
pub mod resource;

pub use backend::{PlatformBackend, SpawnRequest, WorkloadSpec};
pub use capability::{BackendCapabilities, CapabilityDescriptor, ResourceEnforcement};
pub use error::{ExecutionError, Result};
pub use hellgate::{evaluate as hellgate_evaluate, HellgateAssessment, HellgateProfile};
pub use instance::{ExecutionInstance, ExitStatus, InstanceId, LifecycleState};
pub use lifecycle::LifecycleManager;
pub use policy::{validate_policy, ExecutionPolicy, SecurityTier};
pub use resource::{ResourceAccounting, ResourceBudget};
