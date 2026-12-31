use execution::{
    CapabilityEvidence, ControlEvidence, ControlState, EventKind, EventLog, ExecutionIdentity,
    ExecutionIdentityInput, ExecutionManifest, ExecutionMetadata, ExecutionPolicy, ExecutionProof,
    ExecutionState, ExecutionUnit, ExitStatus, InstanceId, ResourceAccounting, ResourceBudget,
    ResourceEnforcement, IDENTITY_SCHEMA_VERSION, PROOF_SCHEMA_VERSION,
};
use std::collections::BTreeMap;

fn sample_identity_input() -> ExecutionIdentityInput {
    let mut env = BTreeMap::new();
    env.insert("PATH".into(), "/usr/bin".into());
    env.insert("LANG".into(), "C".into());

    let mut input_digests = BTreeMap::new();
    input_digests.insert("input.bin".into(), "deadbeef".into());

    let mut config = BTreeMap::new();
    config.insert("mode".into(), "deterministic".into());

    ExecutionIdentityInput {
        schema_version: IDENTITY_SCHEMA_VERSION.into(),
        executable_digest: "abc123".into(),
        args: vec!["--run".into(), "1".into()],
        env,
        rootfs_digest: Some("root456".into()),
        input_digests,
        resource_budget: ResourceBudget::default(),
        security_policy: ExecutionPolicy::default(),
        backend_contract_version: "1.0".into(),
        compute_contract: None,
        config,
    }
}

#[test]
fn identity_is_deterministic_across_equivalent_requests() {
    let a = sample_identity_input();
    let mut b = sample_identity_input();
    // Rebuild env in reverse insertion order to verify canonical ordering.
    b.env = BTreeMap::new();
    b.env.insert("LANG".into(), "C".into());
    b.env.insert("PATH".into(), "/usr/bin".into());

    let id_a = ExecutionIdentity::compute(&a).unwrap();
    let id_b = ExecutionIdentity::compute(&b).unwrap();

    assert_eq!(id_a, id_b);
    assert_eq!(id_a.schema_version, IDENTITY_SCHEMA_VERSION);
    assert_eq!(id_a.digest.len(), 64);
    assert!(id_a.verify_against(&b).unwrap());
}

