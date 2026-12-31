//! CIU ComputeWorkload contract validator (Scalar-only in Phase X1; SIMD gated until X1.7).

use crate::{AdapterError, Result};
use ciu_spec::schema::{ComputeBackend, ComputeWorkload};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedBackend {
    Scalar,
}

impl ResolvedBackend {
    pub fn as_str(&self) -> &'static str {
        match self {
            ResolvedBackend::Scalar => "scalar",
        }
    }
}

/// Validate engine, format version, scale format, and resolve backend (fail-closed).
pub fn validate_compute_contract(compute: &ComputeWorkload) -> Result<ResolvedBackend> {
    if compute.engine != "ternis24" {
        return Err(AdapterError::UnsupportedEngine(compute.engine.clone()));
    }
    if compute.format_version != "0.1" {
        return Err(AdapterError::UnsupportedFormatVersion(
            compute.format_version.clone(),
        ));
    }
    if compute.scale_format != "per-channel-f32" {
        return Err(AdapterError::UnsupportedScaleFormat(
            compute.scale_format.clone(),
        ));
    }

    match compute.backend {
        ComputeBackend::Auto | ComputeBackend::Scalar => Ok(ResolvedBackend::Scalar),
        ComputeBackend::Avx2 => Err(AdapterError::UnsupportedBackend("avx2".into())),
        ComputeBackend::Neon => Err(AdapterError::UnsupportedBackend("neon".into())),
    }
}
