use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBudget {
    pub memory_max_bytes: Option<u64>,
    pub cpu_time_seconds: Option<u64>,
    pub pids_max: Option<u64>,
    pub gpu_memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceAccounting {
    pub peak_memory_bytes: u64,
    pub cpu_time_us: u64,
    pub elapsed_us: u64,
}
