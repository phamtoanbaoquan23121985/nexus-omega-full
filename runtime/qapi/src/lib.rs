//! L6 — NEXUS Ω QAPI (Intent, Policy, State, Execution Contract).
//!
//! Coordinates intent execution over the L5 Capability Fabric, enforces
//! L4 HELLGATE policy before every invocation, and returns an L7 proof.

use capability_fabric::{
    CapabilityDescriptorInfo, CapabilityProof, CapabilityRegistry, CapabilityRequest, FabricError,
};
use execution::core::{ExecutionPolicy, ResourceBudget};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum QapiError {
    #[error("fabric error: {0}")]
    Fabric(#[from] FabricError),

    #[error("invalid intent: {0}")]
    InvalidIntent(String),
}

pub type Result<T> = std::result::Result<T, QapiError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntentState {
    Pending,
    Completed,
    Denied,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QapiIntent {
    pub intent_id: String,
    pub capability_id: String,
    pub args: Vec<String>,
    pub payload_hex: Option<String>,
    pub policy: ExecutionPolicy,
    pub budget: ResourceBudget,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QapiOutcome {
    pub intent_id: String,
    pub state: IntentState,
    pub proof: CapabilityProof,
}

pub struct QapiEngine {
    registry: CapabilityRegistry,
}

impl QapiEngine {
    pub fn new(registry: CapabilityRegistry) -> Self {
        Self { registry }
    }

    pub fn discover(&self) -> Vec<CapabilityDescriptorInfo> {
        self.registry.discover()
    }

    /// Execute an intent through the Capability Fabric with HELLGATE enforcement and L7 proof.
    pub fn execute(&self, intent: QapiIntent) -> Result<QapiOutcome> {
        if intent.intent_id.trim().is_empty() {
            return Err(QapiError::InvalidIntent(
                "intent_id must not be empty".into(),
            ));
        }
        if intent.capability_id.trim().is_empty() {
            return Err(QapiError::InvalidIntent(
                "capability_id must not be empty".into(),
            ));
        }

        let req = CapabilityRequest {
            capability_id: intent.capability_id,
            args: intent.args,
            payload_hex: intent.payload_hex,
            policy: intent.policy,
            budget: intent.budget,
        };

        let proof = self.registry.invoke(&req)?;
        let state = if proof.exit_code == Some(0) {
            IntentState::Completed
        } else {
            IntentState::Failed
        };
        Ok(QapiOutcome {
            intent_id: intent.intent_id,
            state,
            proof,
        })
    }
}
