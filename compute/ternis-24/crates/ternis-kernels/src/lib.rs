//! TERNIS-24 Hardware Kernels
//!
//! v0.1 status: **Skeleton only**. No real SIMD implementations yet.
//! Gate A + Gate B must pass before any kernel claims correctness.
//!
//! Planned backends:
//! - x86: AVX2, AVX-512
//! - ARM: NEON, SVE
//! - RISC-V: RVV
//! - portable: pure Rust fallback (already covered by ternis-core scalar)

pub mod arm;
pub mod fused;
pub mod portable;
pub mod riscv;
pub mod x86;

pub use fused::dot_compact_fused_i64;

/// Dispatch trait that every backend must implement.
/// All implementations must match the Scalar / Dense Oracle bit-exactly
/// on the integer accumulator path.
pub trait TernisKernel {
    /// Compute integer accumulator for one output channel.
    /// `activations` length must be >= groups.len() * 4
    fn dot_i64(&self, groups: &[ternis_spec::TernisGroup], activations: &[i32]) -> i64;

    /// Human-readable backend name for diagnostics and benchmarks.
    fn kernel_name(&self) -> &'static str {
        "portable"
    }
}

/// Returns the best available kernel for the current host.
pub fn select_kernel() -> Box<dyn TernisKernel> {
    #[cfg(target_arch = "x86_64")]
    {
        if let Some(k) = x86::try_avx2() {
            return Box::new(k);
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if let Some(k) = arm::try_neon() {
            return Box::new(k);
        }
    }
    Box::new(portable::PortableKernel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ternis_spec::TernisGroup;

    fn make_groups(ids: &[u8]) -> Vec<TernisGroup> {
        ids.iter()
            .map(|&id| TernisGroup::from_state_id(id, 1.0).unwrap())
            .collect()
    }

    fn lcg_next(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *state
    }

    #[test]
    fn selected_kernel_matches_portable_all_24_states() {
        let portable = portable::PortableKernel;
        let selected = select_kernel();
        let acts = [11i32, -23, 37, -53];

        for id in 0u8..=23 {
            let groups = make_groups(&[id]);
            assert_eq!(
                selected.dot_i64(&groups, &acts),
                portable.dot_i64(&groups, &acts),
                "kernel {} mismatch for state {id}",
                selected.kernel_name()
            );
        }
    }

    #[test]
    fn selected_kernel_matches_portable_various_lengths() {
        let portable = portable::PortableKernel;
        let selected = select_kernel();
        let lengths = [0usize, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 63, 64, 65];
        let mut seed = 0xDEAD_BEEF_CAFE_BABEu64;

        for &len in &lengths {
            let ids: Vec<u8> = (0..len).map(|_| (lcg_next(&mut seed) % 24) as u8).collect();
            let groups = make_groups(&ids);
            let acts: Vec<i32> = (0..len * 4)
                .map(|_| (lcg_next(&mut seed) >> 32) as i32)
                .collect();

            assert_eq!(
                selected.dot_i64(&groups, &acts),
                portable.dot_i64(&groups, &acts),
                "kernel {} mismatch at len={len}",
                selected.kernel_name()
            );
        }
    }

    #[test]
    fn selected_kernel_extreme_activations_no_overflow() {
        let portable = portable::PortableKernel;
        let selected = select_kernel();
        let extreme = [i32::MIN, i32::MAX, 0, -1, 1];

        let mut ids = Vec::new();
        let mut acts = Vec::new();
        for id in 0u8..=23 {
            for &a in &extreme {
                ids.push(id);
                acts.extend_from_slice(&[a, i32::MIN, i32::MAX, a.wrapping_add(1).wrapping_neg()]);
            }
        }
        let groups = make_groups(&ids);
        let expected = portable.dot_i64(&groups, &acts);
        let actual = selected.dot_i64(&groups, &acts);
        assert_eq!(actual, expected, "extreme activation mismatch");

        // Specifically verify -i32::MIN in i64 == +2147483648
        let g = make_groups(&[3]); // (0, 1), (-1, -1)
        assert_eq!(selected.dot_i64(&g, &[i32::MIN, 0, 0, 0]), 2147483648i64);
    }

    #[test]
    fn selected_kernel_large_random_4096_groups() {
        let portable = portable::PortableKernel;
        let selected = select_kernel();
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let n = 4096usize;
        let ids: Vec<u8> = (0..n).map(|_| (lcg_next(&mut seed) % 24) as u8).collect();
        let groups = make_groups(&ids);
        let acts: Vec<i32> = (0..n * 4)
            .map(|_| (lcg_next(&mut seed) >> 32) as i32)
            .collect();

        assert_eq!(
            selected.dot_i64(&groups, &acts),
            portable.dot_i64(&groups, &acts)
        );
    }
}
