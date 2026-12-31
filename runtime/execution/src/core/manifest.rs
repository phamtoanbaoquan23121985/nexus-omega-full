//! Universal execution manifest, request, result, CIU descriptor, and
//! 9-state lifecycle state machine.

use crate::core::error::{ExecutionError, Result};
use crate::core::identity::{ExecutionIdentity, ExecutionIdentityInput, ExecutionMetadata};
use crate::core::instance::{ExitStatus, InstanceId};
use crate::core::resource::ResourceAccounting;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The 9-state CIU lifecycle plus explicit `Failed` terminal/recovery state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionState {
    Created,
    Validating,
    Preparing,
    Starting,
    Running,
    Terminating,
    Stopping,
    Destroying,
    Destroyed,
    Failed,
}

impl ExecutionState {
    /// Returns `true` if transitioning from `self` to `next` is legal.
    pub fn can_transition_to(self, next: ExecutionState) -> bool {
        use ExecutionState::*;
        matches!(
            (self, next),
            (Created, Validating)
                | (Created, Failed)
                | (Validating, Preparing)
                | (Validating, Failed)
                | (Preparing, Starting)
                | (Preparing, Destroying)
                | (Preparing, Failed)
                | (Starting, Running)
                | (Starting, Terminating)
                | (Starting, Destroying)
                | (Starting, Failed)
                | (Running, Terminating)
                | (Running, Stopping)
                | (Running, Destroying)
                | (Running, Failed)
                | (Terminating, Stopping)
                | (Terminating, Destroying)
                | (Terminating, Failed)
                | (Stopping, Destroying)
                | (Stopping, Failed)
                | (Destroying, Destroyed)
                | (Destroying, Failed)
                | (Failed, Destroying)
        )
    }

    /// Transitions `self` to `next`, returning an `InvalidTransition` error if illegal.
    pub fn transition(&mut self, next: ExecutionState) -> Result<()> {
        if !self.can_transition_to(next) {
            return Err(ExecutionError::InvalidTransition {
                from: self.to_string(),
                to: next.to_string(),
            });
        }
        *self = next;
        Ok(())
    }

    /// Returns `true` when the state represents a terminal outcome.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Destroyed | Self::Failed)
    }
}

impl fmt::Display for ExecutionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Complete manifest describing a reproducible execution unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionManifest {
    pub identity_input: ExecutionIdentityInput,
    pub metadata: ExecutionMetadata,
}

impl ExecutionManifest {
    /// Computes the deterministic `ExecutionIdentity` for this manifest.
    /// Non-execution `metadata` is excluded.
    pub fn identity(&self) -> Result<ExecutionIdentity> {
        ExecutionIdentity::compute(&self.identity_input)
    }
}

/// Request submitted to create and optionally execute a CIU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionRequest {
    pub manifest: ExecutionManifest,
    pub idempotency_key: Option<String>,
    pub backend_hint: Option<String>,
}

/// Final or observed result of executing a CIU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub instance_id: InstanceId,
    pub identity: ExecutionIdentity,
    pub state: ExecutionState,
    pub exit_status: Option<ExitStatus>,
    pub accounting: ResourceAccounting,
    pub termination_reason: Option<String>,
    pub cleanup_verified: bool,
}

/// Computational Isolation Unit (CIU) descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionUnit {
    pub id: InstanceId,
    pub identity: ExecutionIdentity,
    pub manifest: ExecutionManifest,
    pub state: ExecutionState,
    pub accounting: ResourceAccounting,
}

impl ExecutionUnit {
    /// Creates a new `ExecutionUnit` in the `Created` state with computed identity.
    pub fn new(id: InstanceId, manifest: ExecutionManifest) -> Result<Self> {
        let identity = manifest.identity()?;
        Ok(Self {
            id,
            identity,
            manifest,
            state: ExecutionState::Created,
            accounting: ResourceAccounting::default(),
        })
    }

    /// Transitions the unit's lifecycle state, rejecting illegal transitions.
    pub fn transition(&mut self, next: ExecutionState) -> Result<()> {
        self.state.transition(next)
    }
}
