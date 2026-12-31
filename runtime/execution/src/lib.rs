//! NEXUS Ω — Phase N4 Universal Execution Engine.
//!
//! `core` contains zero OS-specific imports or mechanism names.
//! OS-specific implementations live strictly inside `backends::*`.

pub mod adapters;
pub mod backends;
pub mod core;

pub use core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, CapabilityEvidence, ComputeBackend,
    ControlEvidence, ControlState, EventKind, EventLog, ExecutionAdapter, ExecutionError,
    ExecutionEvent, ExecutionIdentity, ExecutionIdentityInput, ExecutionInstance,
    ExecutionManifest, ExecutionMetadata, ExecutionPolicy, ExecutionProof, ExecutionRequest,
    ExecutionResult, ExecutionState, ExecutionUnit, ExitStatus, FilesystemBackend, InstanceId,
    IsolationBackend, LifecycleManager, LifecycleState, NetworkBackend, PlatformBackend,
    ProcessSupervisor, ResourceAccounting, ResourceBudget, ResourceController, ResourceEnforcement,
    Result, SecurityTier, SpawnRequest, WorkloadSpec, IDENTITY_SCHEMA_VERSION,
    PROOF_SCHEMA_VERSION,
};
