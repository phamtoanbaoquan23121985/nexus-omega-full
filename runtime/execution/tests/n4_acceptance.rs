#![cfg(target_os = "linux")]
//! Phase N4 Remediation — 14 Independently Identifiable Acceptance Tests (`N4-AT01` .. `N4-AT14`).
//! (`N4-AT15` is verified by the full N3 regression suite in `scripts/ci_gate.sh`.)

use ciu_spec::schema::{ComputeBackend, ComputeEncoding, ComputeWorkload};
use execution::backends::linux::LinuxBackend;
use execution::{
    ExecutionError, ExecutionInstance, ExecutionPolicy, ExitStatus, InstanceId, LifecycleManager,
    LifecycleState, PlatformBackend, ResourceAccounting, ResourceBudget, ResourceEnforcement,
    SecurityTier, SpawnRequest, WorkloadSpec,
};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Instant;
use ternis_adapter::compute_model_digest;
use ternis_codec::encode_compact;

struct FailingCleanupInstance {
    id: InstanceId,
    state: LifecycleState,
}

impl ExecutionInstance for FailingCleanupInstance {
    fn id(&self) -> &InstanceId {
        &self.id
    }
    fn state(&self) -> LifecycleState {
        self.state
    }
    fn wait(&mut self) -> execution::Result<ExitStatus> {
        self.state = LifecycleState::Stopped;
        Ok(ExitStatus {
            code: Some(0),
            signal: None,
        })
    }
    fn terminate(&mut self) -> execution::Result<()> {
        self.state = LifecycleState::Stopped;
        Ok(())
    }
    fn kill(&mut self) -> execution::Result<()> {
        self.terminate()
    }
    fn accounting(&self) -> ResourceAccounting {
        ResourceAccounting::default()
    }
    fn destroy(&mut self) -> execution::Result<()> {
        Err(ExecutionError::BackendError("simulated EBUSY".into()))
    }
}

/// N4-AT01: Automated audit verifying zero OS-specific leakage in `src/core/*.rs`.
#[test]
fn n4_at01_core_os_leakage_audit() {
    let core_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/core");
    let forbidden = [
        "libc::",
        "kernel::",
        "isolation::",
        "resources::",
        "unshare",
        "cgroup",
    ];
    for entry in fs::read_dir(&core_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            let content = fs::read_to_string(&path).unwrap();
            for pat in &forbidden {
                assert!(
                    !content.contains(pat),
                    "OS-specific token '{pat}' leaked into {}",
                    path.display()
                );
            }
        }
    }
}

/// N4-AT02: Real capability detection matches host kernel probe.
#[test]
fn n4_at02_real_capability_detection() {
    let backend = LinuxBackend::new();
    let probed = kernel::probe_kernel_features();
    let caps = backend.capabilities();
    assert_eq!(backend.name(), "linux");
    assert!(caps.backend_name.contains(&probed.kernel_release));
}

