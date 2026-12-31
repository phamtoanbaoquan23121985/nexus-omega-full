//! TERNIS-24 Compact Encoding (5 bits / group)

use crate::bitstream::{BitReader, BitWriter};
use ternis_spec::{state, Result, TernisError, TernisGroup};

/// Precomputed lookup table mapping State ID (0..=23) to Native 8-bit encoding.
/// Layout: POS (7-5) | RSV=00 (4-3) | S1 (2) | S2 (1) | RSV=0 (0)
/// Matches `native::encode_native_one` and `state::{POSITION_PAIRS, SIGN_PATTERNS}`.
#[allow(clippy::unusual_byte_groupings)]
pub const STATE_ID_TO_NATIVE: [u8; 24] = [
    // pos 0: (0, 1)
    0b000_00_0_0_0,
    0b000_00_0_1_0,
    0b000_00_1_0_0,
    0b000_00_1_1_0,
    // pos 1: (0, 2)
    0b001_00_0_0_0,
    0b001_00_0_1_0,
    0b001_00_1_0_0,
    0b001_00_1_1_0,
    // pos 2: (0, 3)
    0b010_00_0_0_0,
    0b010_00_0_1_0,
    0b010_00_1_0_0,
    0b010_00_1_1_0,
    // pos 3: (1, 2)
    0b011_00_0_0_0,
    0b011_00_0_1_0,
    0b011_00_1_0_0,
    0b011_00_1_1_0,
    // pos 4: (1, 3)
    0b100_00_0_0_0,
    0b100_00_0_1_0,
    0b100_00_1_0_0,
    0b100_00_1_1_0,
    // pos 5: (2, 3)
    0b101_00_0_0_0,
    0b101_00_0_1_0,
    0b101_00_1_0_0,
    0b101_00_1_1_0,
];

/// Encode a sequence of State IDs into a Compact bitstream
pub fn encode_compact(state_ids: &[u8]) -> Result<Vec<u8>> {
    let mut w = BitWriter::new();
    for &id in state_ids {
        if id > 23 {
            return Err(TernisError::InvalidStateId(id));
        }
        w.write_bits(id as u32, 5);
    }
    Ok(w.finish())
}

/// Decode a Compact bitstream into TernisGroups (scale applied uniformly for now)
pub fn decode_compact(data: &[u8], num_groups: usize, scale: f32) -> Result<Vec<TernisGroup>> {
    let mut r = BitReader::new(data);
    let mut groups = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        let id = r.read_bits(5)? as u8;
        groups.push(TernisGroup::from_state_id(id, scale)?);
    }
    Ok(groups)
}

/// Fast chunked Compact decoder: processes 8 groups (40 bits = 5 bytes) per iteration
/// using `u64` big-endian shift/mask, then handles the tail with `BitReader`.
pub fn decode_compact_fast(data: &[u8], num_groups: usize, scale: f32) -> Result<Vec<TernisGroup>> {
    let required_bytes = (num_groups * 5).div_ceil(8);
    if data.len() < required_bytes {
        return Err(TernisError::Bitstream("unexpected end of bitstream".into()));
    }

    let mut groups = Vec::with_capacity(num_groups);
    let full_chunks = num_groups / 8;
    for chunk in 0..full_chunks {
        let off = chunk * 5;
        let word = ((data[off] as u64) << 32)
            | ((data[off + 1] as u64) << 24)
            | ((data[off + 2] as u64) << 16)
            | ((data[off + 3] as u64) << 8)
            | (data[off + 4] as u64);

        for i in 0..8 {
            let shift = 35 - i * 5;
            let id = ((word >> shift) & 0x1F) as u8;
            groups.push(TernisGroup::from_state_id(id, scale)?);
        }
    }

    let tail_groups = num_groups % 8;
    if tail_groups > 0 {
        let tail_start = full_chunks * 5;
        let mut r = BitReader::new(&data[tail_start..]);
        for _ in 0..tail_groups {
            let id = r.read_bits(5)? as u8;
            groups.push(TernisGroup::from_state_id(id, scale)?);
        }
    }

    Ok(groups)
}

