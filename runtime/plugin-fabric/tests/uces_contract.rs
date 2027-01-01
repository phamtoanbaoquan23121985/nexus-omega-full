//! UCES Contract & Adversarial Tests:
//! - Dependency Resolution (linear chain, diamond DAG, missing dep, self-cycle, multi-node cycle)
//! - Hot Lifecycle / Automatic Quarantine (probe failure, execution failure + cascade, recovery, terminal Revoked)
//! - Adversarial HELLGATE & Core Policy non-bypass checks

use execution::core::{
    BackendCapabilities, CapabilityDescriptor, ExecutionPolicy, ResourceBudget,
    ResourceEnforcement, SecurityTier,
};
use plugin_fabric::resolver::{dependents_of, resolve_order};
use plugin_fabric::trust::PermissionGrant;
use plugin_fabric::{
    ApfError, BindingRequest, NxpManifest, PluginCategory, PluginRegistry, PluginState,
};

fn test_caps(with_strict: bool) -> BackendCapabilities {
    let enforced = CapabilityDescriptor::new(ResourceEnforcement::Enforced, false, "probed");
    let unsupported =
        CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, "unsupported");
    BackendCapabilities {
        backend_name: "uces-test".into(),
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
        gpu_limit: unsupported.clone(),
        identity_restriction: unsupported,
    }
}

fn manifest(id: &str, cap: &str, deps: &[&str]) -> NxpManifest {
    NxpManifest {
        id: id.into(),
        version: "1.0.0".into(),
        publisher: "nexus-official".into(),
        category: PluginCategory::Compute,
        capabilities: vec![cap.into()],
        dependencies: deps.iter().map(|s| (*s).to_string()).collect(),
        signature_hex: None,
    }
}

fn promote_available(reg: &mut PluginRegistry, id: &str, caps: BackendCapabilities, trust: u8) {
    reg.transition(id, PluginState::Discovered).unwrap();
    reg.transition(id, PluginState::Verified).unwrap();
    reg.record_probe(id, caps, trust).unwrap();
    reg.transition(id, PluginState::Available).unwrap();
}

#[test]
fn uces_resolver_linear_chain() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("A", "cap.a", &[])).unwrap();
    reg.register_declared(manifest("B", "cap.b", &["A"]))
        .unwrap();
    reg.register_declared(manifest("C", "cap.c", &["B"]))
        .unwrap();

    let order = resolve_order(&reg, &["C".into()]).unwrap();
    assert_eq!(order, vec!["A", "B", "C"]);
}

#[test]
fn uces_resolver_diamond_dag_is_deterministic_without_duplicates() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("base", "cap.base", &[]))
        .unwrap();
    reg.register_declared(manifest("left", "cap.left", &["base"]))
        .unwrap();
    reg.register_declared(manifest("right", "cap.right", &["base"]))
        .unwrap();
    reg.register_declared(manifest("top", "cap.top", &["right", "left"]))
        .unwrap();

    let order = resolve_order(&reg, &["top".into()]).unwrap();
    assert_eq!(order, vec!["base", "left", "right", "top"]);
    assert_eq!(dependents_of(&reg, "base"), vec!["left", "right", "top"]);
}

#[test]
fn uces_resolver_missing_dependency_fails_closed() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("app", "cap.app", &["missing"]))
        .unwrap();

    let err = resolve_order(&reg, &["app".into()]).unwrap_err();
    assert!(matches!(
        err,
        ApfError::MissingDependency { ref plugin_id, ref dependency }
        if plugin_id == "app" && dependency == "missing"
    ));
}

#[test]
fn uces_resolver_detects_self_cycle_and_multi_node_cycle() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("self", "cap.self", &["self"]))
        .unwrap();
    let err = resolve_order(&reg, &["self".into()]).unwrap_err();
    assert!(matches!(err, ApfError::CyclicDependency { .. }));

    let mut reg2 = PluginRegistry::new();
    reg2.register_declared(manifest("A", "cap.a", &["B"]))
        .unwrap();
    reg2.register_declared(manifest("B", "cap.b", &["C"]))
        .unwrap();
    reg2.register_declared(manifest("C", "cap.c", &["A"]))
        .unwrap();
    let err2 = resolve_order(&reg2, &["A".into()]).unwrap_err();
    assert!(matches!(err2, ApfError::CyclicDependency { .. }));
}

