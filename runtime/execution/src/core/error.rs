use thiserror::Error;

#[derive(Error, Debug)]
pub enum ExecutionError {
    #[error("unsupported capability: {0}")]
    UnsupportedCapability(String),

    #[error("policy violation: {0}")]
    PolicyViolation(String),

    #[error("invalid lifecycle transition from {from} to {to}")]
    InvalidTransition { from: String, to: String },

    #[error("cleanup failed (instance NOT marked Destroyed): {0}")]
    CleanupFailed(String),

    #[error("backend error: {0}")]
    BackendError(String),

    #[error("TERNiS-24 adapter error: {0}")]
    TernisError(String),
}

pub type Result<T> = std::result::Result<T, ExecutionError>;
