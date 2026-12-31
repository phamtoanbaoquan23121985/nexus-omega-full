//! Phase D — TERNIS-24 Compute Substrate (`ComputeBackend` + `ExecutionProof`) tests.

use ciu_spec::schema::{ComputeBackend as CiuComputeBackend, ComputeEncoding, ComputeWorkload};
use execution::adapters::ternis::{receipt_to_proof, TernisComputeBackend};
use execution::core::capability::ResourceEnforcement;
use execution::core::identity::{ExecutionIdentityInput, ExecutionMetadata};
use execution::core::manifest::{ExecutionManifest, ExecutionRequest, ExecutionState};
use execution::core::policy::ExecutionPolicy;
use execution::core::proof::{ControlState, ExecutionProof, PROOF_SCHEMA_VERSION};
use execution::core::resource::ResourceBudget;
use execution::core::ues::ComputeBackend;
use execution::ExecutionError;
use std::collections::BTreeMap;
use std::path::PathBuf;
use ternis_adapter::{compute_model_digest, execute_scalar};
use ternis_codec::encode_compact;

fn build_ternis_ciu(ids: &[u8], backend: CiuComputeBackend) -> (ciu_spec::schema::Ciu, Vec<u8>) {
    let compact = encode_compact(ids).expect("encode compact TERNIS-24 groups");
    let digest = compute_model_digest(&compact);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/ternis-24.ciu.json");
    let mut ciu = ciu_spec::load_from_file(&path).expect("load example ternis-24 CIU");
    ciu.compute = Some(ComputeWorkload {
        engine: "ternis24".into(),
        format_version: "0.1".into(),
        model_digest: digest,
        encoding: ComputeEncoding::Compact,
        backend,
        scale_format: "per-channel-f32".into(),
        max_memory: 1024 * 1024,
        deterministic: true,
    });
    (ciu, compact)
}

