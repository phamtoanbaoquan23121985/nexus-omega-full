//! Fail-closed Linux cgroups v2 resource controller.
//!
//! Security & Lifecycle guarantees (Phase N3.1-C):
//! - Never modifies parent cgroups outside `base_path`.
//! - Never silently falls back to `RLIMIT_*` when delegation is unavailable.
//! - Verifies both `cgroup.controllers` and `cgroup.subtree_control` activation.
//! - Rejects unit names containing `/`, `..`, `.`, or `\0`.
//! - Uses `openat` + `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC` + `fstat` to mitigate
//!   symlink attacks and path-based TOCTOU races.
//! - Pre-opens `cgroup.procs` before `fork()` and performs only async-signal-safe
//!   operations (`libc::getpid()`, stack formatting, `libc::write()` loop) inside `pre_exec`.
//! - Uses `unlinkat(AT_REMOVEDIR)` with `EBUSY` retries and refuses to remove a unit
//!   that still has live PIDs in `cgroup.procs` (never uses recursive deletion).

#![cfg(target_os = "linux")]

use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use thiserror::Error;

static UNIT_SEQ: AtomicU64 = AtomicU64::new(0);
const CLEANUP_EBUSY_RETRIES: usize = 3;
const CLEANUP_RETRY_DELAY: Duration = Duration::from_millis(10);

#[derive(Error, Debug)]
pub enum ResourceError {
    #[error("cgroups v2 unavailable or not writable at {path}: {reason}")]
    CgroupUnavailable { path: String, reason: String },

    #[error("required cgroups v2 controller '{controller}' missing at {path}")]
    ControllerMissing { controller: String, path: String },

    #[error(
        "required cgroups v2 controller '{controller}' not activated in subtree_control at {path}"
    )]
    ControllerNotActivated { controller: String, path: String },

    #[error(
        "invalid cgroup unit name '{name}' (must not be empty, '.', '..', or contain '/' or NUL)"
    )]
    InvalidUnitName { name: String },

    #[error("cgroup unit {path} is outside delegated base {base}")]
    OutsideDelegatedBase { path: String, base: String },

    #[error("cgroup ownership mismatch at {path}: expected uid {expected_uid}, got {actual_uid}")]
    OwnershipMismatch {
        path: String,
        expected_uid: u32,
        actual_uid: u32,
    },

    #[error("refusing to cleanup cgroup unit {path}: still has live PIDs")]
    UnitNotEmpty { path: String },

    #[error("cgroup unit {path} is busy (EBUSY after retries)")]
    UnitBusy { path: String },

    #[error("I/O error on cgroup file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },

    #[error("failed to parse cgroup counter in {path}: {reason}")]
    ParseError { path: String, reason: String },
}

pub type Result<T> = std::result::Result<T, ResourceError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelegationInfo {
    pub base_path: PathBuf,
    pub available_controllers: Vec<String>,
    pub activated_controllers: Vec<String>,
    pub writable: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryEvents {
    pub low: u64,
    pub high: u64,
    pub max: u64,
    pub oom: u64,
    pub oom_kill: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuStat {
    pub usage_usec: u64,
    pub nr_periods: u64,
    pub nr_throttled: u64,
    pub throttled_usec: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PidsEvents {
    pub max: u64,
}

/// Format a positive PID into a stack buffer with trailing newline (async-signal-safe).
pub fn format_pid_stack(mut pid: i32, buf: &mut [u8; 32]) -> usize {
    let mut rev = [0u8; 31];
    let mut n = 0usize;
    if pid == 0 {
        rev[0] = b'0';
        n = 1;
    } else {
        while pid > 0 && n < rev.len() {
            rev[n] = b'0' + (pid % 10) as u8;
            pid /= 10;
            n += 1;
        }
    }
    for i in 0..n {
        buf[i] = rev[n - 1 - i];
    }
    buf[n] = b'\n';
    n + 1
}

/// Async-signal-safe loop around `libc::write` handling `EINTR` and short writes.
fn write_all_raw(fd: RawFd, data: &[u8]) -> io::Result<()> {
    let mut offset = 0usize;
    while offset < data.len() {
        // SAFETY: `fd` is passed by the caller and `data[offset..]` is a valid readable slice.
        let n = unsafe {
            libc::write(
                fd,
                data[offset..].as_ptr() as *const libc::c_void,
                data.len() - offset,
            )
        };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "zero-byte write to cgroup.procs",
            ));
        }
        offset += n as usize;
    }
    Ok(())
}

