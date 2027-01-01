//! Phase N5-B HELLGATE Adversarial Security Tests.
//!
//! Tests run against real `LinuxBackend` and `validate_policy` without mocks.

use execution::backends::linux::LinuxBackend;
use execution::core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionPolicy,
    PlatformBackend, ResourceBudget, ResourceEnforcement, SecurityTier, SpawnRequest, WorkloadSpec,
};

fn strict_unsupported_caps() -> BackendCapabilities {
    let unsupported = CapabilityDescriptor::new(ResourceEnforcement::Unsupported, false, "test");
    BackendCapabilities {
        backend_name: "adversarial-test".into(),
        pid_isolation: unsupported.clone(),
        net_isolation: unsupported.clone(),
        fs_isolation: unsupported.clone(),
        syscall_filter: unsupported.clone(),
        memory_limit: unsupported.clone(),
        cpu_limit: unsupported.clone(),
        pid_limit: unsupported.clone(),
        resource_controller: unsupported.clone(),
        gpu_limit: unsupported.clone(),
        identity_restriction: unsupported,
    }
}

/// HG-AT01: Strict tier MUST fail closed when pid_isolation or syscall_filter is unsupported.
#[test]
fn hg_at01_strict_tier_fail_closed() {
    let caps = strict_unsupported_caps();
    let policy = ExecutionPolicy {
        tier: SecurityTier::Strict,
        ..Default::default()
    };
    let err = validate_policy(&caps, &policy, &ResourceBudget::default()).unwrap_err();
    assert!(matches!(err, ExecutionError::PolicyViolation(_)));
}

/// HG-AT02: Verify PR_SET_NO_NEW_PRIVS is actually set inside a spawned workload (`/proc/self/status`).
#[test]
fn hg_at02_no_new_privs_enforced_in_child() {
    let out_file = format!("/tmp/nexus_hg_at02_{}.txt", std::process::id());
    let script = format!("grep '^NoNewPrivs:' /proc/self/status > {out_file}");
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "hg-at02".into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/sh".into(),
            args: vec!["-c".into(), script],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: vec![],
        },
        policy: ExecutionPolicy::default(),
        budget: ResourceBudget::default(),
    };
    let mut inst = backend.spawn(req).expect("spawn child");
    let status = inst.wait().expect("wait child");
    assert_eq!(status.code, Some(0));
    let content = std::fs::read_to_string(&out_file).expect("read NoNewPrivs status");
    let _ = std::fs::remove_file(&out_file);
    assert!(
        content.contains('1'),
        "expected NoNewPrivs: 1 in child, got: {content:?}"
    );
}

/// HG-AT04: Delegated budgets MUST fail closed on non-delegated host (Env A).
#[test]
fn hg_at04_delegated_budget_fail_closed_without_controller() {
    let probed = kernel::probe_kernel_features();
    if probed.cgroup_v2_writable {
        return; // Env B has writable delegated cgroups v2.
    }
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "hg-at04".into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/true".into(),
            args: vec![],
            pid_namespace: false,
            net_namespace: false,
            no_new_privs: true,
            cwd: None,
            env: vec![],
        },
        policy: ExecutionPolicy::default(),
        budget: ResourceBudget {
            hard_memory_max_bytes: Some(32 * 1024 * 1024),
            ..Default::default()
        },
    };
    let err = backend.spawn(req).err().expect("must fail closed");
    assert!(
        matches!(err, ExecutionError::UnsupportedCapability(ref s) if s == "resource_controller"),
        "expected resource_controller error, got: {err:?}"
    );
}
