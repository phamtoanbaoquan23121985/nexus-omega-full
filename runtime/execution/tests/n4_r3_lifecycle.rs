#![cfg(target_os = "linux")]
//! Phase N4-R3 Lifecycle Integrity, Capability Isolation & Contract Consistency Tests.
//!
//! Tests requiring a writable delegated cgroups v2 subtree are marked `#[ignore]`
//! and are NEVER faked as passing on Environment A.

use execution::backends::linux::LinuxBackend;
use execution::core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionPolicy,
    LifecycleState, PlatformBackend, ResourceBudget, ResourceEnforcement, SecurityTier,
    SpawnRequest, WorkloadSpec,
};
use std::time::Duration;

fn base_caps(
    memory_limit: ResourceEnforcement,
    cpu_limit: ResourceEnforcement,
    pid_limit: ResourceEnforcement,
    resource_controller: ResourceEnforcement,
    gpu_limit: ResourceEnforcement,
) -> BackendCapabilities {
    BackendCapabilities {
        backend_name: "test-backend".into(),
        pid_isolation: CapabilityDescriptor::new(ResourceEnforcement::Enforced, false, "test"),
        net_isolation: CapabilityDescriptor::new(ResourceEnforcement::Enforced, false, "test"),
        fs_isolation: CapabilityDescriptor::new(ResourceEnforcement::BestEffort, false, "test"),
        syscall_filter: CapabilityDescriptor::new(ResourceEnforcement::Enforced, false, "test"),
        memory_limit: CapabilityDescriptor::new(memory_limit, false, "test"),
        cpu_limit: CapabilityDescriptor::new(cpu_limit, false, "test"),
        pid_limit: CapabilityDescriptor::new(pid_limit, false, "test"),
        resource_controller: CapabilityDescriptor::new(resource_controller, false, "test"),
        gpu_limit: CapabilityDescriptor::new(gpu_limit, true, "test"),
        identity_restriction: CapabilityDescriptor::new(
            ResourceEnforcement::BestEffort,
            false,
            "test",
        ),
    }
}

fn spawn_shell(script: &str, pid_namespace: bool) -> Box<dyn execution::core::ExecutionInstance> {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r3-shell".into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            pid_namespace,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        policy: ExecutionPolicy::default(),
        budget: ResourceBudget::default(),
    };
    backend.spawn(req).expect("spawn shell")
}

/// N4-R3-AT01: Leader exits while descendant remains alive; terminate() must kill descendant.
#[test]
fn n4_r3_at01_leader_exits_while_descendant_alive() {
    let pid_file = format!("/tmp/nexus_n4_r3_at01_{}.pid", std::process::id());
    let script = format!("sleep 30 & echo $! > {pid_file}; exit 0");
    let mut inst = spawn_shell(&script, false);
    std::thread::sleep(Duration::from_millis(120));
    inst.terminate().expect("terminate should succeed");
    assert_eq!(inst.state(), LifecycleState::Stopped);
    // N4.5: pid-file evidence is mandatory — missing evidence must FAIL, never pass silently.
    let pid_str = std::fs::read_to_string(&pid_file)
        .expect("pid file must exist (descendant never wrote it)");
    let pid: i32 = pid_str.trim().parse().expect("pid file must contain a pid");
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!alive, "descendant pid {pid} survived terminate()");
    let _ = std::fs::remove_file(&pid_file);
}

/// N4-R3-AT02: Descendant ignores SIGTERM; terminate() escalates to SIGKILL after grace period.
#[test]
fn n4_r3_at02_descendant_ignores_sigterm() {
    let pid_file = format!("/tmp/nexus_n4_r3_at02_{}.pid", std::process::id());
    let script = format!("sh -c 'trap \"\" TERM; echo $$ > {pid_file}; sleep 30' & wait");
    let mut inst = spawn_shell(&script, false);
    std::thread::sleep(Duration::from_millis(150));
    inst.terminate()
        .expect("terminate should escalate and succeed");
    assert_eq!(inst.state(), LifecycleState::Stopped);
    // N4.5: pid-file evidence is mandatory — missing evidence must FAIL.
    let pid_str = std::fs::read_to_string(&pid_file)
        .expect("pid file must exist (descendant never wrote it)");
    let pid: i32 = pid_str.trim().parse().expect("pid file must contain a pid");
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    assert!(
        !alive,
        "SIGTERM-ignoring descendant {pid} survived escalation"
    );
    let _ = std::fs::remove_file(&pid_file);
}

