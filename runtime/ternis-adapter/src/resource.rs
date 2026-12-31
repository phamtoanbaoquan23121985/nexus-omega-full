//! CIU memory boundary enforcement and 6-component peak memory accounting.

use crate::{AdapterError, Result};
use ciu_spec::schema::{Ciu, ComputeWorkload};
use serde::{Deserialize, Serialize};

/// Peak memory breakdown covering all required workload buffers:
/// `M_total = M_model + M_decoded + M_activation + M_output + M_workspace + M_metadata`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBreakdown {
    pub model_bytes: u64,
    pub decoded_bytes: u64,
    pub activation_bytes: u64,
    pub output_bytes: u64,
    pub workspace_bytes: u64,
    pub metadata_bytes: u64,
}

impl MemoryBreakdown {
    pub fn total_bytes(&self) -> u64 {
        self.model_bytes
            .saturating_add(self.decoded_bytes)
            .saturating_add(self.activation_bytes)
            .saturating_add(self.output_bytes)
            .saturating_add(self.workspace_bytes)
            .saturating_add(self.metadata_bytes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountingMetrics {
    pub memory_used_bytes: u64,
    pub elapsed_us: u64,
    pub num_groups: usize,
}

/// Enforce `compute.max_memory <= ciu.resources.memory.limit` (if set) and
/// `breakdown.total_bytes() <= compute.max_memory`.
pub fn check_memory_budget(
    ciu: &Ciu,
    compute: &ComputeWorkload,
    breakdown: &MemoryBreakdown,
) -> Result<()> {
    if let Some(ciu_limit) = ciu.resources.memory.limit {
        if compute.max_memory > ciu_limit {
            return Err(AdapterError::MemoryLimitExceeded {
                reason: format!(
                    "compute.maxMemory ({}) exceeds CIU resources.memory.limit ({ciu_limit})",
                    compute.max_memory
                ),
            });
        }
    }
    let total = breakdown.total_bytes();
    if total > compute.max_memory {
        return Err(AdapterError::MemoryLimitExceeded {
            reason: format!(
                "peak workload memory ({total} bytes) exceeds compute.maxMemory ({})",
                compute.max_memory
            ),
        });
    }
    Ok(())
}