/// Transcode a Compact (5-bit) bitstream directly to Native (8-bit) bytes
/// using 8-group = 5-byte chunked extraction and `STATE_ID_TO_NATIVE`.
pub fn compact_to_native(data: &[u8], num_groups: usize) -> Result<Vec<u8>> {
    let required_bytes = (num_groups * 5).div_ceil(8);
    if data.len() < required_bytes {
        return Err(TernisError::Bitstream("unexpected end of bitstream".into()));
    }

    let mut out = Vec::with_capacity(num_groups);
    let full_chunks = num_groups / 8;
    for chunk in 0..full_chunks {
        let off = chunk * 5;
        let word = ((data[off] as u64) << 32)
            | ((data[off + 1] as u64) << 24)
            | ((data[off + 2] as u64) << 16)
            | ((data[off + 3] as u64) << 8)
            | (data[off + 4] as u64);

        for i in 0..8 {
            let shift = 35 - i * 5;
            let id = ((word >> shift) & 0x1F) as u8;
            if id > 23 {
                return Err(TernisError::InvalidStateId(id));
            }
            out.push(STATE_ID_TO_NATIVE[id as usize]);
        }
    }

    let tail_groups = num_groups % 8;
    if tail_groups > 0 {
        let tail_start = full_chunks * 5;
        let mut r = BitReader::new(&data[tail_start..]);
        for _ in 0..tail_groups {
            let id = r.read_bits(5)? as u8;
            if id > 23 {
                return Err(TernisError::InvalidStateId(id));
            }
            out.push(STATE_ID_TO_NATIVE[id as usize]);
        }
    }

    Ok(out)
}

/// Convenience: encode from already-decoded groups
pub fn encode_groups_compact(groups: &[TernisGroup]) -> Result<Vec<u8>> {
    let mut ids = Vec::with_capacity(groups.len());
    for g in groups {
        let id = state::id_from_state(g.p1, g.p2, g.s1, g.s2)?;
        ids.push(id);
    }
    encode_compact(&ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::encode_native_one;

    #[test]
    fn lut_matches_encode_native_one() {
        for id in 0u8..=23 {
            let (p1, p2, s1, s2) = state::state_from_id(id).unwrap();
            let expected = encode_native_one(p1, p2, s1, s2).unwrap();
            assert_eq!(
                STATE_ID_TO_NATIVE[id as usize], expected,
                "LUT mismatch for id {id}"
            );
        }
    }

    #[test]
    fn fast_decode_and_transcode_match_reference_lengths_0_to_32() {
        for len in 0..=32 {
            let ids: Vec<u8> = (0..len).map(|i| ((i * 7 + 3) % 24) as u8).collect();
            let compact = encode_compact(&ids).unwrap();

            let ref_groups = decode_compact(&compact, len, 1.5).unwrap();
            let fast_groups = decode_compact_fast(&compact, len, 1.5).unwrap();
            assert_eq!(fast_groups, ref_groups, "fast decode mismatch at len={len}");

            let expected_native: Vec<u8> = ids
                .iter()
                .map(|&id| STATE_ID_TO_NATIVE[id as usize])
                .collect();
            let transcoded = compact_to_native(&compact, len).unwrap();
            assert_eq!(
                transcoded, expected_native,
                "transcode mismatch at len={len}"
            );
        }
    }

    #[test]
    fn invalid_state_ids_in_raw_compact_rejected() {
        for bad_id in 24u8..=31 {
            // Test at index 0, mid-chunk (index 3), and tail (index 9)
            for &(len, bad_pos) in &[(1usize, 0usize), (8, 3), (10, 9)] {
                let mut w = BitWriter::new();
                for i in 0..len {
                    let id = if i == bad_pos { bad_id } else { (i % 24) as u8 };
                    w.write_bits(id as u32, 5);
                }
                let raw = w.finish();
                assert_eq!(
                    decode_compact_fast(&raw, len, 1.0),
                    Err(TernisError::InvalidStateId(bad_id)),
                    "decode_compact_fast accepted bad_id={bad_id} at len={len}, pos={bad_pos}"
                );
                assert_eq!(
                    compact_to_native(&raw, len),
                    Err(TernisError::InvalidStateId(bad_id)),
                    "compact_to_native accepted bad_id={bad_id} at len={len}, pos={bad_pos}"
                );
            }
        }
    }

    #[test]
    fn truncated_bitstreams_rejected_lengths_1_to_16() {
        for len in 1..=16 {
            let ids: Vec<u8> = (0..len).map(|i| (i % 24) as u8).collect();
            let compact = encode_compact(&ids).unwrap();
            let truncated = &compact[..compact.len() - 1];
            assert!(
                matches!(
                    decode_compact_fast(truncated, len, 1.0),
                    Err(TernisError::Bitstream(_))
                ),
                "decode_compact_fast did not reject truncated stream at len={len}"
            );
            assert!(
                matches!(
                    compact_to_native(truncated, len),
                    Err(TernisError::Bitstream(_))
                ),
                "compact_to_native did not reject truncated stream at len={len}"
            );
        }
    }
}
