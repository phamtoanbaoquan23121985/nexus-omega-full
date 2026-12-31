//! CIU Specification v0.1
//!
//! Computational Isolation Unit for NEXUS Ω
//!
//! Core guarantees:
//! - Deterministic identity (SHA-256 of canonical execution spec)
//! - Fail-closed validation
//! - Rootless-first design

pub mod canonical;
pub mod error;
pub mod identity;
pub mod schema;
pub mod validation;

pub use error::{CiuError, Result};
pub use identity::{compute_identity, compute_identity_with_bytes, verify_identity};
pub use schema::*;
pub use validation::{validate, validate_rootless};

use std::fs;
use std::path::Path;

/// Load a CIU from a JSON file
pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Ciu> {
    let data = fs::read_to_string(path)?;
    let ciu: Ciu = serde_json::from_str(&data)?;
    validate(&ciu)?;
    Ok(ciu)
}

/// Load + compute identity in one step
pub fn load_and_identify<P: AsRef<Path>>(path: P) -> Result<(Ciu, String)> {
    let ciu = load_from_file(path)?;
    let id = compute_identity(&ciu)?;
    Ok((ciu, id))
}
