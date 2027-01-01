//! Phase N5-C Linux Runtime Verification Tests (real host execution, zero mocks).

use execution::backends::linux::LinuxBackend;
use execution::core::{
    ExecutionPolicy, PlatformBackend, ResourceBudget, ResourceEnforcement, SpawnRequest,
    WorkloadSpec,
};

/// C-03: Secret environment variable on parent MUST NOT leak into spawned child workload.
#[test]
fn n5_c03_host_env_cleared_in_child() {
    let secret_key = "NEXUS_N5_C03_SECRET_TEST_VAR";
    // SAFETY: single test-scoped env var key unique to this test.
    unsafe {
        std::env::set_var(secret_key, "TOP_SECRET_VALUE");
    }
    let out_file = format!("/tmp/nexus_n5_c03_{}.txt", std::process::id());
    let script = format!("echo \"VAL=${{{secret_key}:-MISSING}}\" > {out_file}");
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n5-c03".into(),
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
    unsafe {
        std::env::remove_var(secret_key);
    }
    assert_eq!(status.code, Some(0));
    let content = std::fs::read_to_string(&out_file).expect("read child env output");
    let _ = std::fs::remove_file(&out_file);
    assert_eq!(
        content.trim(),
        "VAL=MISSING",
        "host secret leaked into child: {content:?}"
    );
}

/// C-04: Verify rootless PID and Network namespace isolation actually execute on host kernel.
#[test]
fn n5_c04_namespace_isolation_executes_on_host() {
    let backend = LinuxBackend::new();
    let req = SpawnRequest {
        id: "n5-c04".into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/true".into(),
            args: vec![],
            pid_namespace: true,
            net_namespace: true,
            no_new_privs: true,
            cwd: None,
            env: vec![],
        },
        policy: ExecutionPolicy::default(),
        budget: ResourceBudget::default(),
    };
    let mut inst = backend.spawn(req).expect("spawn in pid+net namespace");
    let status = inst.wait().expect("wait namespaced child");
    assert_eq!(status.code, Some(0));
}

/// C-11: Verify `fs_isolation` is honestly reported as `Unsupported`.
#[test]
fn n5_c11_fs_isolation_reported_unsupported() {
    let caps = LinuxBackend::new().capabilities();
    assert_eq!(
        caps.fs_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
}
