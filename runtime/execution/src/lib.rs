//! NEXUS Ω — Phase N4 Universal Execution Engine.
//!
//! `core` contains zero OS-specific imports or mechanism names.
//! OS-specific implementations live strictly inside `backends::*`.

pub mod adapters;
pub mod backends;
pub mod core;

pub use core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionInstance,
    ExecutionPolicy, ExitStatus, InstanceId, LifecycleManager, LifecycleState, PlatformBackend,
    ResourceAccounting, ResourceBudget, ResourceEnforcement, Result, SecurityTier, SpawnRequest,
    WorkloadSpec,
};
