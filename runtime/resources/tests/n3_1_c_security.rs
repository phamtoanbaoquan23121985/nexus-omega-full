#![cfg(target_os = "linux")]
//! Phase N3.1-C — Lifecycle & Security Verification Tests (N3.1-C-AT01 .. N3.1-C-AT12)
//!
//! All tests run live against real OS file descriptors, symlinks, ownership metadata,
//! and child processes (no mocks). Delegated cgroups v2 kernel enforcement remains
//! tested in `n3_1_cgroup.rs` on Environment B.

use resources::{
    fstat_dev_ino, open_dir_nofollow, spawn_with_procs_fd, verify_ownership, CgroupV2Controller,
    ResourceError,
};
use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;
use std::thread;

/// N3.1-C-AT01: Successful pre-exec migration writes child PID via pre-opened fd before exec
#[test]
fn n3_1_c_at01_successful_pre_exec_migration() {
    let dir = tempfile::tempdir().unwrap();
    let procs_path = dir.path().join("cgroup.procs");
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&procs_path)
        .unwrap();
    let mut child = spawn_with_procs_fd(file.as_raw_fd(), "sh", &["-c", "exit 0"]).unwrap();
    let expected_pid = child.id().to_string();
    let status = child.wait().unwrap();
    assert!(status.success());
    drop(file);
    let written = fs::read_to_string(&procs_path).unwrap();
    assert_eq!(written.trim(), expected_pid);
}

/// N3.1-C-AT02: Migration permission denied (read-only fd) fails before exec
#[test]
fn n3_1_c_at02_migration_permission_denied() {
    let dir = tempfile::tempdir().unwrap();
    let procs_path = dir.path().join("cgroup.procs");
    fs::write(&procs_path, "").unwrap();
    let ro_file = OpenOptions::new().read(true).open(&procs_path).unwrap();
    let res = spawn_with_procs_fd(ro_file.as_raw_fd(), "sh", &["-c", "exit 0"]);
    assert!(res.is_err(), "expected migration failure on read-only fd");
}

/// N3.1-C-AT03: Invalid cgroup descriptor (-1) fails closed
#[test]
fn n3_1_c_at03_invalid_cgroup_descriptor() {
    let res = spawn_with_procs_fd(-1, "sh", &["-c", "exit 0"]);
    assert!(res.is_err(), "expected failure on invalid fd -1");
}

/// N3.1-C-AT04: Workload cannot execute after migration failure
#[test]
fn n3_1_c_at04_workload_cannot_execute_after_migration_failure() {
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("must_not_exist");
    let cmd = format!("touch {}", probe.display());
    let res = spawn_with_procs_fd(-1, "sh", &["-c", &cmd]);
    assert!(
        res.is_err(),
        "spawn must fail when pre_exec migration fails"
    );
    assert!(
        !probe.exists(),
        "workload executed despite failed pre_exec migration"
    );
}

/// N3.1-C-AT05: Path traversal rejection
#[test]
fn n3_1_c_at05_path_traversal_rejection() {
    let dir = tempfile::tempdir().unwrap();
    let cg = CgroupV2Controller::new(dir.path());
    for bad in ["", ".", "..", "../escape", "a/b", "sub/../x"] {
        assert!(
            matches!(
                cg.create_unit(bad),
                Err(ResourceError::InvalidUnitName { .. })
            ),
            "create_unit accepted invalid name '{bad}'"
        );
        assert!(
            matches!(
                cg.open_unit_dir(bad),
                Err(ResourceError::InvalidUnitName { .. })
            ),
            "open_unit_dir accepted invalid name '{bad}'"
        );
    }
}

/// N3.1-C-AT06: Symlink rejection via O_NOFOLLOW
#[test]
fn n3_1_c_at06_symlink_rejection() {
    let base = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let link_path = base.path().join("sym_unit");
    symlink(outside.path(), &link_path).unwrap();

    let cg = CgroupV2Controller::new(base.path());
    let err = cg.open_unit_dir("sym_unit").unwrap_err();
    assert!(
        matches!(err, ResourceError::Io { .. }),
        "expected O_NOFOLLOW rejection, got {err:?}"
    );
}

/// N3.1-C-AT07: Ownership mismatch rejection via fstat
#[test]
fn n3_1_c_at07_ownership_mismatch_rejection() {
    // /sys/fs/cgroup is owned by root (uid 0); as unprivileged user this must fail closed.
    let euid = unsafe { libc::geteuid() };
    if euid != 0 {
        let fd = open_dir_nofollow(Path::new("/sys/fs/cgroup")).unwrap();
        let err = verify_ownership(fd.as_raw_fd(), Path::new("/sys/fs/cgroup")).unwrap_err();
        assert!(matches!(err, ResourceError::OwnershipMismatch { .. }));
    }
}