/// N4-R3-AT03: Process group termination with multiple descendants.
#[test]
fn n4_r3_at03_multiple_descendants_terminated() {
    let mut inst = spawn_shell("sleep 30 & sleep 30 & sleep 30 & wait", false);
    std::thread::sleep(Duration::from_millis(100));
    inst.terminate().expect("terminate multiple descendants");
    assert_eq!(inst.state(), LifecycleState::Stopped);
}

/// N4-R3-AT04: PID namespace descendant termination.
#[test]
fn n4_r3_at04_pid_namespace_descendant_termination() {
    let mut inst = spawn_shell("sleep 30 & wait", true);
    std::thread::sleep(Duration::from_millis(120));
    inst.terminate().expect("terminate pid namespace workload");
    assert_eq!(inst.state(), LifecycleState::Stopped);
}

/// N4-R3-AT05: cgroup.kill escalation (requires writable delegated cgroups v2 host).
#[test]
#[ignore = "requires writable delegated cgroups v2 host (Env B)"]
fn n4_r3_at05_cgroup_kill_escalation() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r3-at05".into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/sh".into(),
            args: vec!["-c".into(), "sleep 30 & wait".into()],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        policy: ExecutionPolicy::default(),
        budget: ResourceBudget {
            pids_max: Some(32),
            ..Default::default()
        },
    };
    let mut inst = backend.spawn(req).expect("spawn with delegated cgroup");
    inst.kill().expect("cgroup.kill escalation");
    assert_eq!(inst.state(), LifecycleState::Stopped);
    inst.destroy().expect("destroy unit");
    assert_eq!(inst.state(), LifecycleState::Destroyed);
}

/// N4-R3-AT06: No surviving workload after kill() + destroy().
#[test]
fn n4_r3_at06_no_surviving_workload_after_destroy() {
    let mut inst = spawn_shell("sleep 30 & wait", false);
    std::thread::sleep(Duration::from_millis(80));
    inst.destroy().expect("destroy kills and cleans up");
    assert_eq!(inst.state(), LifecycleState::Destroyed);
}

/// N4-R3-AT07: Idempotent terminate/destroy after leader and descendants exit.
#[test]
fn n4_r3_at07_no_false_stopped_and_idempotent() {
    let mut inst = spawn_shell("sleep 30 & exit 0", false);
    std::thread::sleep(Duration::from_millis(80));
    inst.terminate().expect("first terminate");
    assert_eq!(inst.state(), LifecycleState::Stopped);
    inst.terminate().expect("second terminate idempotent");
    assert_eq!(inst.state(), LifecycleState::Stopped);
}

/// N4-R3-AT11: Repeated wait() and reap are idempotent and preserve exit status.
#[test]
fn n4_r3_at11_repeated_wait_idempotent() {
    let mut inst = spawn_shell("exit 7", false);
    let s1 = inst.wait().expect("first wait");
    let s2 = inst.wait().expect("second wait");
    assert_eq!(s1.code, Some(7));
    assert_eq!(s2.code, Some(7));
    assert_eq!(inst.state(), LifecycleState::Failed);
}

/// N4-R3-AT12: Repeated destroy() is idempotent.
#[test]
fn n4_r3_at12_destroy_idempotent() {
    let mut inst = spawn_shell("exit 0", false);
    inst.wait().expect("wait");
    inst.destroy().expect("first destroy");
    assert_eq!(inst.state(), LifecycleState::Destroyed);
    inst.destroy().expect("second destroy");
    assert_eq!(inst.state(), LifecycleState::Destroyed);
}

/// N4-R3-AT13: `resource_controller` is checked independently from `pid_limit`.
#[test]
fn n4_r3_at13_resource_controller_capability_validation() {
    let caps = base_caps(
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,    // pid_limit is Enforced
        ResourceEnforcement::Unsupported, // resource_controller is Unsupported
        ResourceEnforcement::Unsupported,
    );
    let budget = ResourceBudget {
        hard_memory_max_bytes: Some(64 * 1024 * 1024),
        ..Default::default()
    };
    let err = validate_policy(&caps, &ExecutionPolicy::default(), &budget).unwrap_err();
    assert!(
        matches!(err, ExecutionError::UnsupportedCapability(ref s) if s == "resource_controller"),
        "expected resource_controller error, got {err:?}"
    );
}

