//! x86 backends (AVX2 / AVX-512)
//!
//! `Avx2Kernel` accumulates 4 `TernisGroup`s per iteration in 4x `i64` lanes.
//! Signs are applied *after* sign-extending `i32` activations to `i64`, so
//! `i32::MIN` never overflows.

#[cfg(target_arch = "x86_64")]
use crate::TernisKernel;
#[cfg(target_arch = "x86_64")]
use ternis_spec::TernisGroup;

/// AVX2 SIMD kernel (4 groups / iteration, 4x `i64` accumulator lanes).
pub struct Avx2Kernel;

/// Placeholder for future AVX-512 kernel.
pub struct Avx512Kernel;

#[cfg(target_arch = "x86_64")]
pub fn try_avx2() -> Option<Avx2Kernel> {
    if std::is_x86_feature_detected!("avx2") {
        Some(Avx2Kernel)
    } else {
        None
    }
}

#[cfg(target_arch = "x86_64")]
impl TernisKernel for Avx2Kernel {
    fn dot_i64(&self, groups: &[TernisGroup], activations: &[i32]) -> i64 {
        assert!(
            activations.len() >= groups.len() * 4,
            "activations slice too short for groups"
        );
        // SAFETY: `try_avx2()` checks `is_x86_feature_detected!("avx2")` before
        // constructing `Avx2Kernel`. To keep direct construction safe on hosts
        // without AVX2, guard here as well.
        if std::is_x86_feature_detected!("avx2") {
            unsafe { dot_i64_avx2(groups, activations) }
        } else {
            crate::portable::PortableKernel.dot_i64(groups, activations)
        }
    }

    fn kernel_name(&self) -> &'static str {
        "avx2"
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn dot_i64_avx2(groups: &[TernisGroup], activations: &[i32]) -> i64 {
    use std::arch::x86_64::*;

    let mut acc = _mm256_setzero_si256();
    let chunks = groups.len() / 4;

    for c in 0..chunks {
        let g_base = c * 4;
        let a_base = g_base * 4;

        let g0 = &groups[g_base];
        let g1 = &groups[g_base + 1];
        let g2 = &groups[g_base + 2];
        let g3 = &groups[g_base + 3];

        // Gather the 4 first/second activations for the 4 groups.
        let p1_vals = _mm_setr_epi32(
            activations[a_base + g0.p1 as usize],
            activations[a_base + 4 + g1.p1 as usize],
            activations[a_base + 8 + g2.p1 as usize],
            activations[a_base + 12 + g3.p1 as usize],
        );
        let p2_vals = _mm_setr_epi32(
            activations[a_base + g0.p2 as usize],
            activations[a_base + 4 + g1.p2 as usize],
            activations[a_base + 8 + g2.p2 as usize],
            activations[a_base + 12 + g3.p2 as usize],
        );

        // Sign-extend i32 -> i64 before applying sign so -i32::MIN cannot overflow.
        let v1 = _mm256_cvtepi32_epi64(p1_vals);
        let v2 = _mm256_cvtepi32_epi64(p2_vals);

        // Sign mask: 0i64 for +1, -1i64 (all ones) for -1.
        // Conditional negate in two's complement: (v ^ mask) - mask.
        let m1 = _mm256_setr_epi64x(
            if g0.s1 < 0 { -1 } else { 0 },
            if g1.s1 < 0 { -1 } else { 0 },
            if g2.s1 < 0 { -1 } else { 0 },
            if g3.s1 < 0 { -1 } else { 0 },
        );
        let m2 = _mm256_setr_epi64x(
            if g0.s2 < 0 { -1 } else { 0 },
            if g1.s2 < 0 { -1 } else { 0 },
            if g2.s2 < 0 { -1 } else { 0 },
            if g3.s2 < 0 { -1 } else { 0 },
        );

        let s1 = _mm256_sub_epi64(_mm256_xor_si256(v1, m1), m1);
        let s2 = _mm256_sub_epi64(_mm256_xor_si256(v2, m2), m2);

        acc = _mm256_add_epi64(acc, _mm256_add_epi64(s1, s2));
    }

    // Horizontal sum of 4x i64 lanes.
    let mut lanes = [0i64; 4];
    _mm256_storeu_si256(lanes.as_mut_ptr() as *mut __m256i, acc);
    let mut sum = lanes[0] + lanes[1] + lanes[2] + lanes[3];

    // Scalar tail for remaining groups.
    for (gi, group) in groups.iter().enumerate().skip(chunks * 4) {
        let base = gi * 4;
        sum += group.contribute_i64(
            activations[base],
            activations[base + 1],
            activations[base + 2],
            activations[base + 3],
        );
    }

    sum
}
