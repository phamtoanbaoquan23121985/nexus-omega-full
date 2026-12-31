//! Deterministic Execution Receipt with SHA-256 integrity hash.
//!
//! Note: `receipt_digest` is a SHA-256 **integrity hash** for detecting tampering
//! or accidental corruption. It is **not** a cryptographic digital signature and
//! does not authenticate the identity of the receipt producer.

use crate::resource::MemoryBreakdown;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionReceipt {
    pub ciu_identity: String,
    pub model_digest: String,
    pub execution_contract_digest: String,
    pub encoding: String,
    pub backend_used: String,
    pub num_groups: usize,
    pub acc_i64: i64,
    pub y_f32: f32,
    pub output_digest: String,
    pub result_status: String,
    pub memory_breakdown: MemoryBreakdown,
    /// Non-deterministic wall-clock timing (excluded from `receipt_digest` for reproducibility).
    pub elapsed_us: u64,
    /// SHA-256 integrity hash over canonical deterministic receipt fields.
    pub receipt_digest: String,
}

impl ExecutionReceipt {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ciu_identity: String,
        model_digest: String,
        execution_contract_digest: String,
        encoding: String,
        backend_used: String,
        num_groups: usize,
        acc_i64: i64,
        y_f32: f32,
        memory_breakdown: MemoryBreakdown,
        elapsed_us: u64,
    ) -> Self {
        let output_digest = compute_output_digest(acc_i64, y_f32);
        let mut r = Self {
            ciu_identity,
            model_digest,
            execution_contract_digest,
            encoding,
            backend_used,
            num_groups,
            acc_i64,
            y_f32,
            output_digest,
            result_status: "ok".into(),
            memory_breakdown,
            elapsed_us,
            receipt_digest: String::new(),
        };
        r.receipt_digest = r.compute_digest();
        r
    }

    /// Compute deterministic SHA-256 over canonical receipt fields (excluding `elapsed_us`).
    pub fn compute_digest(&self) -> String {
        let expected_output = compute_output_digest(self.acc_i64, self.y_f32);
        let mut hasher = Sha256::new();
        hasher.update(self.ciu_identity.as_bytes());
        hasher.update(b"|");
        hasher.update(self.model_digest.as_bytes());
        hasher.update(b"|");
        hasher.update(self.execution_contract_digest.as_bytes());
        hasher.update(b"|");
        hasher.update(self.encoding.as_bytes());
        hasher.update(b"|");
        hasher.update(self.backend_used.as_bytes());
        hasher.update(b"|");
        hasher.update(self.num_groups.to_le_bytes());
        hasher.update(b"|");
        hasher.update(expected_output.as_bytes());
        hasher.update(b"|");
        hasher.update(self.output_digest.as_bytes());
        hasher.update(b"|");
        hasher.update(self.result_status.as_bytes());
        hasher.update(b"|");
        hasher.update(self.memory_breakdown.total_bytes().to_le_bytes());
        format!("sha256:{}", hex::encode(hasher.finalize()))
    }

    /// Verify that the receipt fields and output digest have not been tampered with.
    pub fn verify_digest(&self) -> bool {
        self.output_digest == compute_output_digest(self.acc_i64, self.y_f32)
            && self.receipt_digest == self.compute_digest()
    }
}

/// Compute `sha256:<hex>` digest over `(acc_i64, y_f32)`.
pub fn compute_output_digest(acc_i64: i64, y_f32: f32) -> String {
    let mut hasher = Sha256::new();
    hasher.update(acc_i64.to_le_bytes());
    hasher.update(y_f32.to_bits().to_le_bytes());
    format!("sha256:{}", hex::encode(hasher.finalize()))
}
