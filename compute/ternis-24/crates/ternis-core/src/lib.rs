//! TERNIS-24 Core — Scalar Reference Kernel

pub mod quantizer;
pub mod scalar;

pub use quantizer::quantize_to_ternis_groups;
pub use scalar::{
    scalar_dot_groups, scalar_dot_i64, scalar_gemm_f32, scalar_gemm_i64, scalar_gemv,
};
