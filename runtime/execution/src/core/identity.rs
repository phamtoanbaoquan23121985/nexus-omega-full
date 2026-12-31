//! Deterministic execution identity computed over canonical serialization
//! of execution-affecting fields. Non-execution metadata is explicitly excluded.

use crate::core::error::{ExecutionError, Result};
use crate::core::policy::ExecutionPolicy;
use crate::core::resource::ResourceBudget;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

/// Current canonical schema version for `ExecutionIdentity`.
pub const IDENTITY_SCHEMA_VERSION: &str = "nexus.identity/v1";

/// Non-execution metadata excluded from identity hashing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionMetadata {
    pub display_name: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub annotations: BTreeMap<String, String>,
}

/// Execution-affecting fields serialized canonically to derive `ExecutionIdentity`.
/// Uses `BTreeMap` for all key-value collections so field and key ordering are deterministic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionIdentityInput {
    pub schema_version: String,
    pub executable_digest: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub rootfs_digest: Option<String>,
    pub input_digests: BTreeMap<String, String>,
    pub resource_budget: ResourceBudget,
    pub security_policy: ExecutionPolicy,
    pub backend_contract_version: String,
    pub compute_contract: Option<String>,
    pub config: BTreeMap<String, String>,
}

impl Default for ExecutionIdentityInput {
    fn default() -> Self {
        Self {
            schema_version: IDENTITY_SCHEMA_VERSION.to_string(),
            executable_digest: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            rootfs_digest: None,
            input_digests: BTreeMap::new(),
            resource_budget: ResourceBudget::default(),
            security_policy: ExecutionPolicy::default(),
            backend_contract_version: "1.0".to_string(),
            compute_contract: None,
            config: BTreeMap::new(),
        }
    }
}

/// Deterministic cryptographic execution identity (SHA-256 over canonical JSON).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExecutionIdentity {
    pub schema_version: String,
    /// Lowercase hexadecimal SHA-256 digest of the canonical bytes.
    pub digest: String,
}

impl ExecutionIdentity {
    /// Produces canonical, deterministically ordered bytes for `input`.
    pub fn canonical_bytes(input: &ExecutionIdentityInput) -> Result<Vec<u8>> {
        serde_json::to_vec(input).map_err(|e| {
            ExecutionError::BackendError(format!("canonical serialization failed: {e}"))
        })
    }

    /// Computes a deterministic `ExecutionIdentity` from `input`.
    pub fn compute(input: &ExecutionIdentityInput) -> Result<Self> {
        let bytes = Self::canonical_bytes(input)?;
        let hash = Sha256::digest(&bytes);
        Ok(Self {
            schema_version: input.schema_version.clone(),
            digest: hex::encode(hash),
        })
    }

    /// Verifies that this identity matches `input` (detects tampering or drift).
    pub fn verify_against(&self, input: &ExecutionIdentityInput) -> Result<bool> {
        let recomputed = Self::compute(input)?;
        Ok(self.schema_version == recomputed.schema_version && self.digest == recomputed.digest)
    }
}

impl fmt::Display for ExecutionIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:sha256:{}", self.schema_version, self.digest)
    }
}
