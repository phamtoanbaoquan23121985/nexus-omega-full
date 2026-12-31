use thiserror::Error;

#[derive(Error, Debug)]
pub enum CiuError {
    #[error("Schema validation failed: {0}")]
    SchemaValidation(String),

    #[error("Canonical serialization failed: {0}")]
    Canonicalization(String),

    #[error("Identity calculation failed: {0}")]
    Identity(String),

    #[error("Invalid CIU: {0}")]
    Invalid(String),

    #[error("Unsupported feature: {0}")]
    Unsupported(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, CiuError>;
