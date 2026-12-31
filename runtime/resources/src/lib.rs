//! Fail-closed Linux cgroups v2 resource controller.
//!
//! Guarantees:
//! - Never modifies parent cgroups outside `base_path`.
//! - Never silently falls back to `RLIMIT_*` when delegation is unavailable.
//! - Verifies both `cgroup.controllers` and `cgroup.subtree_control` activation.
//! - Rejects unit names containing `/` or `..` (ownership boundary check).
//! - Migrates child processes into their cgroup inside `pre_exec` (before workload `exec`).
//! - Refuses to remove a cgroup unit that still has live PIDs in `cgroup.procs`.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static UNIT_SEQ: AtomicU64 = AtomicU64::new(0);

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

    #[error("invalid cgroup unit name '{name}' (must not contain '/' or '..')")]
    InvalidUnitName { name: String },

    #[error("cgroup unit {path} is outside delegated base {base}")]
    OutsideDelegatedBase { path: String, base: String },

    #[error("refusing to cleanup cgroup unit {path}: still has live PIDs")]
    UnitNotEmpty { path: String },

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

    /// Create a cgroup unit directory with a validated name; fails closed if not writable.
    pub fn create_unit(&self, name: &str) -> Result<PathBuf> {
        if name.is_empty() || name.contains('/') || name.contains("..") {
            return Err(ResourceError::InvalidUnitName {
                name: name.to_string(),
            });
        }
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

    /// Spawn `cmd` so that it migrates itself into `unit/cgroup.procs` in `pre_exec`
    /// *before* the workload binary executes.
    pub fn spawn_in_unit(&self, unit: &Path, cmd: &str, args: &[&str]) -> Result<Child> {
        self.ensure_owned_unit(unit)?;
        let procs_path = unit.join("cgroup.procs");
        let mut command = Command::new(cmd);
        command.args(args);
        unsafe {
            command.pre_exec(move || {
                let pid = libc::getpid();
                fs::write(&procs_path, pid.to_string())
            });
        }
        command.spawn().map_err(|e| ResourceError::Io {
            path: unit.join("cgroup.procs").display().to_string(),
            source: e,
        })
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

    /// Safely remove `unit` only after verifying ownership and that `cgroup.procs` is empty.
    pub fn cleanup_unit(&self, unit: &Path) -> Result<()> {
        self.ensure_owned_unit(unit)?;
        if unit.exists() {
            let procs_path = unit.join("cgroup.procs");
            if procs_path.exists() {
                let procs = read_file(&procs_path)?;
                if !procs.trim().is_empty() {
                    return Err(ResourceError::UnitNotEmpty {
                        path: unit.display().to_string(),
                    });
                }
            }
            fs::remove_dir(unit).map_err(|e| ResourceError::Io {
                path: unit.display().to_string(),
                source: e,
            })?;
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
