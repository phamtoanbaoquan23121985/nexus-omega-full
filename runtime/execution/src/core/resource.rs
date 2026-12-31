use serde::{Deserialize, Serialize};

/// Resource limits keeping address-space/CPU-time limits semantically distinct
/// from delegated hard memory limits and CPU bandwidth quotas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBudget {
    /// Address-space limit (`RLIMIT_AS` on Linux).
    pub memory_max_bytes: Option<u64>,
    /// Delegated hard memory limit (distinct from address-space limit).
    pub hard_memory_max_bytes: Option<u64>,
    /// CPU time limit in seconds (`RLIMIT_CPU` on Linux).
    pub cpu_time_seconds: Option<u64>,
    /// CPU bandwidth quota in microseconds (`cpu.max` on Linux; requires `cpu_period_us`).
    pub cpu_quota_us: Option<u64>,
    /// CPU bandwidth period in microseconds (`cpu.max` on Linux; requires `cpu_quota_us`).
    pub cpu_period_us: Option<u64>,
    /// Maximum number of tasks/processes (`pids.max` on Linux).
    pub pids_max: Option<u64>,
    /// GPU memory budget (currently unsupported / fail-closed).
    pub gpu_memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceAccounting {
    pub peak_memory_bytes: u64,
    pub cpu_time_us: u64,
    pub elapsed_us: u64,
}
