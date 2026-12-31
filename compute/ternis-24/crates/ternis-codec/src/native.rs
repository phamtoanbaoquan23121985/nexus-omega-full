//! TERNIS-24 Native Encoding (8 bits / group)
//!
//! Bit layout (locked):
//!   7 6 5 | 4 3 | 2 | 1 | 0
//!    POS  | RSV | S1| S2| RSV

use ternis_spec::{state, Result, TernisError, TernisGroup};

/// Check whether a raw Native byte is valid
pub fn is_valid_native(byte: u8) -> bool {
    let pos = (byte >> 5) & 0b111;
    let rsv_hi = (byte >> 3) & 0b11;
    let rsv_lo = byte & 0b1;
    pos <= 5 && rsv_hi == 0 && rsv_lo == 0
}

/// Encode one group into a Native byte
pub fn encode_native_one(p1: u8, p2: u8, s1: i8, s2: i8) -> Result<u8> {
    let pos_index = state::POSITION_PAIRS
        .iter()
        .position(|&(a, b)| a == p1 && b == p2)
        .ok_or(TernisError::InvalidStateId(255))? as u8;

    if pos_index > 5 {
        return Err(TernisError::InvalidPos { pos: pos_index });
    }

    let s1_bit = if s1 < 0 { 1u8 } else { 0u8 };
    let s2_bit = if s2 < 0 { 1u8 } else { 0u8 };

    // POS (7-5) | RSV=00 (4-3) | S1 (2) | S2 (1) | RSV=0 (0)
    let byte = (pos_index << 5) | (s1_bit << 2) | (s2_bit << 1);
    Ok(byte)
}

/// Decode one Native byte into a TernisGroup
pub fn decode_native_one(byte: u8, scale: f32) -> Result<TernisGroup> {
    if !is_valid_native(byte) {
        let pos = (byte >> 5) & 0b111;
        if pos > 5 {
            return Err(TernisError::InvalidPos { pos });
        }
        return Err(TernisError::InvalidReservedBits);
    }

    let pos_index = (byte >> 5) & 0b111;
    let s1_bit = (byte >> 2) & 1;
    let s2_bit = (byte >> 1) & 1;

    let (p1, p2) = state::POSITION_PAIRS[pos_index as usize];
    let s1 = if s1_bit == 0 { 1i8 } else { -1i8 };
    let s2 = if s2_bit == 0 { 1i8 } else { -1i8 };

    Ok(TernisGroup {
        p1,
        p2,
        s1,
        s2,
        scale,
    })
}

/// Encode a sequence of groups
pub fn encode_native(groups: &[TernisGroup]) -> Result<Vec<u8>> {
    groups
        .iter()
        .map(|g| encode_native_one(g.p1, g.p2, g.s1, g.s2))
        .collect()
}

/// Decode a sequence of Native bytes
pub fn decode_native(data: &[u8], scale: f32) -> Result<Vec<TernisGroup>> {
    data.iter().map(|&b| decode_native_one(b, scale)).collect()
}
