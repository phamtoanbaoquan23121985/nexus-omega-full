use crate::core::capability::BackendCapabilities;
use crate::core::error::{ExecutionError, Result};
use crate::core::resource::ResourceBudget;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SecurityTier {
    Strict,
    Standard,
    ComputeSubstrate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionPolicy {
    pub tier: SecurityTier,
    pub require_pid_isolation: bool,
    pub require_net_isolation: bool,
    pub require_syscall_filter: bool,
    pub allow_privileged: bool,
}

impl Default for ExecutionPolicy {
    fn default() -> Self {
        Self {
            tier: SecurityTier::Standard,
            require_pid_isolation: false,
            require_net_isolation: false,
            require_syscall_filter: false,
            allow_privileged: false,
        }
    }
}

/// Fail-closed policy evaluation against real backend capabilities.
/// Never silently downgrades a requested security tier or resource budget.
pub fn validate_policy(
    caps: &BackendCapabilities,
    policy: &ExecutionPolicy,
    budget: &ResourceBudget,
) -> Result<()> {
    if policy.require_pid_isolation && !caps.pid_isolation.is_supported() {
        return Err(ExecutionError::UnsupportedCapability(
            "pid_isolation".into(),
        ));
    }
    if policy.require_net_isolation && !caps.net_isolation.is_supported() {
        return Err(ExecutionError::UnsupportedCapability(
            "net_isolation".into(),
        ));
    }
    if policy.require_syscall_filter && !caps.syscall_filter.is_supported() {
        return Err(ExecutionError::UnsupportedCapability(
            "syscall_filter".into(),
        ));
    }
    if budget.memory_max_bytes.is_some() && !caps.memory_limit.is_supported() {
        return Err(ExecutionError::UnsupportedCapability("memory_limit".into()));
    }
    if budget.cpu_time_seconds.is_some() && !caps.cpu_limit.is_supported() {
        return Err(ExecutionError::UnsupportedCapability("cpu_limit".into()));
    }
    // Validate CPU bandwidth quota completeness before checking backend delegation.
    match (budget.cpu_quota_us, budget.cpu_period_us) {
        (Some(0), _) | (_, Some(0)) => {
            return Err(ExecutionError::PolicyViolation(
                "cpu_quota_us and cpu_period_us must be > 0".into(),
            ));
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(ExecutionError::PolicyViolation(
                "incomplete CPU quota: both cpu_quota_us and cpu_period_us are required".into(),
            ));
        }
        _ => {}
    }
    let needs_resource_controller = budget.hard_memory_max_bytes.is_some()
        || budget.cpu_quota_us.is_some()
        || budget.pids_max.is_some();
    if needs_resource_controller && !caps.resource_controller.is_supported() {
        return Err(ExecutionError::UnsupportedCapability(
            "resource_controller".into(),
        ));
    }
    if budget.gpu_memory_bytes.is_some() && !caps.gpu_limit.is_supported() {
        return Err(ExecutionError::UnsupportedCapability("gpu_limit".into()));
    }
    if policy.tier == SecurityTier::Strict
        && (!caps.pid_isolation.is_supported() || !caps.syscall_filter.is_supported())
    {
        return Err(ExecutionError::PolicyViolation(
            "Strict tier requires pid_isolation and syscall_filter".into(),
        ));
    }
    // N4.5 L9: process-group signalling alone cannot contain a descendant that
    // calls setsid(). Strict tier promises containment, so it requires a real
    // resource controller (delegated cgroup / Job Object). Fail closed.
    if policy.tier == SecurityTier::Strict && !caps.resource_controller.is_supported() {
        return Err(ExecutionError::PolicyViolation(
            "Strict tier requires resource_controller for process-tree containment (pgid-only containment is not sufficient)"
                .into(),
        ));
    }
    Ok(())
}