/// N4-AT03: Policy validation fails closed on unsupported requirements.
#[test]
fn n4_at03_fail_closed_policy() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at03".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget {
            gpu_memory_bytes: Some(1024 * 1024),
            ..Default::default()
        },
        policy: ExecutionPolicy::default(),
    };
    assert!(matches!(
        backend.validate(&req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}

/// N4-AT04: `spawn()` immediately creates a real running OS process (before `wait()`).
#[test]
fn n4_at04_real_process_spawn() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at04".into(),
        workload: WorkloadSpec::Native {
            executable: "sleep".into(),
            args: vec!["30".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    assert_eq!(mgr.state(), LifecycleState::Running);
    mgr.terminate().unwrap();
    assert_eq!(mgr.state(), LifecycleState::Stopped);
    mgr.destroy().unwrap();
}

/// N4-AT05: Namespace execution does NOT bypass `RLIMIT_AS` enforcement.
#[test]
fn n4_at05_real_resource_enforcement() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at05".into(),
        workload: WorkloadSpec::Native {
            executable: "python3".into(),
            args: vec!["-c".into(), "b = bytearray(64 * 1024 * 1024)".into()],
            pid_namespace: true,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget {
            memory_max_bytes: Some(16 * 1024 * 1024),
            ..Default::default()
        },
        policy: ExecutionPolicy {
            require_pid_isolation: true,
            ..Default::default()
        },
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let status = mgr.wait().unwrap();
    assert_ne!(
        status.code,
        Some(0),
        "RLIMIT_AS must be enforced even when pid_namespace=true"
    );
    mgr.destroy().unwrap();
}

/// N4-AT06: `terminate()` forcefully stops a real long-running `sleep 30` child promptly.
#[test]
fn n4_at06_real_process_termination() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at06".into(),
        workload: WorkloadSpec::Native {
            executable: "sleep".into(),
            args: vec!["30".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let start = Instant::now();
    mgr.terminate().unwrap();
    assert!(start.elapsed().as_secs() < 5, "terminate() took too long");
    assert_eq!(mgr.state(), LifecycleState::Stopped);
    mgr.destroy().unwrap();
}

/// N4-AT07: Security Invariant #6 — cleanup failure transitions to `Failed`, never `Destroyed`.
#[test]
fn n4_at07_cleanup_verification() {
    let inst = Box::new(FailingCleanupInstance {
        id: InstanceId("n4-at07".into()),
        state: LifecycleState::Running,
    });
    let mgr = LifecycleManager::new(inst);
    assert!(matches!(
        mgr.destroy(),
        Err(ExecutionError::CleanupFailed(_))
    ));
    assert_eq!(mgr.state(), LifecycleState::Failed);
}

/// N4-AT08: Recovery transitions `Failed -> Recovering -> Stopped`.
#[test]
fn n4_at08_recovery_behavior() {
    let inst = Box::new(FailingCleanupInstance {
        id: InstanceId("n4-at08".into()),
        state: LifecycleState::Running,
    });
    let mgr = LifecycleManager::new(inst);
    let _ = mgr.destroy();
    assert_eq!(mgr.state(), LifecycleState::Failed);
    let recovered = mgr.recover().unwrap();
    assert_eq!(recovered, LifecycleState::Stopped);
}

/// N4-AT09: Concurrent lifecycle `destroy()` calls are thread-safe.
#[test]
fn n4_at09_concurrent_lifecycle() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at09".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy::default(),
    };
    let mgr = Arc::new(LifecycleManager::new(backend.spawn(req).unwrap()));
    mgr.wait().unwrap();
    let m1 = Arc::clone(&mgr);
    let m2 = Arc::clone(&mgr);
    let t1 = thread::spawn(move || m1.destroy());
    let t2 = thread::spawn(move || m2.destroy());
    assert!(t1.join().unwrap().is_ok());
    assert!(t2.join().unwrap().is_ok());
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
}

/// N4-AT10: Repeated `destroy()` calls are idempotent.
#[test]
fn n4_at10_idempotent_destruction() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at10".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    mgr.wait().unwrap();
    mgr.destroy().unwrap();
    mgr.destroy().unwrap();
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
}

/// N4-AT11: Calling `destroy()` directly on a running `sleep 30` child kills and reaps it cleanly.
#[test]
fn n4_at11_no_orphan_processes() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at11".into(),
        workload: WorkloadSpec::Native {
            executable: "sleep".into(),
            args: vec!["30".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let start = Instant::now();
    mgr.destroy().unwrap();
    assert!(start.elapsed().as_secs() < 5);
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
}

/// N4-AT12: `pid_limit` capability reflects real host cgroups v2 delegation state.
#[test]
fn n4_at12_capability_verification() {
    let backend = LinuxBackend::new();
    let probed = kernel::probe_kernel_features();
    let caps = backend.capabilities();
    if probed.cgroup_v2_writable {
        assert_eq!(caps.pid_limit.enforcement, ResourceEnforcement::Enforced);
    } else {
        assert_eq!(caps.pid_limit.enforcement, ResourceEnforcement::Unsupported);
    }
    assert_eq!(caps.gpu_limit.enforcement, ResourceEnforcement::Unsupported);
}

/// N4-AT13: Native and TERNIS-24 Scalar share the exact same `ExecutionInstance` contract.
#[test]
fn n4_at13_native_and_ternis_shared_contract() {
    let ids = [0u8, 5, 10, 15];
    let compact = encode_compact(&ids).unwrap();
    let digest = compute_model_digest(&compact);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/ternis-24.ciu.json");
    let mut ciu = ciu_spec::load_from_file(&path).unwrap();
    ciu.compute = Some(ComputeWorkload {
        engine: "ternis24".into(),
        format_version: "0.1".into(),
        model_digest: digest,
        encoding: ComputeEncoding::Compact,
        backend: ComputeBackend::Scalar,
        scale_format: "per-channel-f32".into(),
        max_memory: 1024 * 1024,
        deterministic: true,
    });

    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at13".into(),
        workload: WorkloadSpec::TernisScalar {
            ciu: Box::new(ciu),
            model_bytes: compact,
            num_groups: ids.len(),
            activations: vec![-18, -15, -12, -9, -6, -3, 0, 3, 6, 9, 12, 15, 18, 21],
            scale: 0.25,
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy {
            tier: SecurityTier::ComputeSubstrate,
            ..Default::default()
        },
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let status = mgr.wait().unwrap();
    assert_eq!(status.code, Some(0));
    assert!(mgr.accounting().peak_memory_bytes > 0);
    mgr.destroy().unwrap();
}

/// N4-AT14: Unsupported TERNIS-24 SIMD backend (`avx2`) fails closed via `LifecycleManager`.
#[test]
fn n4_at14_unsupported_backend_behavior() {
    let ids = [0u8, 1];
    let compact = encode_compact(&ids).unwrap();
    let digest = compute_model_digest(&compact);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/ternis-24.ciu.json");
    let mut ciu = ciu_spec::load_from_file(&path).unwrap();
    ciu.compute = Some(ComputeWorkload {
        engine: "ternis24".into(),
        format_version: "0.1".into(),
        model_digest: digest,
        encoding: ComputeEncoding::Compact,
        backend: ComputeBackend::Avx2,
        scale_format: "per-channel-f32".into(),
        max_memory: 1024 * 1024,
        deterministic: true,
    });

    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-at14".into(),
        workload: WorkloadSpec::TernisScalar {
            ciu: Box::new(ciu),
            model_bytes: compact,
            num_groups: ids.len(),
            activations: vec![1; 8],
            scale: 1.0,
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy {
            tier: SecurityTier::ComputeSubstrate,
            ..Default::default()
        },
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let err = mgr.wait().unwrap_err();
    assert!(matches!(err, ExecutionError::TernisError(_)));
    assert_eq!(mgr.state(), LifecycleState::Failed);
}
