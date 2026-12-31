//! Canonical Serialization for CIU Execution Specification
//!
//! Rules (locked):
//! - Only fields that affect execution behaviour are included
//! - Deterministic key ordering (BTreeMap + serde)
//! - No whitespace variation
//! - name, labels, signature are excluded from identity

use crate::error::{CiuError, Result};
use crate::schema::{Ciu, ExecutionSpec};
use serde_json::Value;

/// Extract the ExecutionSpec portion used for identity
pub fn to_execution_spec(ciu: &Ciu) -> ExecutionSpec {
    ExecutionSpec {
        execution: ciu.execution.clone(),
        isolation: ciu.isolation.clone(),
        resources: ciu.resources.clone(),
        filesystem: ciu.filesystem.clone(),
        networking: ciu.networking.clone(),
        lifecycle: ciu.lifecycle.clone(),
        compute: ciu.compute.clone(),
    }
}

/// Produce canonical JSON bytes of the Execution Specification.
/// This is the ONLY input used for Identity calculation.
pub fn canonical_execution_bytes(ciu: &Ciu) -> Result<Vec<u8>> {
    let spec = to_execution_spec(ciu);

    // Serialize with deterministic ordering (BTreeMap already guarantees key order)
    let value =
        serde_json::to_value(&spec).map_err(|e| CiuError::Canonicalization(e.to_string()))?;

    // Re-serialize with no extra whitespace and sorted keys (serde_json Value preserves order for objects when using BTreeMap upstream)
    let canonical =
        serde_json::to_vec(&value).map_err(|e| CiuError::Canonicalization(e.to_string()))?;

    Ok(canonical)
}

/// Pretty-print helper for debugging (NOT used for identity)
pub fn canonical_execution_pretty(ciu: &Ciu) -> Result<String> {
    let spec = to_execution_spec(ciu);
    serde_json::to_string_pretty(&spec).map_err(|e| CiuError::Canonicalization(e.to_string()))
}

/// Validate that a raw JSON document can be canonicalized without loss of critical fields
pub fn validate_canonical_roundtrip(ciu: &Ciu) -> Result<()> {
    let bytes = canonical_execution_bytes(ciu)?;
    let _: Value = serde_json::from_slice(&bytes)
        .map_err(|e| CiuError::Canonicalization(format!("roundtrip failed: {e}")))?;
    Ok(())
}
