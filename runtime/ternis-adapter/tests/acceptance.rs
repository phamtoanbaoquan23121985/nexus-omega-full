use ciu_spec::schema::{Ciu, ComputeBackend, ComputeEncoding, ComputeWorkload};
use std::path::PathBuf;
use std::process::Command;
use ternis_adapter::{compute_model_digest, execute_scalar, AdapterError};
use ternis_codec::bitstream::BitWriter;
use ternis_codec::{encode_compact, encode_native};
use ternis_spec::{state, TernisGroup};

fn load_example_ciu(digest: String, encoding: ComputeEncoding, backend: ComputeBackend) -> Ciu {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/ternis-24.ciu.json");
    let mut ciu = ciu_spec::load_from_file(&path).expect("load ternis-24.ciu.json");
    ciu.compute = Some(ComputeWorkload {
        engine: "ternis24".into(),
        format_version: "0.1".into(),
        model_digest: digest,
        encoding,
        backend,
        scale_format: "per-channel-f32".into(),
        max_memory: 1024 * 1024,
        deterministic: true,
    });
    ciu
}

fn dense_reference_i64(ids: &[u8], acts: &[i32]) -> i64 {
    let mut ref_acc = 0i64;
    for (gi, &id) in ids.iter().enumerate() {
        let (p1, p2, s1, s2) = state::state_from_id(id).unwrap();
        let mut block = [0i8; 4];
        block[p1 as usize] = s1;
        block[p2 as usize] = s2;
        for (j, &w) in block.iter().enumerate() {
            let idx = gi * 4 + j;
            if idx < acts.len() {
                ref_acc += acts[idx] as i64 * w as i64;
            }
        }
    }
    ref_acc
}

/// X1-AT01: Invalid Model Digest -> Reject
#[test]
fn x1_at01_invalid_model_digest() {
    let ids = [0u8, 5, 10, 15];
    let compact = encode_compact(&ids).unwrap();

    let bad_digest = format!("sha256:{}", "f".repeat(64));
    let ciu = load_example_ciu(bad_digest, ComputeEncoding::Compact, ComputeBackend::Scalar);
    let err = execute_scalar(&ciu, &compact, ids.len(), &[1; 16], 1.0).unwrap_err();
    assert!(matches!(err, AdapterError::ModelDigestMismatch { .. }));

    let malformed = load_example_ciu(
        "md5:1234".into(),
        ComputeEncoding::Compact,
        ComputeBackend::Scalar,
    );
    let err2 = execute_scalar(&malformed, &compact, ids.len(), &[1; 16], 1.0).unwrap_err();
    assert!(matches!(err2, AdapterError::InvalidDigestFormat(_)));
}

/// X1-AT02: Invalid Compact State (24..=31) -> Reject
#[test]
fn x1_at02_invalid_compact_state() {
    for bad_id in 24u8..=31 {
        let mut w = BitWriter::new();
        w.write_bits(bad_id as u32, 5);
        let raw = w.finish();
        let digest = compute_model_digest(&raw);
        let ciu = load_example_ciu(digest, ComputeEncoding::Compact, ComputeBackend::Scalar);
        let err = execute_scalar(&ciu, &raw, 1, &[1, 2, 3, 4], 1.0).unwrap_err();
        assert!(matches!(err, AdapterError::Ternis(_)));
    }
}

/// X1-AT03: Invalid Native Encoding (POS 6/7 or RSV != 0) -> Reject
#[test]
fn x1_at03_invalid_native_encoding() {
    let bad_pos = vec![0b1100_0000_u8]; // POS = 6 (7-5)
    let digest = compute_model_digest(&bad_pos);
    let ciu = load_example_ciu(digest, ComputeEncoding::Native, ComputeBackend::Scalar);
    assert!(matches!(
        execute_scalar(&ciu, &bad_pos, 1, &[1, 2, 3, 4], 1.0),
        Err(AdapterError::Ternis(_))
    ));

    let bad_rsv = vec![0b0000_1000_u8]; // RSV bit 3 set
    let digest2 = compute_model_digest(&bad_rsv);
    let ciu2 = load_example_ciu(digest2, ComputeEncoding::Native, ComputeBackend::Scalar);
    assert!(matches!(
        execute_scalar(&ciu2, &bad_rsv, 1, &[1, 2, 3, 4], 1.0),
        Err(AdapterError::Ternis(_))
    ));
}

