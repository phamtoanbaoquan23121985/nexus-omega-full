//! End-to-End Integration Test: L5 Capability Fabric + L6 QAPI + L4 HELLGATE + L7 Proof.

use capability_fabric::{
    CapabilityKind, CapabilityRegistry, FabricError, ProcessCapabilityAdapter,
    RemoteCapabilityAdapter, Ternis24CapabilityAdapter,
};
use execution::backends::linux::LinuxBackend;
use execution::core::{ExecutionPolicy, ResourceBudget, SecurityTier};
use qapi::{IntentState, QapiEngine, QapiError, QapiIntent};

fn build_engine() -> QapiEngine {
    let mut reg = CapabilityRegistry::new();
    reg.register(Box::new(ProcessCapabilityAdapter::new_native(
        "native.true",
        "/bin/true",
        "Native Linux /bin/true capability",
        LinuxBackend::new(),
    )))
    .unwrap();
    reg.register(Box::new(ProcessCapabilityAdapter::new_cli(
        "cli.sh",
        "/bin/sh",
        "CLI shell capability",
        LinuxBackend::new(),
    )))
    .unwrap();
    reg.register(Box::new(Ternis24CapabilityAdapter::new("compute.ternis24")))
        .unwrap();
    reg.register(Box::new(RemoteCapabilityAdapter::unconfigured(
        "remote.worker",
    )))
    .unwrap();
    QapiEngine::new(reg)
}

#[test]
fn e2e_discover_all_kinds_without_mcp() {
    let engine = build_engine();
    let caps = engine.discover();
    assert_eq!(caps.len(), 4);
    assert!(caps.iter().any(|c| c.kind == CapabilityKind::Native));
    assert!(caps.iter().any(|c| c.kind == CapabilityKind::Cli));
    assert!(caps.iter().any(|c| c.kind == CapabilityKind::Ternis24));
    assert!(caps.iter().any(|c| c.kind == CapabilityKind::Remote));
}

#[test]
fn e2e_native_and_cli_execution_emit_verifiable_l7_proof() {
    let engine = build_engine();
    let out = engine
        .execute(QapiIntent {
            intent_id: "intent-001".into(),
            capability_id: "native.true".into(),
            args: vec![],
            payload_hex: None,
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .expect("native capability should execute");
    assert_eq!(out.state, IntentState::Completed);
    assert_eq!(out.proof.exit_code, Some(0));
    assert_eq!(out.proof.proof_digest, out.proof.compute_digest());

    let cli_out = engine
        .execute(QapiIntent {
            intent_id: "intent-002".into(),
            capability_id: "cli.sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            payload_hex: None,
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .expect("cli capability should execute");
    assert_eq!(cli_out.state, IntentState::Completed);
    assert_eq!(cli_out.proof.proof_digest, cli_out.proof.compute_digest());
}

#[test]
fn e2e_ternis24_capability_emits_proof() {
    let engine = build_engine();
    let out = engine
        .execute(QapiIntent {
            intent_id: "intent-003".into(),
            capability_id: "compute.ternis24".into(),
            args: vec![],
            payload_hex: Some("0088c0".into()),
            policy: ExecutionPolicy {
                tier: SecurityTier::ComputeSubstrate,
                ..Default::default()
            },
            budget: ResourceBudget::default(),
        })
        .expect("ternis24 capability should succeed");
    assert_eq!(out.state, IntentState::Completed);
    assert_eq!(out.proof.kind, CapabilityKind::Ternis24);
    assert_eq!(out.proof.proof_digest, out.proof.compute_digest());
}

#[test]
fn e2e_hellgate_denies_unsupported_gpu_and_unconfigured_remote() {
    let engine = build_engine();
    let gpu_err = engine
        .execute(QapiIntent {
            intent_id: "intent-004".into(),
            capability_id: "native.true".into(),
            args: vec![],
            payload_hex: None,
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget {
                gpu_memory_bytes: Some(1024),
                ..Default::default()
            },
        })
        .unwrap_err();
    assert!(matches!(
        gpu_err,
        QapiError::Fabric(FabricError::PolicyDenied(_))
    ));

    let remote_err = engine
        .execute(QapiIntent {
            intent_id: "intent-005".into(),
            capability_id: "remote.worker".into(),
            args: vec![],
            payload_hex: None,
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .unwrap_err();
    assert!(matches!(
        remote_err,
        QapiError::Fabric(FabricError::Unsupported(_))
    ));
}
