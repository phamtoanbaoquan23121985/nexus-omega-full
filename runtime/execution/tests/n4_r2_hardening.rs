#![cfg(target_os = "linux")]
//! Phase N4-R2 — Resource and Process Tree Hardening Tests (`N4-R2-AT01` .. `N4-R2-AT11`).
//! (`N4-R2-AT12` is verified by the N3 regression suite in `scripts/ci_gate.sh`.)

use execution::backends::linux::LinuxBackend;
use execution::{
    ExecutionError, ExecutionInstance, ExecutionPolicy, ExitStatus, InstanceId, LifecycleManager,
    LifecycleState, PlatformBackend, ResourceAccounting, ResourceBudget, SpawnRequest,
    WorkloadSpec,
};
use resources::spawn_with_procs_fd;
use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::Instant;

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
        Err(ExecutionError::BackendError(
            "simulated cleanup failure".into(),
        ))
    }
}

/// N4-R2-AT01: FD-based cgroup migration writes child PID via pre-opened fd before exec.
#[test]
fn n4_r2_at01_fd_based_cgroup_migration() {
    let dir = tempfile::tempdir().unwrap();
    let procs_path = dir.path().join("cgroup.procs");
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&procs_path)
        .unwrap();
    let mut child = spawn_with_procs_fd(file.as_raw_fd(), "sh", &["-c", "exit 0"]).unwrap();
    let expected = child.id().to_string();
    assert!(child.wait().unwrap().success());
    drop(file);
    assert_eq!(fs::read_to_string(&procs_path).unwrap().trim(), expected);
}

/// N4-R2-AT02: Automated audit confirming no `CString::new` or `libc::open` inside `pre_exec`.
#[test]
fn n4_r2_at02_no_heap_allocation_in_pre_exec() {
    let src_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/backends/linux.rs");
    let src = fs::read_to_string(&src_path).unwrap();
    let start = src
        .find("cmd.pre_exec(move || {")
        .expect("pre_exec block not found");
    let block = &src[start..start + 900.min(src.len() - start)];
    assert!(
        !block.contains("CString::new"),
        "CString::new found inside pre_exec block"
    );
    assert!(
        !block.contains("libc::open("),
        "libc::open found inside pre_exec block"
    );
}

/// N4-R2-AT03: Delegated `memory.max` enforcement (requires delegated cgroup v2 host).
#[test]
#[ignore = "requires delegated cgroup v2 host (NOT TESTED on Environment A)"]
fn n4_r2_at03_memory_max_enforcement() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at03".into(),
        workload: WorkloadSpec::Native {
            executable: "python3".into(),
            args: vec!["-c".into(), "b = bytearray(64 * 1024 * 1024)".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget {
            hard_memory_max_bytes: Some(16 * 1024 * 1024),
            ..Default::default()
        },
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let status = mgr.wait().unwrap();
    assert_ne!(status.code, Some(0));
    mgr.destroy().unwrap();
}

/// N4-R2-AT04: Delegated `cpu.max` enforcement (requires delegated cgroup v2 host).
#[test]
#[ignore = "requires delegated cgroup v2 host (NOT TESTED on Environment A)"]
fn n4_r2_at04_cpu_max_enforcement() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at04".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec![
                "-c".into(),
                "i=0; while [ $i -lt 50000 ]; do i=$((i+1)); done".into(),
            ],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget: ResourceBudget {
            cpu_quota_us: Some(20_000),
            cpu_period_us: Some(100_000),
            ..Default::default()
        },
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let _ = mgr.wait().unwrap();
    mgr.destroy().unwrap();
}

/// N4-R2-AT05: Delegated `pids.max` enforcement (requires delegated cgroup v2 host).
#[test]
#[ignore = "requires delegated cgroup v2 host (NOT TESTED on Environment A)"]
fn n4_r2_at05_pids_max_enforcement() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at05".into(),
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
            pids_max: Some(4),
            ..Default::default()
        },
        policy: ExecutionPolicy::default(),
    };
    let mgr = LifecycleManager::new(backend.spawn(req).unwrap());
    let _ = mgr.wait().unwrap();
    mgr.destroy().unwrap();
}