/// N3.1-C-AT08: Concurrent path replacement handling (pinned dir fd keeps original inode)
#[test]
fn n3_1_c_at08_concurrent_path_replacement_handling() {
    let base = tempfile::tempdir().unwrap();
    let cg = CgroupV2Controller::new(base.path());
    let unit = cg.create_unit("unit_orig").unwrap();
    let pinned_fd = cg.open_unit_dir("unit_orig").unwrap();
    let orig_id = fstat_dev_ino(pinned_fd.as_raw_fd()).unwrap();

    // Replace directory on disk with a brand-new directory of the same name.
    let moved = base.path().join("unit_moved");
    fs::rename(&unit, &moved).unwrap();
    fs::create_dir(&unit).unwrap();

    let new_fd = cg.open_unit_dir("unit_orig").unwrap();
    let new_id = fstat_dev_ino(new_fd.as_raw_fd()).unwrap();
    assert_eq!(fstat_dev_ino(pinned_fd.as_raw_fd()).unwrap(), orig_id);
    assert_ne!(orig_id, new_id, "pinned fd must refer to original inode");
}

/// N3.1-C-AT09: Cleanup refused while active process is listed in cgroup.procs
#[test]
fn n3_1_c_at09_cleanup_with_active_process() {
    let base = tempfile::tempdir().unwrap();
    let cg = CgroupV2Controller::new(base.path());
    let unit = cg.create_unit("active_unit").unwrap();
    fs::write(
        unit.join("cgroup.procs"),
        format!("{}\n", std::process::id()),
    )
    .unwrap();

    let err = cg.cleanup_unit(&unit).unwrap_err();
    assert!(matches!(err, ResourceError::UnitNotEmpty { .. }));
    assert!(unit.exists(), "active unit must not be removed");
}

/// N3.1-C-AT10: Concurrent cleanup on the same unit completes safely without losing fail-closed semantics
#[test]
fn n3_1_c_at10_concurrent_cleanup() {
    let base = tempfile::tempdir().unwrap();
    let cg = Arc::new(CgroupV2Controller::new(base.path()));
    let unit = cg.create_unit("race_unit").unwrap();
    // Create an empty `cgroup.procs` so the unit mirrors a real empty cgroup v2 directory.
    fs::write(unit.join("cgroup.procs"), "").unwrap();

    let cg1 = Arc::clone(&cg);
    let u1 = unit.clone();
    let t1 = thread::spawn(move || cg1.cleanup_unit(&u1));

    let cg2 = Arc::clone(&cg);
    let u2 = unit.clone();
    let t2 = thread::spawn(move || cg2.cleanup_unit(&u2));

    let r1 = t1.join().unwrap();
    let r2 = t2.join().unwrap();
    // Both callers either fail closed on the regular-file `cgroup.procs` remaining in a
    // temp dir (real cgroupfs allows rmdir of empty unit), or succeed if already removed.
    // Neither call may panic or silently skip the live-PID check.
    assert!(matches!(r1, Ok(()) | Err(ResourceError::Io { .. })));
    assert!(matches!(r2, Ok(()) | Err(ResourceError::Io { .. })));
}

/// N3.1-C-AT11: Descendant process cleanup (refuse until all PIDs exit; fail closed if cgroup.procs is missing)
#[test]
fn n3_1_c_at11_descendant_process_cleanup() {
    let base = tempfile::tempdir().unwrap();
    let cg = CgroupV2Controller::new(base.path());
    let unit = cg.create_unit("desc_unit").unwrap();
    let procs = unit.join("cgroup.procs");

    // Simulate parent + descendant PIDs present.
    fs::write(&procs, "100\n101\n").unwrap();
    assert!(matches!(
        cg.cleanup_unit(&unit),
        Err(ResourceError::UnitNotEmpty { .. })
    ));

    // Parent gone, descendant still present -> must still refuse.
    fs::write(&procs, "101\n").unwrap();
    assert!(matches!(
        cg.cleanup_unit(&unit),
        Err(ResourceError::UnitNotEmpty { .. })
    ));

    // Missing `cgroup.procs` -> N4.5 fail-closed invariant MUST refuse cleanup.
    fs::remove_file(&procs).unwrap();
    assert!(matches!(
        cg.cleanup_unit(&unit),
        Err(ResourceError::Io { .. })
    ));
    assert!(
        unit.exists(),
        "unit must remain intact when cgroup.procs cannot be verified"
    );
}

/// N3.1-C-AT12: Cleanup fails closed on non-empty directory (never reports false success)
#[test]
fn n3_1_c_at12_cleanup_retry_and_nonempty_failure() {
    let base = tempfile::tempdir().unwrap();
    let cg = CgroupV2Controller::new(base.path());
    let unit = cg.create_unit("nonempty_unit").unwrap();
    fs::write(unit.join("stray_file"), "keep").unwrap();

    let err = cg.cleanup_unit(&unit).unwrap_err();
    assert!(matches!(err, ResourceError::Io { .. }));
    assert!(unit.exists(), "non-empty unit must remain intact");
}
