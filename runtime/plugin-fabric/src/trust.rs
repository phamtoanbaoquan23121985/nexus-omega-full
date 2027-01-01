//! APF-4: Plugin Integrity & Capability-Based Authorization.
//!
//! Explicitly separates manifest integrity checking (SHA-256 digest verification)
//! from cryptographic publisher signing (requires an external trust root/PKI).

use crate::{ApfError, NxpManifest, Result};
use std::collections::BTreeSet;

/// Least-privilege capability grant for a single plugin identity.
#[derive(Debug, Clone)]
pub struct PermissionGrant {
    pub plugin_id: String,
    pub allowed_capabilities: BTreeSet<String>,
}

impl PermissionGrant {
    pub fn new(
        plugin_id: impl Into<String>,
        capabilities: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            allowed_capabilities: capabilities.into_iter().collect(),
        }
    }

    pub fn authorize(&self, requested_capability: &str) -> Result<()> {
        if self.allowed_capabilities.contains(requested_capability) {
            Ok(())
        } else {
            Err(ApfError::Unauthorized {
                plugin_id: self.plugin_id.clone(),
                capability: requested_capability.to_string(),
            })
        }
    }
}

/// Verify that `manifest.identity_digest()` matches an expected SHA-256 hex digest.
/// This verifies manifest integrity only — it does NOT constitute publisher authentication
/// without a pinned signing key / trust root.
pub fn verify_manifest_digest(manifest: &NxpManifest, expected_sha256: &str) -> Result<()> {
    let actual = manifest.identity_digest();
    if actual == expected_sha256 {
        Ok(())
    } else {
        Err(ApfError::InvalidManifest(format!(
            "digest mismatch for {}: expected {expected_sha256}, got {actual}",
            manifest.id
        )))
    }
}
