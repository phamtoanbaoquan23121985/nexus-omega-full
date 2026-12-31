//! TERNIS-24 Codec — Compact (5-bit) and Native (8-bit)

pub mod bitstream;
pub mod compact;
pub mod native;

pub use bitstream::{BitReader, BitWriter};
pub use compact::{compact_to_native, decode_compact, decode_compact_fast, encode_compact};
pub use native::{decode_native, encode_native, is_valid_native};