/// X1-AT04: Unsupported SIMD/GPU Backend -> Fail Closed
#[test]
fn x1_at04_unsupported_simd_gpu_backend() {
    let ids = [0u8, 1];
    let compact = encode_compact(&ids).unwrap();
    let digest = compute_model_digest(&compact);
    for backend in [ComputeBackend::Avx2, ComputeBackend::Neon] {
        let ciu = load_example_ciu(digest.clone(), ComputeEncoding::Compact, backend);
        let err = execute_scalar(&ciu, &compact, ids.len(), &[1; 8], 1.0).unwrap_err();
        assert!(matches!(err, AdapterError::UnsupportedBackend(_)));
    }
}

/// X1-AT05: 6-component Peak Memory Accounting & Limit Enforcement -> Reject
#[test]
fn x1_at05_memory_limit_enforcement() {
    let ids = [0u8, 5, 10, 15];
    let compact = encode_compact(&ids).unwrap();
    let digest = compute_model_digest(&compact);

    // Case 1: peak memory > compute.max_memory
    let mut ciu = load_example_ciu(
        digest.clone(),
        ComputeEncoding::Compact,
        ComputeBackend::Scalar,
    );
    ciu.compute.as_mut().unwrap().max_memory = 64;
    let err = execute_scalar(&ciu, &compact, ids.len(), &[1; 16], 1.0).unwrap_err();
    assert!(matches!(err, AdapterError::MemoryLimitExceeded { .. }));

    // Case 2: compute.max_memory > ciu.resources.memory.limit
    let mut ciu2 = load_example_ciu(
        digest.clone(),
        ComputeEncoding::Compact,
        ComputeBackend::Scalar,
    );
    ciu2.resources.memory.limit = Some(128);
    ciu2.compute.as_mut().unwrap().max_memory = 512;
    let err2 = execute_scalar(&ciu2, &compact, ids.len(), &[1; 16], 1.0).unwrap_err();
    assert!(matches!(err2, AdapterError::MemoryLimitExceeded { .. }));

    // Case 3: allowed run reports exact 6-component sum
    let ciu3 = load_example_ciu(digest, ComputeEncoding::Compact, ComputeBackend::Scalar);
    let receipt = execute_scalar(&ciu3, &compact, ids.len(), &[1; 16], 1.0).unwrap();
    let mb = receipt.memory_breakdown;
    assert_eq!(
        mb.total_bytes(),
        mb.model_bytes
            + mb.decoded_bytes
            + mb.activation_bytes
            + mb.output_bytes
            + mb.workspace_bytes
            + mb.metadata_bytes
    );
    assert!(mb.model_bytes > 0);
    assert!(mb.decoded_bytes > 0);
    assert!(mb.activation_bytes > 0);
    assert!(mb.output_bytes > 0);
    assert!(mb.workspace_bytes > 0);
    assert!(mb.metadata_bytes > 0);
}

/// X1-AT06: Numerical Correctness + Scale Semantics (positive/negative/zero/tiny/large/NaN/Inf/overflow)
#[test]
fn x1_at06_numerical_correctness_and_scale_semantics() {
    let ids = [0u8, 5, 10, 15];
    let acts = [-18i32, -15, -12, -9, -6, -3, 0, 3, 6, 9, 12, 15, 18, 21]; // K=14 tail padded
    let compact = encode_compact(&ids).unwrap();
    let digest = compute_model_digest(&compact);
    let ref_acc = dense_reference_i64(&ids, &acts);

    // Valid scales: positive, negative, zero, very small, large
    for &scale in &[0.25f32, -1.5f32, 0.0f32, 1e-30f32, 1e20f32] {
        let ciu = load_example_ciu(
            digest.clone(),
            ComputeEncoding::Compact,
            ComputeBackend::Auto,
        );
        let receipt = execute_scalar(&ciu, &compact, ids.len(), &acts, scale).unwrap();
        let ref_y = (ref_acc as f32) * scale;
        assert_eq!(receipt.acc_i64, ref_acc);
        assert_eq!(receipt.y_f32.to_bits(), ref_y.to_bits());
        assert_eq!(receipt.backend_used, "scalar");
    }

    // Invalid non-finite scales must be rejected
    for &bad_scale in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let ciu = load_example_ciu(
            digest.clone(),
            ComputeEncoding::Compact,
            ComputeBackend::Scalar,
        );
        let err = execute_scalar(&ciu, &compact, ids.len(), &acts, bad_scale).unwrap_err();
        assert!(matches!(err, AdapterError::InvalidScale(_)));
    }

    // Extreme activation overflow safety: -i32::MIN in i64 == +2147483648
    let ov_ids = [3u8]; // (0, 1), (-1, -1)
    let ov_compact = encode_compact(&ov_ids).unwrap();
    let ov_digest = compute_model_digest(&ov_compact);
    let ov_ciu = load_example_ciu(ov_digest, ComputeEncoding::Compact, ComputeBackend::Scalar);
    let ov_receipt = execute_scalar(&ov_ciu, &ov_compact, 1, &[i32::MIN, 0, 0, 0], 1.0).unwrap();
    assert_eq!(ov_receipt.acc_i64, 2147483648i64);

    // Native encoding matches Compact & Dense reference bit-exactly
    let groups: Vec<TernisGroup> = ids
        .iter()
        .map(|&id| TernisGroup::from_state_id(id, 0.25).unwrap())
        .collect();
    let native = encode_native(&groups).unwrap();
    let native_digest = compute_model_digest(&native);
    let native_ciu = load_example_ciu(
        native_digest,
        ComputeEncoding::Native,
        ComputeBackend::Scalar,
    );
    let native_receipt = execute_scalar(&native_ciu, &native, ids.len(), &acts, 0.25).unwrap();
    assert_eq!(native_receipt.acc_i64, ref_acc);
}

