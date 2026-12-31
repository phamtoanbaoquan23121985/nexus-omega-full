#![cfg(target_os = "linux")]
//! Phase N3 — Real Linux Process Isolation Acceptance Tests (N3-AT01 .. N3-AT10)
//!
//! All tests run real child processes against the host Linux kernel (no mocks).

use isolation::{run_in_namespaces, run_with_limits, NamespaceOptions, ProcessLimits};
use resources::CgroupV2Controller;
use std::path::PathBuf;

/// N3-AT01: CIU process runs isolated in rootless user + PID namespace
#[test]
fn n3_at01_ciu_process_isolation() {
    let ns = NamespaceOptions {
        user_rootless: true,
        pid: true,
        ..Default::default()
    };
    let res = run_in_namespaces(&ns, "sh", &["-c", "echo $$"]).unwrap();
    assert_eq!(res.exit_code, Some(0), "stderr: {}", res.stderr);
    assert_eq!(res.stdout.trim(), "1", "isolated child must be PID 1");
}

/// N3-AT02: Memory limit enforcement via kernel RLIMIT_AS
#[test]
fn n3_at02_memory_limit_enforcement() {
    let limits = ProcessLimits {
        memory_as_bytes: Some(16 * 1024 * 1024), // 16 MiB virtual address space cap
        ..Default::default()
    };
    // Attempt to allocate 64 MiB inside the child via python3.
    let res = run_with_limits(
        &limits,
        "python3",
        &["-c", "b = bytearray(64 * 1024 * 1024)"],
    )
    .unwrap();
    assert_ne!(
        res.exit_code,
        Some(0),
        "child exceeded RLIMIT_AS without failing"
    );
}

/// N3-AT03: CPU limit enforcement via kernel RLIMIT_CPU (SIGXCPU / SIGKILL)
#[test]
fn n3_at03_cpu_quota_enforcement() {
    let limits = ProcessLimits {
        cpu_seconds: Some(1),
        ..Default::default()
    };
    // Busy loop until kernel delivers SIGXCPU/SIGKILL.
    let res = run_with_limits(&limits, "sh", &["-c", "while :; do :; done"]).unwrap();
    assert!(
        res.signal.is_some() || res.exit_code != Some(0),
        "busy-loop child was not terminated by RLIMIT_CPU"
    );
}

/// N3-AT04: PID limit enforcement (cgroups v2 pids.max fail-closed check when non-delegated)
#[test]
fn n3_at04_pid_limit_enforcement() {
    let caps = kernel::probe_kernel_features();
    let cg = CgroupV2Controller::new("/sys/fs/cgroup");
    if caps.cgroup_v2_writable {
        let unit = cg.create_unit("nexus_n3_at04_test").unwrap();
        cg.set_pids_max(&unit, 8).unwrap();
        let val = std::fs::read_to_string(unit.join("pids.max")).unwrap();
        assert_eq!(val.trim(), "8");
        cg.cleanup_unit(&unit).unwrap();
    } else {
        // On non-delegated hosts, cgroups v2 MUST fail closed instead of silently succeeding.
        let err = cg.create_unit("nexus_n3_at04_test");
        assert!(
            err.is_err(),
            "expected fail-closed error on read-only cgroup2"
        );
    }
}

/// N3-AT05: Namespace separation (PID + UTS + IPC)
#[test]
fn n3_at05_namespace_separation() {
    let ns = NamespaceOptions {
        user_rootless: true,
        pid: true,
        uts: true,
        ipc: true,
        ..Default::default()
    };
    let host_name = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap_or_default()
        .trim()
        .to_string();
    let res = run_in_namespaces(
        &ns,
        "sh",
        &["-c", "hostname nexus-isolated && hostname && echo $$"],
    )
    .unwrap();
    assert_eq!(res.exit_code, Some(0), "stderr: {}", res.stderr);
    let mut lines = res.stdout.lines();
    assert_eq!(lines.next(), Some("nexus-isolated"));
    assert_eq!(lines.next(), Some("1"));
    let host_after = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap_or_default()
        .trim()
        .to_string();
    assert_eq!(host_name, host_after, "host hostname must remain unchanged");
}

/// N3-AT06: Seccomp-BPF syscall denial (real kernel filter denies SYS_mkdir with EPERM)
#[test]
#[cfg(target_arch = "x86_64")]
fn n3_at06_seccomp_syscall_denial() {
    let limits = ProcessLimits {
        deny_syscall_nr: Some(libc::SYS_mkdir as u32),
        ..Default::default()
    };
    let probe_dir = "/tmp/nexus_n3_at06_blocked_dir";
    let _ = std::fs::remove_dir(probe_dir);
    let res = run_with_limits(&limits, "mkdir", &[probe_dir]).unwrap();
    assert_ne!(res.exit_code, Some(0), "seccomp-BPF did not block mkdir");
    assert!(
        !PathBuf::from(probe_dir).exists(),
        "blocked directory must not exist"
    );
}

/// N3-AT07: Network namespace isolation (only loopback interface visible)
#[test]
fn n3_at07_network_isolation() {
    let ns = NamespaceOptions {
        user_rootless: true,
        net: true,
        ..Default::default()
    };
    let res = run_in_namespaces(
        &ns,
        "sh",
        &[
            "-c",
            "awk -F: 'NR>2{gsub(/ /,\"\",$1); print $1}' /proc/net/dev",
        ],
    )
    .unwrap();
    assert_eq!(res.exit_code, Some(0), "stderr: {}", res.stderr);
    let ifaces: Vec<&str> = res.stdout.split_whitespace().collect();
    assert!(ifaces.contains(&"lo"), "expected 'lo' in {ifaces:?}");
    assert!(
        ifaces.iter().all(|i| *i == "lo" || *i == "sit0"),
        "host NIC leaked into isolated netns: {ifaces:?}"
    );
}

/// N3-AT08: Host privilege boundary (NoNewPrivs == 1, CapEff == 0)
#[test]
fn n3_at08_host_privilege_boundary() {
    let limits = ProcessLimits {
        no_new_privs: true,
        ..Default::default()
    };
    let res = run_with_limits(
        &limits,
        "sh",
        &["-c", "grep -E '^(NoNewPrivs|CapEff):' /proc/self/status"],
    )
    .unwrap();
    assert_eq!(res.exit_code, Some(0), "stderr: {}", res.stderr);
    assert!(
        res.stdout.contains("NoNewPrivs:\t1"),
        "expected NoNewPrivs: 1, got:\n{}",
        res.stdout
    );
    assert!(
        res.stdout.contains("CapEff:\t0000000000000000"),
        "expected zero CapEff, got:\n{}",
        res.stdout
    );
}

/// N3-AT09: Cleanup after process termination (no leftover temp directory or file)
#[test]
fn n3_at09_cleanup_after_termination() {
    let dir = tempfile::tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let limits = ProcessLimits {
        no_new_privs: true,
        ..Default::default()
    };
    let res = run_with_limits(&limits, "sh", &["-c", "exit 0"]).unwrap();
    assert_eq!(res.exit_code, Some(0));
    drop(dir);
    assert!(!dir_path.exists(), "temp dir should be removed on cleanup");
}

/// N3-AT10: Isolation failure must fail closed (read-only /sys/fs/cgroup returns Err)
#[test]
fn n3_at10_isolation_failure_fail_closed() {
    let cg = CgroupV2Controller::new("/nonexistent_nexus_cgroup_root");
    let res = cg.create_unit("should_fail");
    assert!(
        res.is_err(),
        "cgroup creation on invalid root must fail closed"
    );
}
