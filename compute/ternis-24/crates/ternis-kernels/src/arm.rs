//! ARM backends (NEON / SVE)
//!
//! `NeonKernel` accumulates 2 `TernisGroup`s per iteration in 2x `i64` lanes on `aarch64`.

use crate::TernisKernel;
use ternis_spec::TernisGroup;

pub struct NeonKernel;
pub struct SveKernel;

#[cfg(target_arch = "aarch64")]
pub fn try_neon() -> Option<NeonKernel> {
    if std::arch::is_aarch64_feature_detected!("neon") {
        Some(NeonKernel)
    } else {
        None
    }
}

#[cfg(target_arch = "aarch64")]
impl TernisKernel for NeonKernel {
    fn dot_i64(&self, groups: &[TernisGroup], activations: &[i32]) -> i64 {
        assert!(
            activations.len() >= groups.len() * 4,
            "activations slice too short for groups"
        );
        if std::arch::is_aarch64_feature_detected!("neon") {
            unsafe { dot_i64_neon(groups, activations) }
        } else {
            crate::portable::PortableKernel.dot_i64(groups, activations)
        }
    }

    fn kernel_name(&self) -> &'static str {
        "neon"
    }
}

#[cfg(not(target_arch = "aarch64"))]
impl TernisKernel for NeonKernel {
    fn dot_i64(&self, groups: &[TernisGroup], activations: &[i32]) -> i64 {
        crate::portable::PortableKernel.dot_i64(groups, activations)
    }

    fn kernel_name(&self) -> &'static str {
        "neon-fallback-portable"
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn dot_i64_neon(groups: &[TernisGroup], activations: &[i32]) -> i64 {
    use std::arch::aarch64::*;

    let mut acc = vdupq_n_s64(0);
    let chunks = groups.len() / 2;

    for c in 0..chunks {
        let g_base = c * 2;
        let a_base = g_base * 4;
        let g0 = &groups[g_base];
        let g1 = &groups[g_base + 1];

        let p1_arr = [
            activations[a_base + g0.p1 as usize],
            activations[a_base + 4 + g1.p1 as usize],
        ];
        let p2_arr = [
            activations[a_base + g0.p2 as usize],
            activations[a_base + 4 + g1.p2 as usize],
        ];

        let p1_i32 = vld1_s32(p1_arr.as_ptr());
        let p2_i32 = vld1_s32(p2_arr.as_ptr());

        let mut v1 = vmovl_s32(p1_i32);
        let mut v2 = vmovl_s32(p2_i32);

        if g0.s1 < 0 {
            v1 = vsetq_lane_s64(-vgetq_lane_s64(v1, 0), v1, 0);
        }
        if g1.s1 < 0 {
            v1 = vsetq_lane_s64(-vgetq_lane_s64(v1, 1), v1, 1);
        }
        if g0.s2 < 0 {
            v2 = vsetq_lane_s64(-vgetq_lane_s64(v2, 0), v2, 0);
        }
        if g1.s2 < 0 {
            v2 = vsetq_lane_s64(-vgetq_lane_s64(v2, 1), v2, 1);
        }

        acc = vaddq_s64(acc, vaddq_s64(v1, v2));
    }

    let mut sum = vgetq_lane_s64(acc, 0) + vgetq_lane_s64(acc, 1);

    for gi in (chunks * 2)..groups.len() {
        let base = gi * 4;
        sum += groups[gi].contribute_i64(
            activations[base],
            activations[base + 1],
            activations[base + 2],
            activations[base + 3],
        );
    }

    sum
}
