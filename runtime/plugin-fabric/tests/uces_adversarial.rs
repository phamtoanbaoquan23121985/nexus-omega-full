//! UCES Phase 2 Adversarial Audit Tests:
//! Verifies cyclic dependency rejection, missing transitive dependencies,
//! terminal `Revoked` semantics, and quarantine non-bypass under `bind()`.

use execution::core::{
    BackendCapabilities, CapabilityDescriptor, ExecutionPolicy, ResourceBudget, ResourceEnforcement,
};
use plugin_fabric::resolver::resolve_order;
use plugin_fabric::{
    ApfError, BindingRequest, NxpManifest, PluginCategory, PluginRegistry, PluginState,
};

fn probed_caps() -> BackendCapabilities {
    let enforced = CapabilityDescriptor::new(ResourceEnforcement::Enforced, false, "probed");
    let unsupported =
        CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, "unsupported");
    BackendCapabilities {
        backend_name: "uces-adv-test".into(),
        pid_isolation: enforced.clone(),
        net_isolation: enforced.clone(),
        fs_isolation: unsupported.clone(),
        syscall_filter: enforced.clone(),
        memory_limit: enforced.clone(),
        cpu_limit: enforced.clone(),
        pid_limit: enforced.clone(),
        resource_controller: enforced,
        gpu_limit: unsupported.clone(),
        identity_restriction: unsupported,
    }
}

fn make_manifest(id: &str, cap: &str, deps: &[&str]) -> NxpManifest {
    NxpManifest {
        id: id.into(),
        version: "1.0.0".into(),
        publisher: "uces-audit".into(),
        category: PluginCategory::Compute,
        capabilities: vec![cap.into()],
        dependencies: deps.iter().map(|s| (*s).to_string()).collect(),
        signature_hex: None,
    }
}

fn activate(reg: &mut PluginRegistry, id: &str) {
    reg.transition(id, PluginState::Discovered).unwrap();
    reg.transition(id, PluginState::Verified).unwrap();
    reg.record_probe(id, probed_caps(), 90).unwrap();
    reg.transition(id, PluginState::Available).unwrap();
}

#[test]
fn uces_adv_self_cycle_rejected() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(make_manifest("a", "cap.a", &["a"]))
        .unwrap();
    let err = resolve_order(&reg, &["a".into()]).unwrap_err();
    assert!(matches!(err, ApfError::CyclicDependency { .. }));
}

#[test]
fn uces_adv_multi_hop_cycle_rejected() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(make_manifest("a", "cap.a", &["b"]))
        .unwrap();
    reg.register_declared(make_manifest("b", "cap.b", &["c"]))
        .unwrap();
    reg.register_declared(make_manifest("c", "cap.c", &["a"]))
        .unwrap();
    let err = resolve_order(&reg, &["a".into()]).unwrap_err();
    assert!(matches!(err, ApfError::CyclicDependency { .. }));
}

#[test]
fn uces_adv_missing_transitive_dependency_rejected() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(make_manifest("a", "cap.a", &["b"]))
        .unwrap();
    reg.register_declared(make_manifest("b", "cap.b", &["ghost"]))
        .unwrap();
    let err = resolve_order(&reg, &["a".into()]).unwrap_err();
    assert!(matches!(err, ApfError::MissingDependency { .. }));
}

#[test]
fn uces_adv_quarantined_and_revoked_cannot_be_bound_or_resurrected() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(make_manifest("p1", "cap.x", &[]))
        .unwrap();
    activate(&mut reg, "p1");

    // Quarantine blocks binding immediately.
    reg.transition("p1", PluginState::Quarantined).unwrap();
    assert!(matches!(
        reg.bind(&BindingRequest {
            required_capability: "cap.x".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        }),
        Err(ApfError::NoEligiblePlugin { .. })
    ));

    // Revocation is strictly terminal: cannot transition to any other state or bind.
    reg.transition("p1", PluginState::Revoked).unwrap();
    for target in [
        PluginState::Declared,
        PluginState::Discovered,
        PluginState::Verified,
        PluginState::Probed,
        PluginState::Available,
        PluginState::Quarantined,
    ] {
        assert!(matches!(
            reg.transition("p1", target),
            Err(ApfError::IllegalTransition { .. })
        ));
    }
    assert!(reg
        .bind(&BindingRequest {
            required_capability: "cap.x".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .is_err());
}