/// N4-R3-AT14: Memory budget capability isolation (`memory_max_bytes` checks `memory_limit`).
#[test]
fn n4_r3_at14_memory_budget_capability_isolation() {
    let caps = base_caps(
        ResourceEnforcement::Unsupported,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Unsupported,
    );
    let budget = ResourceBudget {
        memory_max_bytes: Some(128 * 1024 * 1024),
        ..Default::default()
    };
    let err = validate_policy(&caps, &ExecutionPolicy::default(), &budget).unwrap_err();
    assert!(matches!(err, ExecutionError::UnsupportedCapability(ref s) if s == "memory_limit"));
}

/// N4-R3-AT15: CPU quota capability isolation (`cpu_quota_us`+`cpu_period_us` checks `resource_controller`).
#[test]
fn n4_r3_at15_cpu_quota_capability_isolation() {
    let caps = base_caps(
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Unsupported,
        ResourceEnforcement::Unsupported,
    );
    let budget = ResourceBudget {
        cpu_quota_us: Some(50_000),
        cpu_period_us: Some(100_000),
        ..Default::default()
    };
    let err = validate_policy(&caps, &ExecutionPolicy::default(), &budget).unwrap_err();
    assert!(
        matches!(err, ExecutionError::UnsupportedCapability(ref s) if s == "resource_controller")
    );
}

/// N4-R3-AT16: PID budget capability isolation (`pids_max` checks `resource_controller`).
#[test]
fn n4_r3_at16_pid_budget_capability_isolation() {
    let caps = base_caps(
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Unsupported,
        ResourceEnforcement::Unsupported,
    );
    let budget = ResourceBudget {
        pids_max: Some(16),
        ..Default::default()
    };
    let err = validate_policy(&caps, &ExecutionPolicy::default(), &budget).unwrap_err();
    assert!(
        matches!(err, ExecutionError::UnsupportedCapability(ref s) if s == "resource_controller")
    );
}

/// N4-R3-AT17: Unsupported GPU budget remains fail-closed.
#[test]
fn n4_r3_at17_gpu_budget_fail_closed() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n4-r3-at17".into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/true".into(),
            args: vec![],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: Vec::new(),
        },
        policy: ExecutionPolicy {
            tier: SecurityTier::Standard,
            ..Default::default()
        },
        budget: ResourceBudget {
            gpu_memory_bytes: Some(1024),
            ..Default::default()
        },
    };
    let err = backend.validate(&req).unwrap_err();
    assert!(matches!(err, ExecutionError::UnsupportedCapability(ref s) if s == "gpu_limit"));
}

/// N4-R3-AT18: ResourceBudget JSON serialization round-trip with standardized field name.
#[test]
fn n4_r3_at18_resource_budget_serialization_roundtrip() {
    let budget = ResourceBudget {
        memory_max_bytes: Some(1024),
        hard_memory_max_bytes: Some(2048),
        cpu_time_seconds: Some(10),
        cpu_quota_us: Some(50_000),
        cpu_period_us: Some(100_000),
        pids_max: Some(32),
        gpu_memory_bytes: None,
    };
    let json = serde_json::to_string(&budget).expect("serialize");
    assert!(json.contains("\"hard_memory_max_bytes\":2048"));
    let decoded: ResourceBudget = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, budget);
}

/// N4-R3-AT19: Invalid CPU quota configurations are rejected.
#[test]
fn n4_r3_at19_invalid_cpu_quota_rejection() {
    let caps = base_caps(
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Enforced,
        ResourceEnforcement::Unsupported,
    );
    let incomplete = ResourceBudget {
        cpu_quota_us: Some(50_000),
        cpu_period_us: None,
        ..Default::default()
    };
    assert!(matches!(
        validate_policy(&caps, &ExecutionPolicy::default(), &incomplete),
        Err(ExecutionError::PolicyViolation(_))
    ));
    let zero_period = ResourceBudget {
        cpu_quota_us: Some(50_000),
        cpu_period_us: Some(0),
        ..Default::default()
    };
    assert!(matches!(
        validate_policy(&caps, &ExecutionPolicy::default(), &zero_period),
        Err(ExecutionError::PolicyViolation(_))
    ));
}

/// N4-R3-AT20: Backend capabilities expose `resource_controller` honestly matching host state.
#[test]
fn n4_r3_at20_spec_source_contract_consistency() {
    let caps = LinuxBackend::new().capabilities();
    let probed = kernel::probe_kernel_features();
    if probed.cgroup_v2_writable {
        assert_eq!(
            caps.resource_controller.enforcement,
            ResourceEnforcement::Enforced
        );
    } else {
        assert_eq!(
            caps.resource_controller.enforcement,
            ResourceEnforcement::Unsupported
        );
    }
}
