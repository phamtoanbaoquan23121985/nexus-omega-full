//! Scalar Reference Kernel (bit-exact numerical reference)
//!
//! Uses i64 accumulator during verification to detect overflow.
//! Final result is scaled by the per-output-channel scale.

use ternis_spec::{Result, TernisError, TernisGroup};

/// Compute exact integer accumulator of many groups against a flat activation vector.
/// `activations.len()` must be >= `groups.len() * 4` (physical padded length).
pub fn scalar_dot_i64(groups: &[TernisGroup], activations: &[i32]) -> i64 {
    assert!(
        activations.len() >= groups.len() * 4,
        "activation buffer too short for number of groups"
    );

    let mut acc: i64 = 0;
    for (gi, g) in groups.iter().enumerate() {
        let base = gi * 4;
        acc += g.contribute_i64(
            activations[base],
            activations[base + 1],
            activations[base + 2],
            activations[base + 3],
        );
    }
    acc
}

/// Compute contribution of many groups against a flat activation vector.
/// activations.len() must be >= num_groups * 4 (physical padded length)
pub fn scalar_dot_groups(groups: &[TernisGroup], activations: &[i32]) -> f32 {
    let acc = scalar_dot_i64(groups, activations);
    // For simplicity in v0.1 single-vector helper, use the first group's scale.
    // For per-output-channel scaling, use `scalar_gemm_f32`.
    let scale = groups.first().map(|g| g.scale).unwrap_or(1.0);
    (acc as f32) * scale
}

/// Simple GEMV-style: one output element
pub fn scalar_gemv(groups: &[TernisGroup], activations: &[i32]) -> f32 {
    scalar_dot_groups(groups, activations)
}

/// Exact integer batched GEMM: `Y_i64[m, n] = Σ_k A[m, k] × T[k, n]`.
///
/// - `activations`: row-major `[m, k]`
/// - `weight_channels`: `n` output channels, each containing `ceil(k / 4)` groups
/// - When `k % 4 != 0`, each activation row is zero-padded to `ceil(k / 4) * 4`
pub fn scalar_gemm_i64(
    activations: &[i32],
    weight_channels: &[&[TernisGroup]],
    m: usize,
    k: usize,
) -> Result<Vec<i64>> {
    if activations.len() != m * k {
        return Err(TernisError::Dimension(format!(
            "activations length {} != m*k ({}*{})",
            activations.len(),
            m,
            k
        )));
    }
    let groups_per_channel = k.div_ceil(4);
    let padded_k = groups_per_channel * 4;
    for (n, ch) in weight_channels.iter().enumerate() {
        if ch.len() != groups_per_channel {
            return Err(TernisError::Dimension(format!(
                "channel {n} has {} groups, expected {groups_per_channel} for k={k}",
                ch.len()
            )));
        }
    }

    let n_out = weight_channels.len();
    let mut out = vec![0i64; m * n_out];
    let mut padded_row = vec![0i32; padded_k];

    for row in 0..m {
        let src_start = row * k;
        padded_row[..k].copy_from_slice(&activations[src_start..src_start + k]);
        for v in &mut padded_row[k..padded_k] {
            *v = 0;
        }
        for (col, ch) in weight_channels.iter().enumerate() {
            out[row * n_out + col] = scalar_dot_i64(ch, &padded_row);
        }
    }
    Ok(out)
}

/// Batched GEMM with per-output-channel scale:
/// `Y[m, n] = α_n × Σ_k A[m, k] × T[k, n]`.
///
/// Integer accumulation completes before multiplying by `scales[n]`.
pub fn scalar_gemm_f32(
    activations: &[i32],
    weight_channels: &[&[TernisGroup]],
    scales: &[f32],
    m: usize,
    k: usize,
) -> Result<Vec<f32>> {
    let n_out = weight_channels.len();
    if scales.len() != n_out {
        return Err(TernisError::Dimension(format!(
            "scales length {} != num_channels {}",
            scales.len(),
            n_out
        )));
    }
    let acc = scalar_gemm_i64(activations, weight_channels, m, k)?;
    let mut out = Vec::with_capacity(m * n_out);
    for row in 0..m {
        for col in 0..n_out {
            out.push((acc[row * n_out + col] as f32) * scales[col]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand_dense(groups: &[TernisGroup], k: usize) -> Vec<i8> {
        let mut w = Vec::with_capacity(groups.len() * 4);
        for g in groups {
            let mut block = [0i8; 4];
            block[g.p1 as usize] = g.s1;
            block[g.p2 as usize] = g.s2;
            w.extend_from_slice(&block);
        }
        w.truncate(k);
        w
    }

    #[test]
    fn basic_contribution() {
        let g = TernisGroup {
            p1: 0,
            p2: 2,
            s1: 1,
            s2: -1,
            scale: 1.0,
        };
        // acts = [3, 0, 5, 0] → 1*3 + (-1)*5 = -2
        assert_eq!(g.contribute_i64(3, 0, 5, 0), -2);
    }

    #[test]
    fn gemm_per_channel_scale_and_tail_padding_matches_dense() {
        let m = 3;
        let k = 10; // non-multiple of 4 -> 3 groups/channel, 2 tail zeros
        let ch0: Vec<TernisGroup> = [0u8, 7, 17]
            .iter()
            .map(|&id| TernisGroup::from_state_id(id, 1.0).unwrap())
            .collect();
        let ch1: Vec<TernisGroup> = [3u8, 12, 23]
            .iter()
            .map(|&id| TernisGroup::from_state_id(id, 1.0).unwrap())
            .collect();
        let channels: [&[TernisGroup]; 2] = [&ch0, &ch1];
        let scales = [0.25f32, -1.5f32];
        let acts: Vec<i32> = (0..(m * k) as i32).map(|i| (i * 5) - 20).collect();

        let y_i64 = scalar_gemm_i64(&acts, &channels, m, k).unwrap();
        let y_f32 = scalar_gemm_f32(&acts, &channels, &scales, m, k).unwrap();

        let dense_w = [expand_dense(&ch0, k), expand_dense(&ch1, k)];
        for row in 0..m {
            for col in 0..2 {
                let mut ref_acc = 0i64;
                for j in 0..k {
                    ref_acc += acts[row * k + j] as i64 * dense_w[col][j] as i64;
                }
                assert_eq!(
                    y_i64[row * 2 + col],
                    ref_acc,
                    "i64 mismatch at ({row},{col})"
                );
                assert_eq!(
                    y_f32[row * 2 + col].to_bits(),
                    ((ref_acc as f32) * scales[col]).to_bits(),
                    "f32 mismatch at ({row},{col})"
                );
            }
        }
    }
}
