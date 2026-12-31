//! Model artifact loader and SHA-256 digest verification (fail-closed).

use crate::{AdapterError, Result};
use sha2::{Digest, Sha256};

/// Compute `sha256:<hex>` digest of raw model bytes.
pub fn compute_model_digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{}", hex::encode(hasher.finalize()))
}

/// Verify raw model bytes against the expected `sha256:<hex>` digest from the CIU contract.
pub fn verify_model_digest(bytes: &[u8], expected_digest: &str) -> Result<()> {
    if !expected_digest.starts_with("sha256:") || expected_digest.len() != 7 + 64 {
        return Err(AdapterError::InvalidDigestFormat(expected_digest.into()));
    }
    let actual = compute_model_digest(bytes);
    if actual != expected_digest {
        return Err(AdapterError::ModelDigestMismatch {
            expected: expected_digest.into(),
            actual,
        });
    }
    Ok(())
}