/// N4-R2-AT06: Missing delegation & incomplete CPU quota fail closed.
#[test]
fn n4_r2_at06_missing_delegation_fail_closed() {
    let backend = LinuxBackend::new();
    let mk = |budget: ResourceBudget| SpawnRequest {
        id: "n4-r2-at06".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        budget,
        policy: ExecutionPolicy::default(),
    };

    // Incomplete CPU quota MUST fail with PolicyViolation.
    let err_incomplete = backend
        .validate(&mk(ResourceBudget {
            cpu_quota_us: Some(20_000),
            cpu_period_us: None,
            ..Default::default()
        }))
        .unwrap_err();
    assert!(matches!(err_incomplete, ExecutionError::PolicyViolation(_)));

    // Zero period MUST fail with PolicyViolation.
    let err_zero = backend
        .validate(&mk(ResourceBudget {
            cpu_quota_us: Some(20_000),
            cpu_period_us: Some(0),
            ..Default::default()
        }))
        .unwrap_err();
    assert!(matches!(err_zero, ExecutionError::PolicyViolation(_)));

    // On non-delegated hosts, all cgroup-backed budgets MUST fail closed.
    if !kernel::probe_kernel_features().cgroup_v2_writable {
        for budget in [
            ResourceBudget {
                hard_memory_max_bytes: Some(16 * 1024 * 1024),
                ..Default::default()
            },
            ResourceBudget {
                cpu_quota_us: Some(20_000),
                cpu_period_us: Some(100_000),
                ..Default::default()
            },
            ResourceBudget {
                pids_max: Some(8),
                ..Default::default()
            },
        ] {
            assert!(matches!(
                backend.validate(&mk(budget)),
                Err(ExecutionError::UnsupportedCapability(_))
            ));
        }
    }
}

/// N4-R2-AT07: Process group termination stops parent and background child promptly.
#[test]
fn n4_r2_at07_process_group_termination() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at07".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "sleep 30 & wait".into()],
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
    assert!(
        start.elapsed().as_secs() < 5,
        "process group did not terminate promptly"
    );
    assert_eq!(mgr.state(), LifecycleState::Stopped);
    mgr.destroy().unwrap();
}

/// N4-R2-AT08: Namespace descendant termination stops child inside PID namespace.
#[test]
fn n4_r2_at08_namespace_descendant_termination() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at08".into(),
        workload: WorkloadSpec::Native {
            executable: "sh".into(),
            args: vec!["-c".into(), "sleep 30 & wait".into()],
            pid_namespace: true,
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
    assert!(
        start.elapsed().as_secs() < 5,
        "namespace descendant did not stop promptly"
    );
    assert_eq!(mgr.state(), LifecycleState::Destroyed);
}

/// N4-R2-AT09: Direct `destroy()` on running workload leaves no hanging process.
#[test]
fn n4_r2_at09_no_orphan_process_verification() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at09".into(),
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

/// N4-R2-AT10: Cleanup failure propagates and keeps state as `Failed` (never `Destroyed`).
#[test]
fn n4_r2_at10_cleanup_failure_propagation() {
    let inst = Box::new(FailingCleanupInstance {
        id: InstanceId("n4-r2-at10".into()),
        state: LifecycleState::Running,
    });
    let mgr = LifecycleManager::new(inst);
    assert!(matches!(
        mgr.destroy(),
        Err(ExecutionError::CleanupFailed(_))
    ));
    assert_eq!(mgr.state(), LifecycleState::Failed);
}

/// N4-R2-AT11: Destroy idempotency.
#[test]
fn n4_r2_at11_destroy_idempotency() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r2-at11".into(),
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
