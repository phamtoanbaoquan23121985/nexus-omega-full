//! Fail-closed Linux cgroups v2 resource controller.
//!
//! Never touches parent cgroups outside `base_path`, and never silently falls back
//! to `RLIMIT_*` when delegation is unavailable.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ResourceError {
    #[error("cgroups v2 unavailable or not writable at {path}: {reason}")]
    CgroupUnavailable { path: String, reason: String },

    #[error("required cgroups v2 controller '{controller}' missing at {path}")]
    ControllerMissing { controller: String, path: String },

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

    /// Verify that `base_path` is a writable delegated cgroups v2 subtree containing
    /// all `required_controllers`. Never modifies parent cgroups.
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

        let raw = fs::read_to_string(&controllers_path).map_err(|e| ResourceError::Io {
            path: controllers_path.display().to_string(),
            source: e,
        })?;
        let available_controllers: Vec<String> =
            raw.split_whitespace().map(|s| s.to_string()).collect();

        for &req in required_controllers {
            if !available_controllers.iter().any(|c| c == req) {
                return Err(ResourceError::ControllerMissing {
                    controller: req.into(),
                    path: controllers_path.display().to_string(),
                });
            }
        }

        Ok(DelegationInfo {
            base_path: self.base_path.clone(),
            available_controllers,
            writable,
        })
    }

    /// Create a cgroup unit directory; fails closed if `base_path` is not writable.
    pub fn create_unit(&self, name: &str) -> Result<PathBuf> {
        let unit = self.base_path.join(name);
        fs::create_dir(&unit).map_err(|e| ResourceError::CgroupUnavailable {
            path: unit.display().to_string(),
            reason: e.to_string(),
        })?;
        Ok(unit)
    }

    pub fn set_memory_max(&self, unit: &Path, bytes: u64) -> Result<()> {
        write_file(&unit.join("memory.max"), &bytes.to_string())
    }

    pub fn set_memory_high(&self, unit: &Path, bytes: u64) -> Result<()> {
        write_file(&unit.join("memory.high"), &bytes.to_string())
    }

    pub fn read_memory_current(&self, unit: &Path) -> Result<u64> {
        read_u64(&unit.join("memory.current"))
    }

    pub fn read_memory_events(&self, unit: &Path) -> Result<MemoryEvents> {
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
        write_file(&unit.join("cpu.max"), &format!("{quota_us} {period_us}"))
    }

    pub fn read_cpu_stat(&self, unit: &Path) -> Result<CpuStat> {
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
        write_file(&unit.join("pids.max"), &limit.to_string())
    }

    pub fn read_pids_current(&self, unit: &Path) -> Result<u64> {
        read_u64(&unit.join("pids.current"))
    }

    pub fn read_pids_events(&self, unit: &Path) -> Result<PidsEvents> {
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
        write_file(&unit.join("cgroup.procs"), &pid.to_string())
    }

    pub fn cleanup_unit(&self, unit: &Path) -> Result<()> {
        if unit.exists() {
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
