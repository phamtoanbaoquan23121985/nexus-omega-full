//! TERNIS-24 Verification Suite — Gate A + Gate B
//!
//! Gate A: Information Correctness (state, codec, bitstream)
//! Gate B: Numerical Correctness (Packed vs Independent Dense Reference)

#[cfg(test)]
use ternis_codec::{
    compact::{decode_compact, encode_compact},
    native::{decode_native, decode_native_one, encode_native, is_valid_native},
};
use ternis_spec::TernisGroup;
#[cfg(test)]
use ternis_spec::{state, TernisError};

// ---------------------------------------------------------------------------
// Independent Dense Ternary Reference (Oracle for Gate B)
// ---------------------------------------------------------------------------

/// Expand a list of TernisGroups into a dense ternary vector of length groups.len()*4.
/// Positions not selected are exactly 0.
pub fn expand_to_dense(groups: &[TernisGroup]) -> Vec<i8> {
    let mut dense = vec![0i8; groups.len() * 4];
    for (gi, g) in groups.iter().enumerate() {
        let base = gi * 4;
        dense[base + g.p1 as usize] = g.s1;
        dense[base + g.p2 as usize] = g.s2;
    }
    dense
}

/// Independent dense reference: classic integer dot product.
/// Returns the integer accumulator (before scale).
pub fn dense_dot_i64(dense_weights: &[i8], activations: &[i32]) -> i64 {
    assert_eq!(dense_weights.len(), activations.len());
    let mut acc: i64 = 0;
    for (&w, &a) in dense_weights.iter().zip(activations.iter()) {
        acc += (w as i64) * (a as i64);
    }
    acc
}

/// Packed path integer accumulator (mirrors scalar kernel without scale).
pub fn packed_dot_i64(groups: &[TernisGroup], activations: &[i32]) -> i64 {
    assert!(activations.len() >= groups.len() * 4);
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

// ---------------------------------------------------------------------------
// Gate A Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod gate_a {
    use super::*;

    #[test]
    fn exhaustive_24_states_no_collision() {
        let mut seen = std::collections::HashSet::new();
        for id in 0u8..=23 {
            let (p1, p2, s1, s2) = state::state_from_id(id).unwrap();
            assert!(p1 < p2);
            assert!(matches!(s1, 1 | -1));
            assert!(matches!(s2, 1 | -1));
            let key = (p1, p2, s1, s2);
            assert!(seen.insert(key), "collision on state {}", id);
            let recovered = state::id_from_state(p1, p2, s1, s2).unwrap();
            assert_eq!(id, recovered);
        }
        assert_eq!(seen.len(), 24);
    }

    #[test]
    fn invalid_state_ids_rejected() {
        for id in 24u8..=31 {
            assert!(state::state_from_id(id).is_err());
        }
        assert!(state::state_from_id(255).is_err());
    }

    #[test]
    fn compact_roundtrip_all_states() {
        let ids: Vec<u8> = (0..=23).collect();
        let bytes = encode_compact(&ids).unwrap();
        let groups = decode_compact(&bytes, 24, 1.0).unwrap();
        assert_eq!(groups.len(), 24);
        for (i, g) in groups.iter().enumerate() {
            let id = state::id_from_state(g.p1, g.p2, g.s1, g.s2).unwrap();
            assert_eq!(id as usize, i);
        }
    }

    #[test]
    fn compact_random_sequences() {
        let mut state = 0x1234_5678u32;
        for n_groups in [1usize, 2, 3, 7, 16, 33, 64, 100] {
            let mut ids = Vec::with_capacity(n_groups);
            for _ in 0..n_groups {
                state = state.wrapping_mul(1103515245).wrapping_add(12345);
                ids.push((state % 24) as u8);
            }
            let bytes = encode_compact(&ids).unwrap();
            let groups = decode_compact(&bytes, n_groups, 1.0).unwrap();
            for (id, g) in ids.iter().zip(groups.iter()) {
                let recovered = state::id_from_state(g.p1, g.p2, g.s1, g.s2).unwrap();
                assert_eq!(*id, recovered);
            }
        }
    }

    #[test]
    fn compact_cross_byte_boundaries() {
        for offset_groups in 0..16u8 {
            let mut ids = vec![0u8; offset_groups as usize];
            ids.push(23);
            ids.push(7);
            ids.push(15);
            let bytes = encode_compact(&ids).unwrap();
            let groups = decode_compact(&bytes, ids.len(), 1.0).unwrap();
            for (id, g) in ids.iter().zip(groups.iter()) {
                let recovered = state::id_from_state(g.p1, g.p2, g.s1, g.s2).unwrap();
                assert_eq!(*id, recovered);
            }
        }
    }

    #[test]
    fn compact_truncated_bitstream_rejected() {
        let ids = vec![0u8, 1, 2, 3, 4];
        let bytes = encode_compact(&ids).unwrap();
        if bytes.len() > 1 {
            let truncated = &bytes[..bytes.len() - 1];
            let result = decode_compact(truncated, 5, 1.0);
            assert!(result.is_err(), "truncated stream should be rejected");
        }
    }

    #[test]
    fn native_roundtrip_all_states() {
        let groups: Vec<_> = (0..=23)
            .map(|id| TernisGroup::from_state_id(id, 1.0).unwrap())
            .collect();
        let bytes = encode_native(&groups).unwrap();
        assert_eq!(bytes.len(), 24);
        let decoded = decode_native(&bytes, 1.0).unwrap();
        for (a, b) in groups.iter().zip(decoded.iter()) {
            assert_eq!(a.p1, b.p1);
            assert_eq!(a.p2, b.p2);
            assert_eq!(a.s1, b.s1);
            assert_eq!(a.s2, b.s2);
        }
    }

    #[test]
    fn native_invalid_pos_rejected() {
        for pos in 6u8..=7 {
            let byte = pos << 5;
            assert!(!is_valid_native(byte));
            assert!(matches!(
                decode_native_one(byte, 1.0),
                Err(TernisError::InvalidPos { .. })
            ));
        }
    }

    #[test]
    fn native_reserved_bits_must_be_zero() {
        let with_rsv_hi = 0b0001_0000;
        let with_rsv_lo = 0b0000_0001;
        assert!(!is_valid_native(with_rsv_hi));
        assert!(!is_valid_native(with_rsv_lo));
        assert!(decode_native_one(with_rsv_hi, 1.0).is_err());
        assert!(decode_native_one(with_rsv_lo, 1.0).is_err());
    }

    #[test]
    fn bitstream_padding_bits_are_zero() {
        let bytes = encode_compact(&[0u8]).unwrap();
        assert_eq!(bytes.len(), 1);
        assert_eq!(bytes[0] & 0b0000_0111, 0);
    }
}

