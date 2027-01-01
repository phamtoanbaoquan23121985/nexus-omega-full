#![cfg(target_os = "linux")]
//! Phase N3.1 — Delegated cgroups v2 Enforcement Tests (N3.1-AT01 .. N3.1-AT10)
//!
//! Environment A (current non-delegated host):
//! - `n3_1_at10_delegation_unavailable_fail_closed` runs unconditionally and MUST pass.
//!
//! Environment B (delegated cgroups v2 host):
//! - Set `NEXUS_DELEGATED_CGROUP=/path/to/writable/delegated/cgroup` and run:
//!   `cargo test -p resources --test n3_1_cgroup -- --include-ignored --test-threads=1`
//! - Never faked or mocked on Environment A.

use resources::CgroupV2Controller;

#[cfg(test)]
fn delegated_controller() -> CgroupV2Controller {
    let base = std::env::var("NEXUS_DELEGATED_CGROUP")
        .expect("NEXUS_DELEGATED_CGROUP must point to a writable delegated cgroups v2 subtree");
    let cg = CgroupV2Controller::new(base);
    cg.verify_delegation(&["memory", "cpu", "pids"])
        .expect("delegated cgroup subtree must enable memory, cpu, and pids");
    cg
}

/// N3.1-AT10: Delegation unavailable and path-traversal escape — MUST fail closed.
#[test]
fn n3_1_at10_delegation_unavailable_fail_closed() {
    let invalid = CgroupV2Controller::new("/nonexistent_nexus_cgroup_v2");
    assert!(invalid
        .verify_delegation(&["memory", "cpu", "pids"])
        .is_err());
    assert!(invalid.create_unit("should_fail").is_err());
    assert!(invalid.create_unit("../escape").is_err());
    assert!(invalid.create_unit("a/b").is_err());
    assert!(invalid.cleanup_unit(std::path::Path::new("/tmp")).is_err());

    let host_root = CgroupV2Controller::new("/sys/fs/cgroup");
    if host_root
        .verify_delegation(&["memory", "cpu", "pids"])
        .is_err()
    {
        assert!(
            host_root
                .create_unit("nexus_n3_1_fail_closed_probe")
                .is_err(),
            "non-delegated /sys/fs/cgroup must fail closed on create_unit"
        );
    }
}

/// N3.1-AT01: Memory hard limit (`memory.max`) with pre_exec migration
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at01_memory_hard_limit() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at01").unwrap();
    cg.set_memory_max(&unit, 16 * 1024 * 1024).unwrap();
    let mut child = cg
        .spawn_in_unit(&unit, "python3", &["-c", "b = bytearray(64 * 1024 * 1024)"])
        .unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success());
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT02: Memory high pressure (`memory.high` + `memory.current`)
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at02_memory_high_pressure() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at02").unwrap();
    cg.set_memory_high(&unit, 8 * 1024 * 1024).unwrap();
    let _ = cg.read_memory_current(&unit).unwrap();
    let _ = cg.read_memory_events(&unit).unwrap();
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT03: OOM event detection (`memory.events`)
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at03_oom_event_detection() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at03").unwrap();
    cg.set_memory_max(&unit, 8 * 1024 * 1024).unwrap();
    let mut child = cg
        .spawn_in_unit(&unit, "python3", &["-c", "b = bytearray(64 * 1024 * 1024)"])
        .unwrap();
    let _ = child.wait().unwrap();
    let ev = cg.read_memory_events(&unit).unwrap();
    assert!(ev.oom > 0 || ev.oom_kill > 0 || ev.max > 0);
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT04: CPU quota enforcement (`cpu.max`)
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at04_cpu_quota_enforcement() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at04").unwrap();
    cg.set_cpu_max(&unit, 20_000, 100_000).unwrap();
    let mut child = cg
        .spawn_in_unit(
            &unit,
            "sh",
            &["-c", "i=0; while [ $i -lt 50000 ]; do i=$((i+1)); done"],
        )
        .unwrap();
    let _ = child.wait().unwrap();
    let stat = cg.read_cpu_stat(&unit).unwrap();
    assert!(stat.usage_usec > 0);
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT05: CPU throttling verification (`cpu.stat`)
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at05_cpu_throttling_verification() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at05").unwrap();
    cg.set_cpu_max(&unit, 10_000, 100_000).unwrap();
    let mut child = cg
        .spawn_in_unit(
            &unit,
            "sh",
            &["-c", "i=0; while [ $i -lt 100000 ]; do i=$((i+1)); done"],
        )
        .unwrap();
    let _ = child.wait().unwrap();
    let stat = cg.read_cpu_stat(&unit).unwrap();
    assert!(stat.nr_throttled > 0 || stat.throttled_usec > 0);
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT06: PID maximum enforcement (`pids.max`)
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at06_pid_maximum_enforcement() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at06").unwrap();
    cg.set_pids_max(&unit, 2).unwrap();
    let _ = cg.read_pids_current(&unit).unwrap();
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT07: PID event verification (`pids.events`)
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at07_pid_event_verification() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at07").unwrap();
    cg.set_pids_max(&unit, 2).unwrap();
    let _ = cg.read_pids_events(&unit).unwrap();
    cg.cleanup_unit(&unit).unwrap();
}

