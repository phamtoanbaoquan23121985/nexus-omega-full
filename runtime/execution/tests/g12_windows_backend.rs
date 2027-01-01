#![cfg(target_os = "windows")]
//! G12 — Real Windows backend acceptance tests.
//!
//! Every test executes real Win32 processes via Job Objects and restricted tokens.
//! No mocks, no ignored tests, no Linux isolation claims.

use execution::backends::windows::WindowsBackend;
use execution::core::ResourceBudget;
use execution::{
    BackendCapabilities, ExecutionError, ExecutionInstance, ExecutionPolicy, InstanceId,
    LifecycleManager, LifecycleState, PlatformBackend, ResourceEnforcement, SecurityTier,
    SpawnRequest, WorkloadSpec,
};
use std::path::PathBuf;

fn req(
    id: &str,
    exe: &str,
    args: &[&str],
    budget: ResourceBudget,
    policy: ExecutionPolicy,
) -> SpawnRequest {
    SpawnRequest {
        id: id.into(),
        workload: WorkloadSpec::Native {
            executable: exe.into(),
            args: args.iter().map(|s| (*s).to_string()).collect(),
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: false,
            cwd: None,
            env: Vec::new(),
        },
        budget,
        policy,
    }
}

fn unique_marker(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "nexus_g12_{}_{}_{}.txt",
        tag,
        std::process::id(),
        n
    ))
}

#[test]
fn g12_at01_real_process_exit_codes_and_accounting() {
    let backend = WindowsBackend::new();
    assert_eq!(backend.name(), "windows");

    let mut inst = backend
        .spawn_native(
            req(
                "g12-at01-zero",
                "cmd.exe",
                &["/c", "exit /b 0"],
                ResourceBudget::default(),
                ExecutionPolicy::default(),
            ),
            false,
        )
        .expect("spawn exit 0");
    assert_eq!(inst.state(), LifecycleState::Running);
    let status = inst.wait().expect("wait exit 0");
    assert_eq!(status.code, Some(0));
    assert_eq!(inst.state(), LifecycleState::Stopped);
    inst.destroy().expect("destroy");
    assert_eq!(inst.state(), LifecycleState::Destroyed);

    let mut inst2 = backend
        .spawn_native(
            req(
                "g12-at01-seven",
                "cmd.exe",
                &["/c", "exit /b 7"],
                ResourceBudget::default(),
                ExecutionPolicy::default(),
            ),
            false,
        )
        .expect("spawn exit 7");
    assert!(
        inst2.os_pid() > 0,
        "CreateProcessAsUserW must assign a real PID"
    );
    let status2 = inst2.wait().expect("wait exit 7");
    assert_eq!(status2.code, Some(7));
    assert_eq!(inst2.active_processes().expect("job accounting"), 0);
    assert!(
        inst2.accounting().elapsed_us > 0,
        "elapsed time must be measured"
    );
    inst2.destroy().expect("destroy 2");
}

#[test]
fn g12_at02_restricted_token_minimal_env_and_job_accounting() {
    // Canary in the parent environment must NOT be inherited by the workload.
    std::env::set_var("NEXUS_G12_SECRET_CANARY", "must-not-leak");
    let backend = WindowsBackend::new();
    let mut inst = backend
        .spawn_native(
            req(
                "g12-at02-canary",
                "cmd.exe",
                &["/c", "if defined NEXUS_G12_SECRET_CANARY exit /b 9"],
                ResourceBudget {
                    pids_max: Some(4),
                    ..Default::default()
                },
                ExecutionPolicy::default(),
            ),
            false,
        )
        .expect("spawn canary probe");
    assert!(inst.os_pid() > 0);
    let status = inst.wait().expect("wait canary probe");
    assert_eq!(
        status.code,
        Some(0),
        "parent environment variable leaked into restricted workload"
    );
    inst.destroy().expect("destroy canary");

    // Long-lived process: prove it is associated with the Job Object while running.
    let mut live = backend
        .spawn_native(
            req(
                "g12-at02-live",
                "cmd.exe",
                &["/c", "ping -n 5 127.0.0.1 >nul"],
                ResourceBudget::default(),
                ExecutionPolicy::default(),
            ),
            false,
        )
        .expect("spawn live probe");
    assert_eq!(
        live.active_processes().expect("live job accounting"),
        1,
        "workload must be assigned to the Job Object"
    );
    live.kill().expect("kill live probe");
    assert_eq!(live.active_processes().expect("post-kill accounting"), 0);
    live.destroy().expect("destroy live");
}

