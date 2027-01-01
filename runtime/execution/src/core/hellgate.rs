//! HELLGATE runtime security model (Phase 3, initial implementation).
//!
//! HELLGATE reduces the blast radius of compromised workloads; it does not
//! claim host impact is impossible. Evaluation is fail-closed: a profile is
//! granted only when every mandatory capability is actually reported by the
//! backend. Configuration being accepted is never treated as enforcement —
//! `BackendCapabilities` descriptors must already reflect probed reality.

use crate::core::capability::{BackendCapabilities, ResourceEnforcement};
use crate::core::error::{ExecutionError, Result};
use crate::core::policy::SecurityTier;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HellgateProfile {
    pub tier: SecurityTier,
    /// Require kernel-enforced resource-controller containment (not process-group only).
    pub require_containment: bool,
    pub require_syscall_filter: bool,
    pub require_net_isolation: bool,
    pub require_pid_isolation: bool,
}

impl HellgateProfile {
    pub fn for_tier(tier: SecurityTier) -> Self {
        match tier {
            SecurityTier::Strict => Self {
                tier,
                require_containment: true,
                require_syscall_filter: true,
                require_net_isolation: true,
                require_pid_isolation: true,
            },
            SecurityTier::Standard => Self {
                tier,
                require_containment: false,
                require_syscall_filter: false,
                require_net_isolation: false,
                require_pid_isolation: false,
            },
            SecurityTier::ComputeSubstrate => Self {
                tier,
                require_containment: false,
                require_syscall_filter: false,
                require_net_isolation: false,
                require_pid_isolation: false,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HellgateAssessment {
    pub granted: bool,
    pub unmet: Vec<String>,
}

fn enforced(desc: &crate::core::capability::CapabilityDescriptor) -> bool {
    matches!(
        desc.enforcement,
        ResourceEnforcement::Enforced | ResourceEnforcement::Verified
    )
}

/// Evaluate a profile against actual backend capabilities.
/// Returns Err(PolicyViolation) listing every unmet mandatory capability;
/// never silently downgrades the requested tier/profile.
pub fn evaluate(
    profile: &HellgateProfile,
    caps: &BackendCapabilities,
) -> Result<HellgateAssessment> {
    let mut unmet = Vec::new();
    if profile.require_pid_isolation && !enforced(&caps.pid_isolation) {
        unmet.push("pid_isolation".into());
    }
    if profile.require_net_isolation && !enforced(&caps.net_isolation) {
        unmet.push("net_isolation".into());
    }
    if profile.require_syscall_filter && !enforced(&caps.syscall_filter) {
        unmet.push("syscall_filter".into());
    }
    if profile.require_containment && !enforced(&caps.resource_controller) {
        unmet.push("resource_controller(containment)".into());
    }
    if unmet.is_empty() {
        Ok(HellgateAssessment {
            granted: true,
            unmet,
        })
    } else {
        Err(ExecutionError::PolicyViolation(format!(
            "HELLGATE {:?} profile denied; unmet mandatory capabilities: {}",
            profile.tier,
            unmet.join(", ")
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capability::CapabilityDescriptor;

    fn desc(e: ResourceEnforcement) -> CapabilityDescriptor {
        CapabilityDescriptor::new(e, false, "test")
    }

    fn caps(
        pid: ResourceEnforcement,
        net: ResourceEnforcement,
        syscall: ResourceEnforcement,
        rc: ResourceEnforcement,
    ) -> BackendCapabilities {
        BackendCapabilities {
            backend_name: "test".into(),
            pid_isolation: desc(pid),
            net_isolation: desc(net),
            fs_isolation: desc(ResourceEnforcement::Unsupported),
            syscall_filter: desc(syscall),
            memory_limit: desc(ResourceEnforcement::BestEffort),
            cpu_limit: desc(ResourceEnforcement::BestEffort),
            pid_limit: desc(rc),
            resource_controller: desc(rc),
            gpu_limit: desc(ResourceEnforcement::Unsupported),
            identity_restriction: desc(ResourceEnforcement::Unsupported),
        }
    }

    #[test]
    fn hellgate_strict_granted_when_all_enforced() {
        use ResourceEnforcement::Enforced;
        let c = caps(Enforced, Enforced, Enforced, Enforced);
        let a = evaluate(&HellgateProfile::for_tier(SecurityTier::Strict), &c).expect("granted");
        assert!(a.granted && a.unmet.is_empty());
    }

    #[test]
    fn hellgate_strict_denied_without_containment_l9() {
        use ResourceEnforcement::{BestEffort, Enforced, Unsupported};
        // pgid-only containment (no resource controller) must fail closed.
        let c = caps(Enforced, Enforced, Enforced, Unsupported);
        let err = evaluate(&HellgateProfile::for_tier(SecurityTier::Strict), &c).unwrap_err();
        assert!(matches!(err, ExecutionError::PolicyViolation(_)));
        let _ = BestEffort;
    }

    #[test]
    fn hellgate_strict_denied_when_syscall_only_best_effort() {
        use ResourceEnforcement::{BestEffort, Enforced};
        let c = caps(Enforced, Enforced, BestEffort, Enforced);
        assert!(evaluate(&HellgateProfile::for_tier(SecurityTier::Strict), &c).is_err());
    }

    #[test]
    fn hellgate_compute_substrate_granted_minimal() {
        use ResourceEnforcement::Unsupported;
        let c = caps(Unsupported, Unsupported, Unsupported, Unsupported);
        let a = evaluate(
            &HellgateProfile::for_tier(SecurityTier::ComputeSubstrate),
            &c,
        )
        .expect("compute substrate needs no kernel isolation");
        assert!(a.granted);
    }
}
