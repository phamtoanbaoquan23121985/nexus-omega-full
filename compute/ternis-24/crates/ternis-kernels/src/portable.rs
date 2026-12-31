//! Portable scalar kernel (wraps ternis-core)
//! This is the only backend that is guaranteed correct in v0.1.

use crate::TernisKernel;
use ternis_spec::TernisGroup;

pub struct PortableKernel;

impl TernisKernel for PortableKernel {
    fn dot_i64(&self, groups: &[TernisGroup], activations: &[i32]) -> i64 {
        // Re-implement the same logic as the verification oracle
        // so kernels crate does not depend on ternis-verify.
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
}