/// Async-signal-safe helper that writes the current process PID into a pre-opened
/// `cgroup.procs` file descriptor. Performs zero heap allocation and no locking.
pub fn write_pid_to_fd(procs_fd: RawFd) -> io::Result<()> {
    // SAFETY: `getpid()` is async-signal-safe.
    let pid = unsafe { libc::getpid() };
    let mut buf = [0u8; 32];
    let len = format_pid_stack(pid, &mut buf);
    write_all_raw(procs_fd, &buf[..len])
}

/// Spawn `cmd` with a pre-opened `cgroup.procs` descriptor.
///
/// Inside `CommandExt::pre_exec`, only async-signal-safe operations are executed:
/// `libc::getpid()`, pure stack integer formatting, and `libc::write()`.
/// Any failure aborts the child before `exec` so the workload cannot run uncontained.
pub fn spawn_with_procs_fd(procs_fd: RawFd, cmd: &str, args: &[&str]) -> Result<Child> {
    let mut command = Command::new(cmd);
    command.args(args);
    // SAFETY: `write_pid_to_fd` executes only async-signal-safe operations.
    unsafe {
        command.pre_exec(move || write_pid_to_fd(procs_fd));
    }
    command.spawn().map_err(|e| ResourceError::Io {
        path: format!("fd:{procs_fd}"),
        source: e,
    })
}

/// Open a directory with `O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`.
pub fn open_dir_nofollow(path: &Path) -> Result<OwnedFd> {
    let c_path =
        CString::new(path.as_os_str().as_bytes()).map_err(|_| ResourceError::InvalidUnitName {
            name: path.display().to_string(),
        })?;
    // SAFETY: `c_path` is a valid NUL-terminated string.
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(ResourceError::Io {
            path: path.display().to_string(),
            source: io::Error::last_os_error(),
        });
    }
    // SAFETY: `fd` is a newly opened, valid file descriptor owned exclusively by us.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Return the owning UID of an open file descriptor via `fstat`.
pub fn fstat_uid(fd: RawFd) -> Result<u32> {
    // SAFETY: `libc::stat` is zero-initializable POD passed to `libc::fstat`.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fd` is a valid open descriptor and `stat` is a valid mutable pointer.
    let rc = unsafe { libc::fstat(fd, &mut stat) };
    if rc != 0 {
        return Err(ResourceError::Io {
            path: format!("fd:{fd}"),
            source: io::Error::last_os_error(),
        });
    }
    Ok(stat.st_uid)
}

/// Verify that an open directory descriptor is owned by the current effective UID.
pub fn verify_ownership(fd: RawFd, path: &Path) -> Result<()> {
    let actual_uid = fstat_uid(fd)?;
    // SAFETY: `geteuid()` is always safe to call.
    let expected_uid = unsafe { libc::geteuid() };
    if actual_uid != expected_uid {
        return Err(ResourceError::OwnershipMismatch {
            path: path.display().to_string(),
            expected_uid,
            actual_uid,
        });
    }
    Ok(())
}

