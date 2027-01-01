//! APF-1 / APF-2 / APF-5 Contract & Adversarial Tests.

use execution::core::{
    BackendCapabilities, CapabilityDescriptor, ExecutionPolicy, ResourceBudget,
    ResourceEnforcement, SecurityTier,
};
use plugin_fabric::{
    ApfError, BindingRequest, NxpManifest, PluginCategory, PluginRegistry, PluginState,
};

fn test_caps(with_gpu: bool, with_strict: bool) -> BackendCapabilities {
    let enforced = CapabilityDescriptor::new(ResourceEnforcement::Enforced, false, "probed");
    let unsupported =
        CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, "unsupported");
    BackendCapabilities {
        backend_name: "test-probed".into(),
        pid_isolation: if with_strict {
            enforced.clone()
        } else {
            unsupported.clone()
        },
        net_isolation: enforced.clone(),
        fs_isolation: unsupported.clone(),
        syscall_filter: if with_strict {
            enforced.clone()
        } else {
            unsupported.clone()
        },
        memory_limit: enforced.clone(),
        cpu_limit: enforced.clone(),
        pid_limit: enforced.clone(),
        resource_controller: if with_strict {
            enforced.clone()
        } else {
            unsupported.clone()
        },
        gpu_limit: if with_gpu {
            enforced
        } else {
            unsupported.clone()
        },
        identity_restriction: unsupported,
    }
}

fn manifest(id: &str, cap: &str) -> NxpManifest {
    NxpManifest {
        id: id.into(),
        version: "1.0.0".into(),
        publisher: "nexus-official".into(),
        category: PluginCategory::Compute,
        capabilities: vec![cap.into()],
        dependencies: vec![],
        signature_hex: None,
    }
}

#[test]
fn apf_declared_cannot_skip_to_available_or_bind() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("p1", "compute.gpu"))
        .unwrap();
    assert!(matches!(
        reg.transition("p1", PluginState::Available),
        Err(ApfError::IllegalTransition { .. })
    ));
    let err = reg
        .bind(&BindingRequest {
            required_capability: "compute.gpu".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .unwrap_err();
    assert!(matches!(err, ApfError::NoEligiblePlugin { .. }));
}

#[test]
fn apf_adaptive_binding_selects_highest_trust_eligible_and_fails_closed() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("low-trust", "compute.cpu"))
        .unwrap();
    reg.register_declared(manifest("high-trust", "compute.cpu"))
        .unwrap();
    for (id, score) in [("low-trust", 50), ("high-trust", 95)] {
        reg.transition(id, PluginState::Discovered).unwrap();
        reg.transition(id, PluginState::Verified).unwrap();
        reg.record_probe(id, test_caps(false, true), score).unwrap();
        reg.transition(id, PluginState::Available).unwrap();
    }

    let picked = reg
        .bind(&BindingRequest {
            required_capability: "compute.cpu".into(),
            policy: ExecutionPolicy {
                tier: SecurityTier::Strict,
                ..Default::default()
            },
            budget: ResourceBudget::default(),
        })
        .expect("must bind highest-trust eligible plugin");
    assert_eq!(picked.manifest.id, "high-trust");

    // Requesting GPU when no probed plugin supports gpu_limit MUST fail closed.
    let err = reg
        .bind(&BindingRequest {
            required_capability: "compute.cpu".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget {
                gpu_memory_bytes: Some(1024),
                ..Default::default()
            },
        })
        .unwrap_err();
    assert!(matches!(err, ApfError::NoEligiblePlugin { .. }));
}

#[test]
fn apf_revoked_plugin_is_terminal_and_never_bound() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("p-rev", "compute.cpu"))
        .unwrap();
    reg.transition("p-rev", PluginState::Discovered).unwrap();
    reg.transition("p-rev", PluginState::Verified).unwrap();
    reg.record_probe("p-rev", test_caps(false, true), 90)
        .unwrap();
    reg.transition("p-rev", PluginState::Available).unwrap();
    reg.transition("p-rev", PluginState::Revoked).unwrap();

    assert!(matches!(
        reg.transition("p-rev", PluginState::Available),
        Err(ApfError::IllegalTransition { .. })
    ));
    assert!(reg
        .bind(&BindingRequest {
            required_capability: "compute.cpu".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .is_err());
}

#[test]
fn apf_manifest_identity_digest_is_deterministic() {
    let m = manifest("det-plugin", "compute.ternis24");
    assert_eq!(m.identity_digest(), m.identity_digest());
    assert_eq!(m.identity_digest().len(), 64);
}