#[test]
fn ternis_compute_backend_capabilities_honest() {
    let backend = TernisComputeBackend::new();
    assert_eq!(backend.name(), "ternis-24");
    assert_eq!(backend.contract_version(), "ternis24/0.1");

    let caps = backend.capabilities();
    assert_eq!(caps.backend_name, "ternis-24");
    // Must not claim process isolation capabilities.
    assert_eq!(
        caps.pid_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.net_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.fs_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.syscall_filter.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(caps.pid_limit.enforcement, ResourceEnforcement::Unsupported);
    // GPU must be reported unsupported / fail-closed.
    assert_eq!(caps.gpu_limit.enforcement, ResourceEnforcement::Unsupported);
    // Scalar compute controller verified, memory budget enforced.
    assert_eq!(
        caps.resource_controller.enforcement,
        ResourceEnforcement::Verified
    );
    assert_eq!(caps.memory_limit.enforcement, ResourceEnforcement::Enforced);
}

#[test]
fn ternis_compute_backend_executes_scalar_and_produces_proof() {
    let (ciu, compact) = build_ternis_ciu(&[0u8, 5, 10, 15], CiuComputeBackend::Scalar);
    let ciu_json = serde_json::to_string(&ciu).expect("serialize CIU");
    let activations = vec![1i32; 4 * 5];

    let manifest = ExecutionManifest {
        identity_input: ExecutionIdentityInput {
            backend_contract_version: "ternis24/0.1".into(),
            compute_contract: Some(ciu_json),
            ..Default::default()
        },
        metadata: ExecutionMetadata::default(),
    };
    let expected_identity = manifest.identity().expect("compute identity");
    let request = ExecutionRequest {
        manifest,
        idempotency_key: Some("ternis-d-test-1".into()),
        backend_hint: Some("scalar".into()),
    };

    let mut inputs = BTreeMap::new();
    inputs.insert("model_bytes".to_string(), compact.clone());
    inputs.insert("num_groups".to_string(), b"4".to_vec());
    inputs.insert(
        "activations".to_string(),
        serde_json::to_vec(&activations).expect("serialize activations"),
    );
    inputs.insert("scale".to_string(), b"1.5".to_vec());

    let backend = TernisComputeBackend::new();
    let result = backend
        .submit(&request, &inputs)
        .expect("scalar submit succeeds");

    assert_eq!(result.identity, expected_identity);
    assert_eq!(result.state, ExecutionState::Destroyed);
    assert_eq!(result.exit_status.and_then(|s| s.code), Some(0));
    assert!(result.cleanup_verified);
    assert!(result.accounting.peak_memory_bytes > 0);

    // Convert receipt to ExecutionProof and round-trip JSON.
    let receipt = execute_scalar(&ciu, &compact, 4, &activations, 1.5).expect("execute_scalar");
    let proof = receipt_to_proof(
        &receipt,
        expected_identity.clone(),
        ExecutionPolicy::default(),
        ResourceBudget::default(),
    );
    let json = proof.to_json().expect("serialize ExecutionProof");
    let parsed = ExecutionProof::from_json(&json).expect("deserialize ExecutionProof");

    assert_eq!(parsed.schema_version, PROOF_SCHEMA_VERSION);
    assert_eq!(parsed.execution_identity, expected_identity);
    assert_eq!(
        parsed.backend_identity,
        format!("ternis-24:{}", receipt.backend_used)
    );
    assert!(parsed.artifact_hashes.contains_key("receipt_digest"));
    assert!(parsed.artifact_hashes.contains_key("model_digest"));
    assert!(parsed.artifact_hashes.contains_key("output_digest"));

    let states: Vec<ControlState> = parsed.controls.iter().map(|c| c.state).collect();
    assert!(states.contains(&ControlState::Requested));
    assert!(states.contains(&ControlState::Supported));
    assert!(states.contains(&ControlState::Configured));
    assert!(states.contains(&ControlState::Enforced));
    assert!(states.contains(&ControlState::Verified));
    assert!(states.contains(&ControlState::Observed));
}

#[test]
fn ternis_compute_backend_rejects_unsupported_avx2_and_gpu() {
    let (ciu_scalar, compact) = build_ternis_ciu(&[0u8, 1], CiuComputeBackend::Scalar);
    let activations = vec![1i32; 2 * 5];

    let mut inputs = BTreeMap::new();
    inputs.insert("model_bytes".to_string(), compact.clone());
    inputs.insert("num_groups".to_string(), b"2".to_vec());
    inputs.insert(
        "activations".to_string(),
        serde_json::to_vec(&activations).unwrap(),
    );

    let backend = TernisComputeBackend::new();

    for unsupported_hint in ["avx2", "gpu"] {
        let req = ExecutionRequest {
            manifest: ExecutionManifest {
                identity_input: ExecutionIdentityInput {
                    compute_contract: Some(serde_json::to_string(&ciu_scalar).unwrap()),
                    ..Default::default()
                },
                metadata: ExecutionMetadata::default(),
            },
            idempotency_key: None,
            backend_hint: Some(unsupported_hint.to_string()),
        };
        let err = backend
            .submit(&req, &inputs)
            .expect_err("unsupported hint must fail closed");
        assert!(
            matches!(err, ExecutionError::TernisError(_)),
            "expected TernisError for '{unsupported_hint}', got {err:?}"
        );
    }

    // Also verify ComputeBackend::Avx2 inside the CIU contract fails closed.
    let (ciu_avx2, _) = build_ternis_ciu(&[0u8, 1], CiuComputeBackend::Avx2);
    let req_avx2 = ExecutionRequest {
        manifest: ExecutionManifest {
            identity_input: ExecutionIdentityInput {
                compute_contract: Some(serde_json::to_string(&ciu_avx2).unwrap()),
                ..Default::default()
            },
            metadata: ExecutionMetadata::default(),
        },
        idempotency_key: None,
        backend_hint: None,
    };
    let err = backend
        .submit(&req_avx2, &inputs)
        .expect_err("AVX2 CIU contract must fail closed");
    assert!(matches!(err, ExecutionError::TernisError(_)));
}
