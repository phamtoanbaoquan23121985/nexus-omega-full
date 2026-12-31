use thiserror::Error;

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum TernisError {
    #[error("Invalid state ID: {0} (must be 0..=23)")]
    InvalidStateId(u8),

    #[error("Invalid Native encoding: POS={pos} (must be 0..=5)")]
    InvalidPos { pos: u8 },

    #[error("Invalid Native encoding: reserved bits must be zero")]
    InvalidReservedBits,

    #[error("Bitstream error: {0}")]
    Bitstream(String),

    #[error("Dimension error: {0}")]
    Dimension(String),

    #[error("Numerical contract violation: {0}")]
    Numerical(String),
}

pub type Result<T> = std::result::Result<T, TernisError>;