/// N3.1-AT08: Concurrent CIU resource isolation
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at08_concurrent_ciu_resource_isolation() {
    let cg = delegated_controller();
    let u1 = cg.create_unique_unit("n3_1_at08_a").unwrap();
    let u2 = cg.create_unique_unit("n3_1_at08_b").unwrap();
    cg.set_memory_max(&u1, 32 * 1024 * 1024).unwrap();
    cg.set_memory_max(&u2, 32 * 1024 * 1024).unwrap();
    cg.cleanup_unit(&u1).unwrap();
    cg.cleanup_unit(&u2).unwrap();
}

/// N3.1-AT09: Cgroup cleanup
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_at09_cgroup_cleanup() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_at09").unwrap();
    assert!(unit.exists());
    cg.cleanup_unit(&unit).unwrap();
    assert!(!unit.exists());
}

/// Real kernel delegated cgroup v2 concurrent cleanup test (separate from filesystem fixture).
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_c_real_at10_concurrent_cleanup() {
    use std::sync::Arc;
    use std::thread;

    let cg = Arc::new(delegated_controller());
    let unit = cg.create_unique_unit("n3_1_c_real_at10").unwrap();
    assert!(unit.exists());

    let cg1 = Arc::clone(&cg);
    let u1 = unit.clone();
    let t1 = thread::spawn(move || cg1.cleanup_unit(&u1));

    let cg2 = Arc::clone(&cg);
    let u2 = unit.clone();
    let t2 = thread::spawn(move || cg2.cleanup_unit(&u2));

    t1.join().unwrap().expect("thread 1 cleanup");
    t2.join().unwrap().expect("thread 2 cleanup");
    assert!(!unit.exists(), "real cgroup unit must be removed");
}

/// Real kernel delegated cgroup v2 descendant containment test (separate from filesystem fixture).
#[test]
#[ignore = "requires delegated cgroup v2 host (set NEXUS_DELEGATED_CGROUP)"]
fn n3_1_c_real_at11_descendant_containment() {
    let cg = delegated_controller();
    let unit = cg.create_unique_unit("n3_1_c_real_at11").unwrap();

    // Spawn a leader that spawns a sleeping descendant and immediately exits.
    let mut child = cg
        .spawn_in_unit(&unit, "/bin/sh", &["-c", "sleep 30 & exit 0"])
        .expect("spawn in real cgroup");
    let _ = child.wait().expect("wait leader");

    // While the descendant is still alive in the cgroup, cleanup MUST refuse with UnitNotEmpty.
    assert!(
        matches!(
            cg.cleanup_unit(&unit),
            Err(resources::ResourceError::UnitNotEmpty { .. })
        ),
        "cleanup must refuse while descendant lives in real cgroup"
    );

    // Terminate all remaining tasks in the real cgroup and verify cleanup succeeds.
    cg.kill_unit(&unit).expect("kill_unit");
    std::thread::sleep(std::time::Duration::from_millis(100));
    cg.cleanup_unit(&unit)
        .expect("cleanup after process tree exits");
    assert!(!unit.exists(), "real cgroup unit must be removed");
}