#[test]
fn non_execution_metadata_is_excluded_from_identity() {
    let input = sample_identity_input();

    let mut meta_a = ExecutionMetadata {
        display_name: Some("job-alpha".into()),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    meta_a.labels.insert("team".into(), "core".into());

    let mut meta_b = ExecutionMetadata {
        display_name: Some("job-beta".into()),
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    meta_b.labels.insert("team".into(), "other".into());
    meta_b.annotations.insert("ui_note".into(), "hello".into());

    let manifest_a = ExecutionManifest {
        identity_input: input.clone(),
        metadata: meta_a,
    };
    let manifest_b = ExecutionManifest {
        identity_input: input,
        metadata: meta_b,
    };

    assert_eq!(
        manifest_a.identity().unwrap(),
        manifest_b.identity().unwrap()
    );
}

#[test]
fn identity_verify_detects_tampering() {
    let base = sample_identity_input();
    let id = ExecutionIdentity::compute(&base).unwrap();

    let mut tampered_args = base.clone();
    tampered_args.args.push("--extra".into());
    assert!(!id.verify_against(&tampered_args).unwrap());

    let mut tampered_env = base.clone();
    tampered_env.env.insert("DEBUG".into(), "1".into());
    assert!(!id.verify_against(&tampered_env).unwrap());

    let mut tampered_exe = base.clone();
    tampered_exe.executable_digest = "ffffffff".into();
    assert!(!id.verify_against(&tampered_exe).unwrap());

    let mut tampered_compute = base;
    tampered_compute.compute_contract = Some("ternis-24/v1".into());
    assert!(!id.verify_against(&tampered_compute).unwrap());
}

#[test]
fn identity_canonical_serialization_round_trip() {
    let input = sample_identity_input();
    let bytes = ExecutionIdentity::canonical_bytes(&input).unwrap();
    let decoded: ExecutionIdentityInput = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(input, decoded);
    let id_orig = ExecutionIdentity::compute(&input).unwrap();
    assert!(id_orig.verify_against(&decoded).unwrap());
}

#[test]
fn execution_state_nine_state_legal_and_illegal_transitions() {
    let mut state = ExecutionState::Created;
    assert!(state.transition(ExecutionState::Validating).is_ok());
    assert!(state.transition(ExecutionState::Preparing).is_ok());
    assert!(state.transition(ExecutionState::Starting).is_ok());
    assert!(state.transition(ExecutionState::Running).is_ok());
    assert!(state.transition(ExecutionState::Terminating).is_ok());
    assert!(state.transition(ExecutionState::Stopping).is_ok());
    assert!(state.transition(ExecutionState::Destroying).is_ok());
    assert!(state.transition(ExecutionState::Destroyed).is_ok());
    assert!(state.is_terminal());

    // Illegal transitions
    assert!(state.transition(ExecutionState::Running).is_err());
    assert!(!ExecutionState::Created.can_transition_to(ExecutionState::Destroyed));
    assert!(!ExecutionState::Created.can_transition_to(ExecutionState::Running));
    assert!(!ExecutionState::Validating.can_transition_to(ExecutionState::Stopping));

    let manifest = ExecutionManifest {
        identity_input: sample_identity_input(),
        metadata: ExecutionMetadata::default(),
    };
    let mut unit = ExecutionUnit::new(InstanceId("ciu-1".into()), manifest).unwrap();
    assert_eq!(unit.state, ExecutionState::Created);
    assert!(unit.transition(ExecutionState::Running).is_err());
    assert!(unit.transition(ExecutionState::Validating).is_ok());
}

#[test]
fn execution_proof_json_distinguishes_all_six_control_states() {
    let input = sample_identity_input();
    let id = ExecutionIdentity::compute(&input).unwrap();

    let controls = vec![
        ControlEvidence::new("pid_isolation", ControlState::Requested, None),
        ControlEvidence::new("pid_isolation", ControlState::Supported, None),
        ControlEvidence::new("pid_isolation", ControlState::Configured, None),
        ControlEvidence::new("pid_isolation", ControlState::Enforced, None),
        ControlEvidence::new("pid_isolation", ControlState::Verified, None),
        ControlEvidence::new(
            "pid_isolation",
            ControlState::Observed,
            Some("verified in runtime".into()),
        ),
    ];

    let proof = ExecutionProof {
        schema_version: PROOF_SCHEMA_VERSION.into(),
        execution_identity: id,
        backend_identity: "reference-backend/1.0".into(),
        host_platform: "portable".into(),
        runtime_version: "0.1.0".into(),
        requested_policy: ExecutionPolicy::default(),
        enforced_policy: ExecutionPolicy::default(),
        capability_evidence: vec![CapabilityEvidence::new(
            "pid_isolation",
            ResourceEnforcement::Verified,
            "runtime_probe",
            "isolation confirmed",
        )
        .with_verified_at(1_700_000_000_000)],
        controls,
        resource_limits: ResourceBudget::default(),
        observed_accounting: ResourceAccounting::default(),
        started_at_unix_ms: Some(1_700_000_000_000),
        ended_at_unix_ms: Some(1_700_000_000_050),
        exit_status: Some(ExitStatus {
            code: Some(0),
            signal: None,
        }),
        termination_reason: Some("normal_exit".into()),
        cleanup_result: Some("verified".into()),
        artifact_hashes: BTreeMap::new(),
        security_events: vec![],
    };

    let json = proof.to_json().unwrap();
    for label in [
        "\"Requested\"",
        "\"Supported\"",
        "\"Configured\"",
        "\"Enforced\"",
        "\"Verified\"",
        "\"Observed\"",
    ] {
        assert!(json.contains(label), "missing control state {label}");
    }

    let round_trip = ExecutionProof::from_json(&json).unwrap();
    assert_eq!(round_trip, proof);
}

#[test]
fn event_log_preserves_monotonic_sequence_ordering() {
    let mut log = EventLog::new();
    let id = InstanceId("ciu-42".into());
    assert!(log.is_empty());

    log.record(id.clone(), EventKind::Created, 100, "created");
    log.record(id.clone(), EventKind::Validating, 101, "validating");
    log.record(id, EventKind::Running, 102, "running");

    assert_eq!(log.len(), 3);
    assert_eq!(log.events()[0].sequence, 1);
    assert_eq!(log.events()[1].sequence, 2);
    assert_eq!(log.events()[2].sequence, 3);
    assert_eq!(log.events()[0].kind, EventKind::Created);
    assert_eq!(log.events()[2].kind, EventKind::Running);
}
