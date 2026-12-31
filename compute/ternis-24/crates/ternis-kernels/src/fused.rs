//! Zero-allocation fused Compact (5-bit) -> `dot_i64` kernel.
//!
//! Decodes 8 groups (40 bits = 5 bytes) per iteration directly from the Compact
//! bitstream into an `i64` accumulator without allocating `Vec<TernisGroup>`.

use ternis_spec::{Result, TernisError};

/// Precomputed `(p1, p2, s1, s2)` table for O(1) state decoding (ID 0..=23).
const STATE_LUT: [(u8, u8, i8, i8); 24] = [
    // pos 0: (0, 1)
    (0, 1, 1, 1),
    (0, 1, 1, -1),
    (0, 1, -1, 1),
    (0, 1, -1, -1),
    // pos 1: (0, 2)
    (0, 2, 1, 1),
    (0, 2, 1, -1),
    (0, 2, -1, 1),
    (0, 2, -1, -1),
    // pos 2: (0, 3)
    (0, 3, 1, 1),
    (0, 3, 1, -1),
    (0, 3, -1, 1),
    (0, 3, -1, -1),
    // pos 3: (1, 2)
    (1, 2, 1, 1),
    (1, 2, 1, -1),
    (1, 2, -1, 1),
    (1, 2, -1, -1),
    // pos 4: (1, 3)
    (1, 3, 1, 1),
    (1, 3, 1, -1),
    (1, 3, -1, 1),
    (1, 3, -1, -1),
    // pos 5: (2, 3)
    (2, 3, 1, 1),
    (2, 3, 1, -1),
    (2, 3, -1, 1),
    (2, 3, -1, -1),
];

#[inline(always)]
fn accumulate_state(id: u8, acts: &[i32]) -> Result<i64> {
    if id > 23 {
        return Err(TernisError::InvalidStateId(id));
    }
    let (p1, p2, s1, s2) = STATE_LUT[id as usize];
    let v1 = acts[p1 as usize] as i64;
    let v2 = acts[p2 as usize] as i64;
    let t1 = if s1 < 0 { -v1 } else { v1 };
    let t2 = if s2 < 0 { -v2 } else { v2 };
    Ok(t1 + t2)
}

/// Compute exact `i64` dot product directly from a Compact (5-bit/group) bitstream.
///
/// Fails closed on truncated bitstreams, short activation buffers, or invalid
/// State IDs (`24..=31`).
pub fn dot_compact_fused_i64(
    compact_data: &[u8],
    num_groups: usize,
    activations: &[i32],
) -> Result<i64> {
    let required_acts = num_groups * 4;
    if activations.len() < required_acts {
        return Err(TernisError::Dimension(format!(
            "activations length {} < required {required_acts}",
            activations.len()
        )));
    }
    let required_bytes = (num_groups * 5).div_ceil(8);
    if compact_data.len() < required_bytes {
        return Err(TernisError::Bitstream("unexpected end of bitstream".into()));
    }

    let mut acc: i64 = 0;
    let full_chunks = num_groups / 8;

    for chunk in 0..full_chunks {
        let off = chunk * 5;
        let word = ((compact_data[off] as u64) << 32)
            | ((compact_data[off + 1] as u64) << 24)
            | ((compact_data[off + 2] as u64) << 16)
            | ((compact_data[off + 3] as u64) << 8)
            | (compact_data[off + 4] as u64);

        let a_base = chunk * 32;
        for i in 0..8 {
            let id = ((word >> (35 - i * 5)) & 0x1F) as u8;
            acc += accumulate_state(id, &activations[a_base + i * 4..a_base + i * 4 + 4])?;
        }
    }

    let tail_groups = num_groups % 8;
    if tail_groups > 0 {
        let tail_data = &compact_data[full_chunks * 5..];
        let a_base = full_chunks * 32;
        let mut bit_pos = 0usize;
        for g in 0..tail_groups {
            let mut id = 0u8;
            for _ in 0..5 {
                let byte_idx = bit_pos / 8;
                let bit_in_byte = 7 - (bit_pos % 8);
                let bit = (tail_data[byte_idx] >> bit_in_byte) & 1;
                id = (id << 1) | bit;
                bit_pos += 1;
            }
            acc += accumulate_state(id, &activations[a_base + g * 4..a_base + g * 4 + 4])?;
        }
    }

    Ok(acc)
}
