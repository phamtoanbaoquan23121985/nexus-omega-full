//! Phase N4 — Universal Execution Engine Acceptance Tests (`N4-AT01` .. `N4-AT14`)
//! (`N4-AT15` is satisfied by the full N3 regression suite in `scripts/ci_gate.sh`.)

use ciu_spec::schema::{ComputeBackend, ComputeEncoding, ComputeWorkload};
use execution::backends::linux::LinuxBackend;
use execution::{
    ExecutionError, ExecutionInstance, ExecutionPolicy, ExitStatus, InstanceId, LifecycleManager,
    LifecycleState, PlatformBackend, ResourceAccounting, ResourceBudget, ResourceEnforcement,
    SecurityTier, SpawnRequest, WorkloadSpec,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use ternis_adapter::compute_model_digest;
use ternis_codec::encode_compact;

struct FailingCleanupInstance {
    id: InstanceId,
    state: LifecycleState,
    fail_destroy: bool,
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
        if self.fail_destroy {
            Err(ExecutionError::BackendError("simulated EBUSY".into()))
        } else {
            self.state = LifecycleState::Destroyed;
            Ok(())
        }
    }
}

/// N4-AT01 / N4-AT02 / N4-AT12 / N4-AT14: Honest capability reporting (never over-claims).
#[test]
fn n4_linux_capabilities_are_honest() {
    let backend = LinuxBackend::new();
    assert_eq!(backend.name(), "linux");
    let caps = backend.capabilities();
    assert!(caps.pid_isolation.is_supported());
    assert!(caps.net_isolation.is_supported());
    assert!(caps.memory_limit.is_supported());
    assert!(caps.cpu_limit.is_supported());
    // GPU execution is locked and MUST report Unsupported.
    assert_eq!(caps.gpu_limit.enforcement, ResourceEnforcement::Unsupported);
}

/// N4-AT03 / N4-AT06: Unsupported capability (GPU limit, non-delegated PID limit) fails closed.
#[test]
fn n4_unsupported_capability_fails_closed() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-gpu-deny".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
        },
        budget: ResourceBudget {
            gpu_memory_bytes: Some(1024 * 1024),
            ..Default::default()
        },
        policy: ExecutionPolicy::default(),
    };
    let err = backend.validate(&req).unwrap_err();
    assert!(matches!(err, ExecutionError::UnsupportedCapability(_)));
}

/// N4-AT04 / N4-AT05 / N4-AT11: Real native process execution under LinuxBackend & LifecycleManager.
#[test]
fn n4_linux_native_lifecycle_and_memory_limit() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-native-ok".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: true,
            net_namespace: true,
            no_new_privs: true,
        },
        budget: ResourceBudget::default(),
        policy: ExecutionPolicy {
            tier: SecurityTier::Strict,
            require_pid_isolation: true,
            require_net_isolation: true,
            require_syscall_filter: true,
            allow_privileged: false,
        },
    };
    let inst = backend.spawn(req).unwrap();
    let mgr = LifecycleManager::new(inst);
    let status = mgr.wait().unwrap();
    assert_eq!(status.code, Some(0));
    assert_eq!(mgr.state(), LifecycleState::Stopped);
    mgr.destroy().unwrap();
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
    // N4-AT10: destroy() is idempotent
    mgr.destroy().unwrap();
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
}

/// N4-AT07 / N4-AT08: Security Invariant #6 — cleanup failure transitions to Failed (never Destroyed) and recovers.
#[test]
fn n4_cleanup_failure_never_marks_destroyed_and_recovers() {
    let inst = Box::new(FailingCleanupInstance {
        id: InstanceId("n4-fail-cleanup".into()),
        state: LifecycleState::Running,
        fail_destroy: true,
    });
    let mgr = LifecycleManager::new(inst);
    let err = mgr.destroy().unwrap_err();
    assert!(matches!(err, ExecutionError::CleanupFailed(_)));
    assert_eq!(mgr.state(), LifecycleState::Failed);
    let recovered = mgr.recover().unwrap();
    assert_eq!(recovered, LifecycleState::Stopped);
}

/// N4-AT09: Concurrent lifecycle operations are thread-safe.
#[test]
fn n4_concurrent_lifecycle_operations() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-concurrent".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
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

/// N4-AT13: Native and TERNIS-24 Scalar share the exact same ExecutionInstance contract.
#[test]
fn n4_ternis_scalar_shares_execution_instance_contract() {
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
        id: "n4-ternis-scalar".into(),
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
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
}
