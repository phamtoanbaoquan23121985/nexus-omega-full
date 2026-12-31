//! Official 24-state mapping for TERNIS-24 v0.1
//!
//! Ordering is lexicographic on (p1, p2) then sign_code.
//! This table is the Single Source of Truth.

use crate::errors::{Result, TernisError};

/// Position pairs (p1 < p2) in locked order
pub const POSITION_PAIRS: [(u8, u8); 6] = [
    (0, 1), // index 0
    (0, 2), // index 1
    (0, 3), // index 2
    (1, 2), // index 3
    (1, 3), // index 4
    (2, 3), // index 5
];

/// Sign patterns: (s1, s2) where 0 → +1, 1 → −1
pub const SIGN_PATTERNS: [(i8, i8); 4] = [
    (1, 1),   // code 0
    (1, -1),  // code 1
    (-1, 1),  // code 2
    (-1, -1), // code 3
];

/// Fully expanded state table: StateId → (p1, p2, s1, s2)
/// Index = state_id (0..23)
pub fn state_from_id(id: u8) -> Result<(u8, u8, i8, i8)> {
    if id > 23 {
        return Err(TernisError::InvalidStateId(id));
    }
    let pos_index = (id / 4) as usize;
    let sign_code = (id % 4) as usize;
    let (p1, p2) = POSITION_PAIRS[pos_index];
    let (s1, s2) = SIGN_PATTERNS[sign_code];
    Ok((p1, p2, s1, s2))
}

/// Inverse: (p1, p2, s1, s2) → StateId
pub fn id_from_state(p1: u8, p2: u8, s1: i8, s2: i8) -> Result<u8> {
    // Find position index
    let pos_index = POSITION_PAIRS
        .iter()
        .position(|&(a, b)| a == p1 && b == p2)
        .ok_or(TernisError::InvalidStateId(255))?;

    // Find sign code
    let sign_code = SIGN_PATTERNS
        .iter()
        .position(|&(a, b)| a == s1 && b == s2)
        .ok_or(TernisError::InvalidStateId(255))?;

    Ok((pos_index * 4 + sign_code) as u8)
}

/// All 24 valid state IDs
pub fn all_state_ids() -> impl Iterator<Item = u8> {
    0u8..=23
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_24_states_roundtrip() {
        for id in all_state_ids() {
            let (p1, p2, s1, s2) = state_from_id(id).unwrap();
            let recovered = id_from_state(p1, p2, s1, s2).unwrap();
            assert_eq!(id, recovered, "State {} failed roundtrip", id);
        }
    }

    #[test]
    fn no_duplicate_states() {
        let mut seen = std::collections::HashSet::new();
        for id in all_state_ids() {
            let state = state_from_id(id).unwrap();
            assert!(seen.insert(state), "Duplicate state for id {}", id);
        }
        assert_eq!(seen.len(), 24);
    }

    #[test]
    fn invalid_state_id_rejected() {
        assert!(state_from_id(24).is_err());
        assert!(state_from_id(255).is_err());
    }
}