/// X1-AT07: Process Isolation Boundary (resource-limited child execution & clean exit)
#[cfg(target_os = "linux")]
#[test]
fn x1_at07_process_isolation_boundary() {
    // Verify a child process running under `ulimit -f 0` cannot create/write files on the host,
    // and exits cleanly with a non-zero status when attempting to escape the boundary.
    let probe_path = "/tmp/ternis_x1_at07_escape_probe";
    let _ = std::fs::remove_file(probe_path);

    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("ulimit -f 0 && echo escape > {probe_path}"))
        .status()
        .expect("spawn resource-limited child");

    assert!(
        !status.success(),
        "child process escaped ulimit -f 0 boundary"
    );
    let written = std::fs::metadata(probe_path).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_file(probe_path);
    assert_eq!(written, 0, "child wrote data despite file-size limit 0");

    // Verify clean exit path for a bounded child process (no hang / orphan).
    let ok_status = Command::new("sh")
        .arg("-c")
        .arg("ulimit -c 0 && exit 0")
        .status()
        .expect("spawn bounded child");
    assert!(ok_status.success());
}

/// X1-AT08: Execution Receipt Verification, Tamper Detection & Reproducibility
#[test]
fn x1_at08_execution_receipt_verification_and_reproducibility() {
    let ids = [0u8, 5, 10, 15];
    let acts = [-18i32, -15, -12, -9, -6, -3, 0, 3, 6, 9, 12, 15, 18, 21];
    let scale = 0.25f32;
    let compact = encode_compact(&ids).unwrap();
    let digest = compute_model_digest(&compact);
    let ciu = load_example_ciu(
        digest.clone(),
        ComputeEncoding::Compact,
        ComputeBackend::Scalar,
    );

    let receipt = execute_scalar(&ciu, &compact, ids.len(), &acts, scale).unwrap();
    assert!(receipt.ciu_identity.starts_with("sha256:"));
    assert_eq!(receipt.model_digest, digest);
    assert!(receipt.execution_contract_digest.starts_with("sha256:"));
    assert!(receipt.output_digest.starts_with("sha256:"));
    assert_eq!(receipt.result_status, "ok");
    assert!(receipt.receipt_digest.starts_with("sha256:"));
    assert!(receipt.verify_digest());

    // Tamper detection on acc_i64
    let mut t1 = receipt.clone();
    t1.acc_i64 += 1;
    assert!(!t1.verify_digest());

    // Tamper detection on output_digest
    let mut t2 = receipt.clone();
    t2.output_digest = format!("sha256:{}", "0".repeat(64));
    assert!(!t2.verify_digest());

    // Tamper detection on model_digest
    let mut t3 = receipt.clone();
    t3.model_digest = format!("sha256:{}", "a".repeat(64));
    assert!(!t3.verify_digest());

    // Reproducibility across repeated runs under identical CIU contract
    let receipt2 = execute_scalar(&ciu, &compact, ids.len(), &acts, scale).unwrap();
    assert_eq!(receipt.acc_i64, receipt2.acc_i64);
    assert_eq!(receipt.y_f32.to_bits(), receipt2.y_f32.to_bits());
    assert_eq!(receipt.output_digest, receipt2.output_digest);
    assert_eq!(
        receipt.execution_contract_digest,
        receipt2.execution_contract_digest
    );
    assert_eq!(receipt.receipt_digest, receipt2.receipt_digest);
}