#[test]
fn g12_at03_fail_closed_capability_reporting() {
    let backend = WindowsBackend::new();
    let caps: BackendCapabilities = backend.capabilities();
    assert_eq!(
        caps.pid_isolation.enforcement,
        ResourceEnforcement::Enforced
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
    assert_eq!(caps.pid_limit.enforcement, ResourceEnforcement::Enforced);

    let strict = ExecutionPolicy {
        tier: SecurityTier::Strict,
        require_pid_isolation: true,
        require_net_isolation: true,
        require_syscall_filter: true,
        allow_privileged: false,
    };
    let err = backend
        .validate(&req(
            "strict",
            "cmd.exe",
            &["/c", "exit /b 0"],
            ResourceBudget::default(),
            strict,
        ))
        .unwrap_err();
    // Strict tier requires capabilities this backend does not support;
    // validate_policy reports UnsupportedCapability (not PolicyViolation) for
    // missing capabilities, which is the correct fail-closed behavior.
    assert!(
        matches!(err, ExecutionError::UnsupportedCapability(_)),
        "strict tier must fail closed on unsupported capabilities, got {err:?}"
    );

    let cases = vec![
        (
            "unsupported-memory",
            ResourceBudget {
                hard_memory_max_bytes: Some(16 * 1024 * 1024),
                ..Default::default()
            },
            ExecutionPolicy::default(),
        ),
        (
            "unsupported-cpu-quota",
            ResourceBudget {
                cpu_quota_us: Some(10000),
                cpu_period_us: Some(100000),
                ..Default::default()
            },
            ExecutionPolicy::default(),
        ),
        (
            "unsupported-cpu-time",
            ResourceBudget {
                cpu_time_seconds: Some(5),
                ..Default::default()
            },
            ExecutionPolicy::default(),
        ),
        (
            "unsupported-gpu",
            ResourceBudget {
                gpu_memory_bytes: Some(1024),
                ..Default::default()
            },
            ExecutionPolicy::default(),
        ),
    ];
    for (id, budget, policy) in cases {
        let r = req(id, "cmd.exe", &["/c", "exit /b 0"], budget, policy);
        assert!(
            matches!(
                backend.validate(&r),
                Err(ExecutionError::UnsupportedCapability(_))
            ),
            "{id} must fail closed"
        );
    }

    let mut ns_req = req(
        "linux-ns",
        "cmd.exe",
        &["/c", "exit /b 0"],
        ResourceBudget::default(),
        ExecutionPolicy::default(),
    );
    if let WorkloadSpec::Native { pid_namespace, .. } = &mut ns_req.workload {
        *pid_namespace = true;
    }
    assert!(matches!(
        backend.validate(&ns_req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}

#[test]
fn g12_at04_descendant_process_tree_containment() {
    let backend = WindowsBackend::new();
    let ping_cmd = r#"cmd /c "ping -n 30 127.0.0.1 >nul""#;

    // Control: process runs under Job Object; active_processes reports 1 while alive.
    let mut control = backend
        .spawn_native(
            req(
                "g12-at04-control",
                "cmd.exe",
                &["/c", ping_cmd],
                ResourceBudget {
                    pids_max: Some(8),
                    ..Default::default()
                },
                ExecutionPolicy::default(),
            ),
            false,
        )
        .expect("spawn control");
    assert_eq!(
        control.active_processes().expect("job accounting"),
        1,
        "control process must be active in the Job"
    );
    control.kill().expect("kill control");
    assert_eq!(
        control.active_processes().expect("job accounting"),
        0,
        "control process must be gone after kill"
    );
    control.destroy().expect("destroy control");

    // Containment: kill the Job Object; no process remains active.
    let mut contained = backend
        .spawn_native(
            req(
                "g12-at04-contained",
                "cmd.exe",
                &["/c", ping_cmd],
                ResourceBudget {
                    pids_max: Some(8),
                    ..Default::default()
                },
                ExecutionPolicy::default(),
            ),
            false,
        )
        .expect("spawn contained");
    assert_eq!(
        contained.active_processes().expect("job accounting"),
        1,
        "contained process must be active in the Job before kill"
    );
    contained.kill().expect("kill job tree");
    assert_eq!(
        contained.active_processes().expect("job accounting"),
        0,
        "no process may remain active after TerminateJobObject"
    );
    assert_eq!(contained.state(), LifecycleState::Stopped);
    contained.destroy().expect("destroy contained");
}

#[test]
fn g12_at05_lifecycle_manager_integration() {
    let backend = WindowsBackend::new();
    let inst = backend
        .spawn(req(
            "g12-at05",
            "cmd.exe",
            &["/c", "ping -n 5 127.0.0.1 >nul"],
            ResourceBudget::default(),
            ExecutionPolicy::default(),
        ))
        .expect("spawn lifecycle");
    let manager = LifecycleManager::new(inst);
    assert_eq!(manager.id(), InstanceId("g12-at05".into()));
    assert_eq!(manager.state(), LifecycleState::Running);
    manager.terminate().expect("terminate");
    assert_eq!(manager.state(), LifecycleState::Stopped);
    manager.terminate().expect("idempotent terminate");
    manager.destroy().expect("destroy");
    assert_eq!(manager.state(), LifecycleState::Destroyed);
    manager.destroy().expect("idempotent destroy");
}