// ---------------------------------------------------------------------------
// Gate B Tests — Numerical Correctness
// ---------------------------------------------------------------------------

#[cfg(test)]
mod gate_b {
    use super::*;

    fn make_groups_from_ids(ids: &[u8], scale: f32) -> Vec<TernisGroup> {
        ids.iter()
            .map(|&id| TernisGroup::from_state_id(id, scale).unwrap())
            .collect()
    }

    #[test]
    fn packed_matches_dense_single_group() {
        for id in 0u8..=23 {
            let groups = make_groups_from_ids(&[id], 1.0);
            let dense = expand_to_dense(&groups);
            assert_eq!(dense.len(), 4);

            for a0 in -2..=2 {
                for a1 in -2..=2 {
                    for a2 in -2..=2 {
                        for a3 in -2..=2 {
                            let acts = [a0, a1, a2, a3];
                            let y_packed = packed_dot_i64(&groups, &acts);
                            let y_dense = dense_dot_i64(&dense, &acts);
                            assert_eq!(y_packed, y_dense, "Mismatch state={} acts={:?}", id, acts);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn packed_matches_dense_multi_group() {
        let ids: Vec<u8> = (0..=23).cycle().take(48).collect();
        let groups = make_groups_from_ids(&ids, 1.0);
        let dense = expand_to_dense(&groups);

        let mut acts = Vec::with_capacity(dense.len());
        let mut s = 1i32;
        for _ in 0..dense.len() {
            s = s.wrapping_mul(1103515245).wrapping_add(12345);
            acts.push((s % 17) - 8);
        }

        let y_packed = packed_dot_i64(&groups, &acts);
        let y_dense = dense_dot_i64(&dense, &acts);
        assert_eq!(y_packed, y_dense);
    }

    #[test]
    fn packed_matches_dense_with_tail_padding() {
        let ids = vec![3u8, 11u8];
        let groups = make_groups_from_ids(&ids, 1.0);
        let dense = expand_to_dense(&groups);

        let acts = vec![1, -2, 3, 0, 4, 0, 0, 0];
        let y_packed = packed_dot_i64(&groups, &acts);
        let y_dense = dense_dot_i64(&dense, &acts);
        assert_eq!(y_packed, y_dense);
    }

    #[test]
    fn scale_applied_after_integer_acc() {
        let groups = make_groups_from_ids(&[0], 2.5);
        let acts = [1, 1, 0, 0];
        let y_i = packed_dot_i64(&groups, &acts);
        assert_eq!(y_i, 2);
        let y_f = (y_i as f32) * groups[0].scale;
        assert_eq!(y_f, 5.0);
    }
}

// ---------------------------------------------------------------------------
// Adversarial / Property-style Tests (deterministic fuzz-like)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod adversarial {
    use super::*;
    use ternis_codec::compact::{decode_compact, encode_compact};
    use ternis_codec::native::{decode_native, encode_native};

    /// Simple deterministic PRNG (LCG)
    struct Prng(u64);
    impl Prng {
        fn next_u32(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 32) as u32
        }
        fn next_range(&mut self, max: u32) -> u32 {
            self.next_u32() % max
        }
    }

    #[test]
    fn property_compact_encode_decode_identity() {
        let mut rng = Prng(0xC0FFEE);
        for trial in 0..200 {
            let n = (rng.next_range(128) + 1) as usize;
            let ids: Vec<u8> = (0..n).map(|_| rng.next_range(24) as u8).collect();
            let bytes = encode_compact(&ids).unwrap();
            let groups = decode_compact(&bytes, n, 1.0).unwrap();
            assert_eq!(groups.len(), n, "trial {}", trial);
            for (id, g) in ids.iter().zip(groups.iter()) {
                let recovered = state::id_from_state(g.p1, g.p2, g.s1, g.s2).unwrap();
                assert_eq!(*id, recovered, "trial {} state mismatch", trial);
            }
        }
    }

    #[test]
    fn property_native_encode_decode_identity() {
        let mut rng = Prng(0xDEADBEEF);
        for _trial in 0..200 {
            let n = (rng.next_range(64) + 1) as usize;
            let groups: Vec<_> = (0..n)
                .map(|_| {
                    let id = rng.next_range(24) as u8;
                    TernisGroup::from_state_id(id, 1.0).unwrap()
                })
                .collect();
            let bytes = encode_native(&groups).unwrap();
            let decoded = decode_native(&bytes, 1.0).unwrap();
            assert_eq!(groups.len(), decoded.len());
            for (a, b) in groups.iter().zip(decoded.iter()) {
                assert_eq!(a.p1, b.p1);
                assert_eq!(a.p2, b.p2);
                assert_eq!(a.s1, b.s1);
                assert_eq!(a.s2, b.s2);
            }
        }
    }

    #[test]
    fn property_packed_equals_dense_random() {
        let mut rng = Prng(0xBADC0FFE);
        for trial in 0..100 {
            let n_groups = (rng.next_range(32) + 1) as usize;
            let ids: Vec<u8> = (0..n_groups).map(|_| rng.next_range(24) as u8).collect();
            let groups: Vec<_> = ids
                .iter()
                .map(|&id| TernisGroup::from_state_id(id, 1.0).unwrap())
                .collect();
            let dense = expand_to_dense(&groups);

            let mut acts = Vec::with_capacity(dense.len());
            for _ in 0..dense.len() {
                // activations in a realistic int8-ish range
                let v = (rng.next_range(256) as i32) - 128;
                acts.push(v);
            }

            let y_p = packed_dot_i64(&groups, &acts);
            let y_d = dense_dot_i64(&dense, &acts);
            assert_eq!(y_p, y_d, "trial {} numerical mismatch", trial);
        }
    }

    #[test]
    fn adversarial_all_zero_activations() {
        let groups: Vec<_> = (0..=23)
            .map(|id| TernisGroup::from_state_id(id, 1.0).unwrap())
            .collect();
        let acts = vec![0i32; groups.len() * 4];
        assert_eq!(packed_dot_i64(&groups, &acts), 0);
        assert_eq!(dense_dot_i64(&expand_to_dense(&groups), &acts), 0);
    }

    #[test]
    fn adversarial_extreme_activations() {
        // Near i32 edges but still safe for i64 accumulation with 24 groups
        let groups: Vec<_> = (0..=23)
            .map(|id| TernisGroup::from_state_id(id, 1.0).unwrap())
            .collect();
        let mut acts = vec![0i32; 96];
        for (i, a) in acts.iter_mut().enumerate().take(96) {
            *a = if i % 2 == 0 { 1_000_000 } else { -1_000_000 };
        }
        let y_p = packed_dot_i64(&groups, &acts);
        let y_d = dense_dot_i64(&expand_to_dense(&groups), &acts);
        assert_eq!(y_p, y_d);
    }

    #[test]
    fn adversarial_native_random_invalid_bytes() {
        let mut rng = Prng(0xF00DBABE);
        let mut rejected = 0;
        for _ in 0..500 {
            let byte = rng.next_u32() as u8;
            if !is_valid_native(byte) {
                assert!(decode_native_one(byte, 1.0).is_err());
                rejected += 1;
            }
        }
        // Sanity: we should have hit many invalid encodings
        assert!(rejected > 50, "expected many invalid native bytes");
    }

    #[test]
    fn adversarial_compact_empty() {
        let bytes = encode_compact(&[]).unwrap();
        assert!(bytes.is_empty());
        let groups = decode_compact(&bytes, 0, 1.0).unwrap();
        assert!(groups.is_empty());
    }

    #[test]
    fn adversarial_single_bit_flip_native() {
        // Take a valid native encoding and flip each bit; most should become invalid
        // or decode to a different valid state. We only check that valid ones
        // still round-trip cleanly.
        let g = TernisGroup::from_state_id(5, 1.0).unwrap();
        let byte = encode_native(&[g]).unwrap()[0];
        for bit in 0..8 {
            let flipped = byte ^ (1u8 << bit);
            if is_valid_native(flipped) {
                let decoded = decode_native_one(flipped, 1.0).unwrap();
                // Re-encode must be stable
                let re = encode_native(&[decoded]).unwrap()[0];
                assert_eq!(re, flipped);
            } else {
                assert!(decode_native_one(flipped, 1.0).is_err());
            }
        }
    }
}
