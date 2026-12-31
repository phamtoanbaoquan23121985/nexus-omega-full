//! TERNIS-24 Runtime Adapter for NEXUS Ω (Phase X1)
//!
//! Runs TERNIS-24 compute workloads under a CIU `compute` contract:
//! - Validates engine, format version, scale format, and backend (Scalar-first; SIMD gated until X1.7)
//! - Verifies SHA-256 model digest before decoding
//! - Enforces 6-component peak memory budget against CIU memory limit
//! - Rejects non-finite scales (`NaN`, `±Infinity`)
//! - Decodes Compact or Native bitstream fail-closed
//! - Executes exact `i64` scalar accumulation + per-channel `f32` scale
//! - Emits a deterministic, integrity-hashed `ExecutionReceipt`

pub mod executor;
pub mod loader;
pub mod receipt;
pub mod resource;
pub mod validator;

use thiserror::Error;

#[derive(Error, Debug)]
pub enum AdapterError {
    #[error("missing CIU compute contract")]
    MissingComputeContract,

    #[error("unsupported engine: {0} (expected 'ternis24')")]
    UnsupportedEngine(String),

    #[error("unsupported format version: {0} (expected '0.1')")]
    UnsupportedFormatVersion(String),

    #[error("unsupported scale format: {0} (expected 'per-channel-f32')")]
    UnsupportedScaleFormat(String),

    #[error("backend '{0}' is disabled/unsupported in Phase X1 (scalar-only until X1.7)")]
    UnsupportedBackend(String),

    #[error("invalid non-finite scale: {0}")]
    InvalidScale(f32),

    #[error("invalid model digest format: {0} (expected 'sha256:<hex>')")]
    InvalidDigestFormat(String),

    #[error("model digest mismatch: expected {expected}, got {actual}")]
    ModelDigestMismatch { expected: String, actual: String },

    #[error("memory budget exceeded: {reason}")]
    MemoryLimitExceeded { reason: String },

    #[error("CIU specification error: {0}")]
    Ciu(#[from] ciu_spec::error::CiuError),

    #[error("TERNiS-24 codec/spec error: {0}")]
    Ternis(#[from] ternis_spec::TernisError),
}

pub type Result<T> = std::result::Result<T, AdapterError>;

pub use executor::execute_scalar;
pub use loader::{compute_model_digest, verify_model_digest};
pub use receipt::ExecutionReceipt;
pub use resource::{check_memory_budget, AccountingMetrics, MemoryBreakdown};
pub use validator::{validate_compute_contract, ResolvedBackend};