/// Return the `(st_dev, st_ino)` identity of an open file descriptor via `fstat`.
pub fn fstat_dev_ino(fd: RawFd) -> Result<(u64, u64)> {
    // SAFETY: `libc::stat` is zero-initializable POD passed to `libc::fstat`.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fd` is a valid open descriptor and `stat` is a valid mutable pointer.
    let rc = unsafe { libc::fstat(fd, &mut stat) };
    if rc != 0 {
        return Err(ResourceError::Io {
            path: format!("fd:{fd}"),
            source: io::Error::last_os_error(),
        });
    }
    Ok((stat.st_dev, stat.st_ino))
}

fn validate_unit_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains("..")
        || name.contains('\0')
    {
        return Err(ResourceError::InvalidUnitName {
            name: name.to_string(),
        });
    }
    Ok(())
}

fn openat_dir_nofollow(dir_fd: RawFd, name: &str, display_path: &Path) -> Result<OwnedFd> {
    validate_unit_name(name)?;
    let c_name = CString::new(name).map_err(|_| ResourceError::InvalidUnitName {
        name: name.to_string(),
    })?;
    // SAFETY: `dir_fd` is an open directory fd and `c_name` is a valid NUL-terminated name.
    let fd = unsafe {
        libc::openat(
            dir_fd,
            c_name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(ResourceError::Io {
            path: display_path.display().to_string(),
            source: io::Error::last_os_error(),
        });
    }
    // SAFETY: `fd` is newly opened and exclusively owned by us.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn openat_file_nofollow(
    dir_fd: RawFd,
    filename: &str,
    flags: libc::c_int,
    display_path: &Path,
) -> Result<OwnedFd> {
    let c_name = CString::new(filename).map_err(|_| ResourceError::InvalidUnitName {
        name: filename.to_string(),
    })?;
    // SAFETY: `dir_fd` is an open directory fd and `c_name` is a valid NUL-terminated filename.
    let fd = unsafe {
        libc::openat(
            dir_fd,
            c_name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(ResourceError::Io {
            path: display_path.display().to_string(),
            source: io::Error::last_os_error(),
        });
    }
    // SAFETY: `fd` is newly opened and exclusively owned by us.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Fail-closed cgroups v2 controller rooted at a delegated `base_path`.
pub struct CgroupV2Controller {
    base_path: PathBuf,
}

impl CgroupV2Controller {
    pub fn new(base_path: impl Into<PathBuf>) -> Self {
        Self {
            base_path: base_path.into(),
        }
    }

    pub fn base_path(&self) -> &Path {
        &self.base_path
    }

    /// Verify that `base_path` is a writable delegated cgroups v2 subtree where
    /// all `required_controllers` are both available (`cgroup.controllers`) and
    /// activated (`cgroup.subtree_control`). Never modifies parent cgroups.
    pub fn verify_delegation(&self, required_controllers: &[&str]) -> Result<DelegationInfo> {
        let controllers_path = self.base_path.join("cgroup.controllers");
        if !controllers_path.exists() {
            return Err(ResourceError::CgroupUnavailable {
                path: self.base_path.display().to_string(),
                reason: "cgroup.controllers not found".into(),
            });
        }

        let writable = is_writable(&self.base_path);
        if !writable {
            return Err(ResourceError::CgroupUnavailable {
                path: self.base_path.display().to_string(),
                reason: "cgroup subtree is not writable by current user (delegation required)"
                    .into(),
            });
        }

        let available_controllers: Vec<String> = read_file(&controllers_path)?
            .split_whitespace()
            .map(|s| s.to_string())
            .collect();

        for &req in required_controllers {
            if !available_controllers.iter().any(|c| c == req) {
                return Err(ResourceError::ControllerMissing {
                    controller: req.into(),
                    path: controllers_path.display().to_string(),
                });
            }
        }

        let subtree_path = self.base_path.join("cgroup.subtree_control");
        let activated_controllers: Vec<String> = if subtree_path.exists() {
            read_file(&subtree_path)?
                .split_whitespace()
                .map(|s| s.to_string())
                .collect()
        } else {
            Vec::new()
        };

        for &req in required_controllers {
            if !activated_controllers.iter().any(|c| c == req) {
                return Err(ResourceError::ControllerNotActivated {
                    controller: req.into(),
                    path: subtree_path.display().to_string(),
                });
            }
        }

        Ok(DelegationInfo {
            base_path: self.base_path.clone(),
            available_controllers,
            activated_controllers,
            writable,
        })
    }

    fn ensure_owned_unit(&self, unit: &Path) -> Result<()> {
        if unit.parent() != Some(self.base_path.as_path()) {
            return Err(ResourceError::OutsideDelegatedBase {
                path: unit.display().to_string(),
                base: self.base_path.display().to_string(),
            });
        }
        Ok(())
    }

    /// Open a unit directory safely via `openat(O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)`
    /// and verify ownership via `fstat`.
    pub fn open_unit_dir(&self, name: &str) -> Result<OwnedFd> {
        validate_unit_name(name)?;
        let base_fd = open_dir_nofollow(&self.base_path)?;
        let display = self.base_path.join(name);
        let unit_fd = openat_dir_nofollow(base_fd.as_raw_fd(), name, &display)?;
        verify_ownership(unit_fd.as_raw_fd(), &display)?;
        Ok(unit_fd)
    }

    /// Create a cgroup unit directory with a validated name; fails closed if not writable.
    pub fn create_unit(&self, name: &str) -> Result<PathBuf> {
        validate_unit_name(name)?;
        let unit = self.base_path.join(name);
        fs::create_dir(&unit).map_err(|e| ResourceError::CgroupUnavailable {
            path: unit.display().to_string(),
            reason: e.to_string(),
        })?;
        Ok(unit)
    }

    /// Create a collision-free cgroup unit directory safe for concurrent CIUs.
    pub fn create_unique_unit(&self, prefix: &str) -> Result<PathBuf> {
        let seq = UNIT_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        self.create_unit(&format!("{prefix}_{pid}_{seq}"))
    }

    /// Pre-open `unit/cgroup.procs` with `O_WRONLY | O_NOFOLLOW | O_CLOEXEC`
    /// after validating unit ownership.
    pub fn open_procs_fd(&self, unit: &Path) -> Result<OwnedFd> {
        self.ensure_owned_unit(unit)?;
        let name = unit.file_name().and_then(|s| s.to_str()).ok_or_else(|| {
            ResourceError::InvalidUnitName {
                name: unit.display().to_string(),
            }
        })?;
        let unit_fd = self.open_unit_dir(name)?;
        let procs_path = unit.join("cgroup.procs");
        openat_file_nofollow(
            unit_fd.as_raw_fd(),
            "cgroup.procs",
            libc::O_WRONLY,
            &procs_path,
        )
    }

    /// Trigger `cgroup.kill` to terminate all processes in `unit`.
    /// N4.5: missing `cgroup.kill` is an error, never a silent Ok — callers
    /// must not believe containment escalation happened when it did not.
    pub fn kill_unit(&self, unit: &Path) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        let kill_path = unit.join("cgroup.kill");
        if !kill_path.exists() {
            return Err(ResourceError::CgroupUnavailable {
                path: kill_path.display().to_string(),
                reason:
                    "cgroup.kill not present on this kernel; containment escalation unavailable"
                        .into(),
            });
        }
        write_file(&kill_path, "1")
    }

    /// Pre-open `unit/cgroup.procs` before `fork()` and spawn `cmd` using an
    /// async-signal-safe `pre_exec` migration.
    pub fn spawn_in_unit(&self, unit: &Path, cmd: &str, args: &[&str]) -> Result<Child> {
        let procs_fd = self.open_procs_fd(unit)?;
        let child = spawn_with_procs_fd(procs_fd.as_raw_fd(), cmd, args)?;
        drop(procs_fd);
        Ok(child)
    }

    pub fn set_memory_max(&self, unit: &Path, bytes: u64) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        write_file(&unit.join("memory.max"), &bytes.to_string())
    }

    pub fn set_memory_high(&self, unit: &Path, bytes: u64) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        write_file(&unit.join("memory.high"), &bytes.to_string())
    }

    pub fn read_memory_current(&self, unit: &Path) -> Result<u64> {
        self.ensure_owned_unit(unit)?;
        read_u64(&unit.join("memory.current"))
    }

    pub fn read_memory_events(&self, unit: &Path) -> Result<MemoryEvents> {
        self.ensure_owned_unit(unit)?;
        let path = unit.join("memory.events");
        let text = read_file(&path)?;
        let mut ev = MemoryEvents::default();
        for (key, val) in parse_kv_u64(&path, &text)? {
            match key {
                "low" => ev.low = val,
                "high" => ev.high = val,
                "max" => ev.max = val,
                "oom" => ev.oom = val,
                "oom_kill" => ev.oom_kill = val,
                _ => {}
            }
        }
        Ok(ev)
    }

    pub fn set_cpu_max(&self, unit: &Path, quota_us: u64, period_us: u64) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        write_file(&unit.join("cpu.max"), &format!("{quota_us} {period_us}"))
    }

    pub fn read_cpu_stat(&self, unit: &Path) -> Result<CpuStat> {
        self.ensure_owned_unit(unit)?;
        let path = unit.join("cpu.stat");
        let text = read_file(&path)?;
        let mut stat = CpuStat::default();
        for (key, val) in parse_kv_u64(&path, &text)? {
            match key {
                "usage_usec" => stat.usage_usec = val,
                "nr_periods" => stat.nr_periods = val,
                "nr_throttled" => stat.nr_throttled = val,
                "throttled_usec" => stat.throttled_usec = val,
                _ => {}
            }
        }
        Ok(stat)
    }

    pub fn set_pids_max(&self, unit: &Path, limit: u64) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        write_file(&unit.join("pids.max"), &limit.to_string())
    }

    pub fn read_pids_current(&self, unit: &Path) -> Result<u64> {
        self.ensure_owned_unit(unit)?;
        read_u64(&unit.join("pids.current"))
    }

    pub fn read_pids_events(&self, unit: &Path) -> Result<PidsEvents> {
        self.ensure_owned_unit(unit)?;
        let path = unit.join("pids.events");
        let text = read_file(&path)?;
        let mut ev = PidsEvents::default();
        for (key, val) in parse_kv_u64(&path, &text)? {
            if key == "max" {
                ev.max = val;
            }
        }
        Ok(ev)
    }

    pub fn attach_pid(&self, unit: &Path, pid: u32) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        write_file(&unit.join("cgroup.procs"), &pid.to_string())
    }

    /// Concurrency-safe cleanup:
    /// - Opens `base_path` and `unit` via `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`.
    /// - Verifies ownership via `fstat`.
    /// - Refuses to remove if `cgroup.procs` is non-empty.
    /// - Removes via `unlinkat(AT_REMOVEDIR)` with bounded `EBUSY` retries.
    /// - Treats `ENOENT` as already cleaned up (safe for concurrent callers).
    pub fn cleanup_unit(&self, unit: &Path) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        let name = unit.file_name().and_then(|s| s.to_str()).ok_or_else(|| {
            ResourceError::InvalidUnitName {
                name: unit.display().to_string(),
            }
        })?;
        validate_unit_name(name)?;

        let base_fd = open_dir_nofollow(&self.base_path)?;
        let unit_fd = match openat_dir_nofollow(base_fd.as_raw_fd(), name, unit) {
            Ok(fd) => fd,
            Err(ResourceError::Io { ref source, .. })
                if source.raw_os_error() == Some(libc::ENOENT) =>
            {
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        verify_ownership(unit_fd.as_raw_fd(), unit)?;

        let procs_path = unit.join("cgroup.procs");
        // N4.5: failing to read cgroup.procs must abort cleanup, never skip
        // the live-PID check and proceed to remove the unit.
        let procs_fd = match openat_file_nofollow(
            unit_fd.as_raw_fd(),
            "cgroup.procs",
            libc::O_RDONLY,
            &procs_path,
        ) {
            Ok(fd) => fd,
            Err(ResourceError::Io { ref source, .. })
                if source.raw_os_error() == Some(libc::ENOENT) =>
            {
                // Concurrent caller may have removed the unit directory between opening
                // `unit_fd` and opening `cgroup.procs`. Re-check the directory by name:
                // if gone, cleanup already succeeded; if still present without
                // `cgroup.procs`, fail closed.
                match openat_dir_nofollow(base_fd.as_raw_fd(), name, unit) {
                    Err(ResourceError::Io { ref source, .. })
                        if source.raw_os_error() == Some(libc::ENOENT) =>
                    {
                        return Ok(());
                    }
                    _ => {
                        return Err(ResourceError::Io {
                            path: procs_path.display().to_string(),
                            source: io::Error::from_raw_os_error(libc::ENOENT),
                        });
                    }
                }
            }
            Err(e) => return Err(e),
        };
        {
            let mut file = File::from(procs_fd);
            let mut contents = String::new();
            file.read_to_string(&mut contents)
                .map_err(|e| ResourceError::Io {
                    path: procs_path.display().to_string(),
                    source: e,
                })?;
            if !contents.trim().is_empty() {
                return Err(ResourceError::UnitNotEmpty {
                    path: unit.display().to_string(),
                });
            }
        }
        drop(unit_fd);

        let c_name = CString::new(name).map_err(|_| ResourceError::InvalidUnitName {
            name: name.to_string(),
        })?;
        for attempt in 0..=CLEANUP_EBUSY_RETRIES {
            // SAFETY: `base_fd` is an open directory fd and `c_name` is a valid NUL-terminated name.
            let rc =
                unsafe { libc::unlinkat(base_fd.as_raw_fd(), c_name.as_ptr(), libc::AT_REMOVEDIR) };
            if rc == 0 {
                return Ok(());
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::ENOENT) => return Ok(()),
                Some(libc::EBUSY) if attempt < CLEANUP_EBUSY_RETRIES => {
                    std::thread::sleep(CLEANUP_RETRY_DELAY);
                }
                Some(libc::EBUSY) => {
                    return Err(ResourceError::UnitBusy {
                        path: unit.display().to_string(),
                    });
                }
                _ => {
                    return Err(ResourceError::Io {
                        path: unit.display().to_string(),
                        source: err,
                    });
                }
            }
        }
        Ok(())
    }
}

fn is_writable(path: &Path) -> bool {
    match CString::new(path.as_os_str().as_bytes()) {
        Ok(c) => unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 },
        Err(_) => false,
    }
}

fn write_file(path: &Path, value: &str) -> Result<()> {
    fs::write(path, value).map_err(|e| ResourceError::Io {
        path: path.display().to_string(),
        source: e,
    })
}

fn read_file(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| ResourceError::Io {
        path: path.display().to_string(),
        source: e,
    })
}

fn read_u64(path: &Path) -> Result<u64> {
    let text = read_file(path)?;
    text.trim()
        .parse::<u64>()
        .map_err(|e| ResourceError::ParseError {
            path: path.display().to_string(),
            reason: e.to_string(),
        })
}

fn parse_kv_u64<'a>(path: &Path, text: &'a str) -> Result<Vec<(&'a str, u64)>> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
            let parsed = v.parse::<u64>().map_err(|e| ResourceError::ParseError {
                path: path.display().to_string(),
                reason: format!("key '{k}': {e}"),
            })?;
            out.push((k, parsed));
        }
    }
    Ok(out)
}
