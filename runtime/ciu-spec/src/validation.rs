//! CIU Validation — Fail-closed
//!
//! Rules:
//! - Unknown fields are rejected (strict schema)
//! - Required fields must be present
//! - Security-critical combinations are checked
//! - Rootless constraints are validated when possible

use crate::error::{CiuError, Result};
use crate::schema::*;

pub fn validate(ciu: &Ciu) -> Result<()> {
    // Version
    if ciu.ciu_version != "0.1" {
        return Err(CiuError::Invalid(format!(
            "unsupported ciuVersion: {}",
            ciu.ciu_version
        )));
    }

    // Executable must not be empty
    if ciu.execution.executable.is_empty() {
        return Err(CiuError::Invalid(
            "execution.executable must not be empty".into(),
        ));
    }

    // Working directory
    if ciu.execution.working_dir.is_empty() {
        return Err(CiuError::Invalid(
            "execution.workingDir must not be empty".into(),
        ));
    }

    // Isolation: fail-closed defaults
    if !ciu.isolation.no_new_privileges {
        // Allowed, but we log/warn in runtime. Here we just accept.
    }

    // Seccomp custom profile must be provided when profile == Custom
    if ciu.isolation.seccomp.profile == SeccompProfile::Custom
        && ciu.isolation.seccomp.custom_profile.is_none()
    {
        return Err(CiuError::Invalid(
            "seccomp.customProfile is required when profile is 'custom'".into(),
        ));
    }

    // Landlock rules require enabled = true
    if !ciu.isolation.landlock.rules.is_empty() && !ciu.isolation.landlock.enabled {
        return Err(CiuError::Invalid(
            "landlock.rules present but landlock.enabled is false".into(),
        ));
    }

    // Rootfs content_id must not be empty
    if ciu.filesystem.root.content_id.is_empty() {
        return Err(CiuError::Invalid(
            "filesystem.root.contentId must not be empty".into(),
        ));
    }

    // Resource sanity
    if let Some(limit) = ciu.resources.memory.limit {
        if limit == 0 {
            return Err(CiuError::Invalid(
                "resources.memory.limit must be > 0 when set".into(),
            ));
        }
    }

    // Network mode consistency (basic)
    match ciu.networking.mode {
        NetworkMode::Host => {
            // host networking implies no isolated net namespace preference
        }
        NetworkMode::None | NetworkMode::Isolated | NetworkMode::Cni => {}
    }

    Ok(())
}

/// Validate that the CIU is suitable for rootless execution
pub fn validate_rootless(ciu: &Ciu) -> Result<()> {
    // User namespace must be requested for true rootless
    if !ciu.isolation.namespaces.user {
        return Err(CiuError::Invalid(
            "rootless requires isolation.namespaces.user = true".into(),
        ));
    }

    // uid/gid mapping will be handled by runtime; here we only check basic constraints
    if ciu.execution.user.uid == 0 && ciu.execution.user.gid == 0 {
        // Running as "root" inside user namespace is common and allowed
    }

    Ok(())
}
