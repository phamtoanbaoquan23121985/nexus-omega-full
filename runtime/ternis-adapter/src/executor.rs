//! Scalar execution pipeline for TERNIS-24 CIU workloads.

use crate::loader::verify_model_digest;
use crate::receipt::ExecutionReceipt;
use crate::resource::{check_memory_budget, MemoryBreakdown};
use crate::validator::validate_compute_contract;
use crate::{AdapterError, Result};
use ciu_spec::schema::{Ciu, ComputeEncoding};
use ciu_spec::{compute_identity, validate};
use sha2::{Digest, Sha256};
use std::mem::size_of;
use std::time::Instant;
use ternis_codec::{decode_compact_fast, decode_native};
use ternis_core::scalar_dot_i64;
use ternis_spec::TernisGroup;

/// Execute a TERNIS-24 workload under the given CIU contract using the Scalar reference backend.
pub fn execute_scalar(
    ciu: &Ciu,
    model_bytes: &[u8],
    num_groups: usize,
    activations: &[i32],
    scale: f32,
) -> Result<ExecutionReceipt> {
    if !scale.is_finite() {
        return Err(AdapterError::InvalidScale(scale));
    }

    validate(ciu)?;
    let compute = ciu
        .compute
        .as_ref()
        .ok_or(AdapterError::MissingComputeContract)?;

    let resolved_backend = validate_compute_contract(compute)?;
    verify_model_digest(model_bytes, &compute.model_digest)?;

    let padded_k = num_groups * 4;
    let breakdown = MemoryBreakdown {
        model_bytes: model_bytes.len() as u64,
        decoded_bytes: (num_groups * size_of::<TernisGroup>()) as u64,
        activation_bytes: (padded_k * size_of::<i32>()) as u64,
        output_bytes: (size_of::<i64>() + size_of::<f32>()) as u64,
        workspace_bytes: (padded_k * size_of::<i32>()) as u64,
        metadata_bytes: (size_of::<ExecutionReceipt>() + 256) as u64,
    };
    check_memory_budget(ciu, compute, &breakdown)?;

    let start = Instant::now();
    let (encoding_str, groups) = match compute.encoding {
        ComputeEncoding::Compact => (
            "compact",
            decode_compact_fast(model_bytes, num_groups, scale)?,
        ),
        ComputeEncoding::Native => {
            if model_bytes.len() < num_groups {
                return Err(AdapterError::Ternis(ternis_spec::TernisError::Bitstream(
                    "native buffer shorter than num_groups".into(),
                )));
            }
            ("native", decode_native(&model_bytes[..num_groups], scale)?)
        }
    };

    let mut padded_acts = vec![0i32; padded_k];
    let copy_len = activations.len().min(padded_k);
    padded_acts[..copy_len].copy_from_slice(&activations[..copy_len]);

    let acc_i64 = scalar_dot_i64(&groups, &padded_acts);
    let y_f32 = (acc_i64 as f32) * scale;
    let elapsed_us = start.elapsed().as_micros() as u64;
    let ciu_id = compute_identity(ciu)?;

    let contract_json = serde_json::to_vec(compute).unwrap_or_default();
    let mut contract_hasher = Sha256::new();
    contract_hasher.update(&contract_json);
    let execution_contract_digest = format!("sha256:{}", hex::encode(contract_hasher.finalize()));

    Ok(ExecutionReceipt::new(
        ciu_id,
        compute.model_digest.clone(),
        execution_contract_digest,
        encoding_str.into(),
        resolved_backend.as_str().into(),
        num_groups,
        acc_i64,
        y_f32,
        breakdown,
        elapsed_us,
    ))
}
