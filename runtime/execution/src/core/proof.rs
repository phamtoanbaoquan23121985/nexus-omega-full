//! Structured execution proof and 6-state control evidence model.
//!
//! Evidence strictly distinguishes `Requested`, `Supported`, `Configured`,
//! `Enforced`, `Verified`, and `Observed` — never collapsing them into one bool.

use crate::core::capability::CapabilityEvidence;
use crate::core::error::{ExecutionError, Result};
use crate::core::identity::ExecutionIdentity;
use crate::core::instance::ExitStatus;
use crate::core::policy::ExecutionPolicy;
use crate::core::resource::{ResourceAccounting, ResourceBudget};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Schema version for `ExecutionProof` JSON records.
pub const PROOF_SCHEMA_VERSION: &str = "nexus.proof/v1";

/// Distinct evidence state for any security, isolation, or resource control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlState {
    Requested,
    Supported,
    Configured,
    Enforced,
    Verified,
    Observed,
}

/// Per-control evidence entry recorded in an `ExecutionProof`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlEvidence {
    pub control: String,
    pub state: ControlState,
    pub detail: Option<String>,
}

impl ControlEvidence {
    pub fn new(control: impl Into<String>, state: ControlState, detail: Option<String>) -> Self {
        Self {
            control: control.into(),
            state,
            detail,
        }
    }
}

/// Complete, JSON-serializable evidence record produced for an execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionProof {
    pub schema_version: String,
    pub execution_identity: ExecutionIdentity,
    pub backend_identity: String,
    pub host_platform: String,
    pub runtime_version: String,
    pub requested_policy: ExecutionPolicy,
    pub enforced_policy: ExecutionPolicy,
    pub capability_evidence: Vec<CapabilityEvidence>,
    pub controls: Vec<ControlEvidence>,
    pub resource_limits: ResourceBudget,
    pub observed_accounting: ResourceAccounting,
    pub started_at_unix_ms: Option<u64>,
    pub ended_at_unix_ms: Option<u64>,
    pub exit_status: Option<ExitStatus>,
    pub termination_reason: Option<String>,
    pub cleanup_result: Option<String>,
    pub artifact_hashes: BTreeMap<String, String>,
    pub security_events: Vec<String>,
}

impl ExecutionProof {
    /// Serializes this proof to formatted JSON.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| ExecutionError::BackendError(format!("proof serialization failed: {e}")))
    }

    /// Deserializes a proof from JSON.
    pub fn from_json(json: &str) -> Result<Self> {
        serde_json::from_str(json)
            .map_err(|e| ExecutionError::BackendError(format!("proof deserialization failed: {e}")))
    }
}