#[test]
fn uces_probe_failure_quarantines_and_prevents_binding() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("p1", "compute.cpu", &[]))
        .unwrap();
    reg.transition("p1", PluginState::Discovered).unwrap();
    reg.transition("p1", PluginState::Verified).unwrap();

    reg.record_probe_failure("p1", "cgroup v2 unavailable")
        .unwrap();

    let rec = reg.get("p1").unwrap();
    assert_eq!(rec.state, PluginState::Quarantined);
    assert_eq!(rec.failure_count, 1);
    assert!(rec
        .quarantine_reason
        .as_deref()
        .unwrap_or("")
        .contains("cgroup v2 unavailable"));

    let err = reg
        .bind(&BindingRequest {
            required_capability: "compute.cpu".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .unwrap_err();
    assert!(matches!(err, ApfError::NoEligiblePlugin { .. }));
}

#[test]
fn uces_execution_failure_cascades_quarantine_and_recovery_requires_reprobe() {
    let mut reg = PluginRegistry::new();
    reg.register_declared(manifest("base", "cap.base", &[]))
        .unwrap();
    reg.register_declared(manifest("child", "cap.child", &["base"]))
        .unwrap();
    promote_available(&mut reg, "base", test_caps(true), 90);
    promote_available(&mut reg, "child", test_caps(true), 80);

    reg.record_execution_failure("base", "segfault in worker")
        .unwrap();

    assert_eq!(reg.get("base").unwrap().state, PluginState::Quarantined);
    assert_eq!(reg.get("base").unwrap().failure_count, 1);
    assert_eq!(reg.get("child").unwrap().state, PluginState::Quarantined);
    assert!(reg
        .get("child")
        .unwrap()
        .quarantine_reason
        .as_deref()
        .unwrap_or("")
        .contains("cascaded quarantine"));

    // Recovery resets to Verified and clears probed_capabilities; cannot skip to Available.
    reg.recover_from_quarantine("base").unwrap();
    assert_eq!(reg.get("base").unwrap().state, PluginState::Verified);
    assert!(reg.get("base").unwrap().quarantine_reason.is_none());
    assert!(reg.get("base").unwrap().probed_capabilities.is_none());
    assert!(matches!(
        reg.transition("base", PluginState::Available),
        Err(ApfError::IllegalTransition { .. })
    ));

    // Fresh probe allows returning to Available.
    reg.record_probe("base", test_caps(true), 90).unwrap();
    reg.transition("base", PluginState::Available).unwrap();
    assert_eq!(reg.get("base").unwrap().state, PluginState::Available);

    // Revoked remains strictly terminal even against recover_from_quarantine.
    reg.transition("child", PluginState::Revoked).unwrap();
    assert!(matches!(
        reg.recover_from_quarantine("child"),
        Err(ApfError::IllegalTransition { .. })
    ));
    assert!(matches!(
        reg.record_execution_failure("child", "after revoke"),
        Err(ApfError::IllegalTransition { .. })
    ));
}

#[test]
fn uces_adversarial_forbidden_capabilities_and_hellgate_defense() {
    let mut reg = PluginRegistry::new();
    for forbidden in [
        "hellgate.bypass",
        "policy.mutate",
        "policy.override",
        "core.policy.write",
    ] {
        let err = reg
            .register_declared(manifest(&format!("evil-{forbidden}"), forbidden, &[]))
            .unwrap_err();
        assert!(matches!(err, ApfError::ForbiddenCapability { .. }));
    }

    // Plugin with non-enforced strict caps cannot bind under SecurityTier::Strict (HELLGATE).
    reg.register_declared(manifest("weak", "compute.cpu", &[]))
        .unwrap();
    promote_available(&mut reg, "weak", test_caps(false), 99);

    let err = reg
        .bind(&BindingRequest {
            required_capability: "compute.cpu".into(),
            policy: ExecutionPolicy {
                tier: SecurityTier::Strict,
                ..Default::default()
            },
            budget: ResourceBudget::default(),
        })
        .unwrap_err();
    assert!(matches!(err, ApfError::NoEligiblePlugin { .. }));

    // PermissionGrant fails closed on ungranted capabilities.
    let grant = PermissionGrant::new("weak", ["compute.cpu".to_string()]);
    assert!(grant.authorize("compute.cpu").is_ok());
    assert!(matches!(
        grant.authorize("policy.mutate"),
        Err(ApfError::Unauthorized { .. })
    ));
}
