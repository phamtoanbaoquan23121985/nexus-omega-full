//! Fail-closed Linux cgroups v2 resource controller.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ResourceError {
    #[error("cgroups v2 unavailable or not writable at {path}: {reason}")]
    CgroupUnavailable { path: String, reason: String },

    #[error("I/O error on cgroup file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
}

pub type Result<T> = std::result::Result<T, ResourceError>;

/// Fail-closed cgroups v2 controller rooted at `base_path` (typically `/sys/fs/cgroup`).
pub struct CgroupV2Controller {
    base_path: PathBuf,
}

impl CgroupV2Controller {
    pub fn new(base_path: impl Into<PathBuf>) -> Self {
        Self {
            base_path: base_path.into(),
        }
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

    pub fn set_cpu_max(&self, unit: &Path, quota_us: u64, period_us: u64) -> Result<()> {
        write_file(&unit.join("cpu.max"), &format!("{quota_us} {period_us}"))
    }

    pub fn set_pids_max(&self, unit: &Path, limit: u64) -> Result<()> {
        write_file(&unit.join("pids.max"), &limit.to_string())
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

fn write_file(path: &Path, value: &str) -> Result<()> {
    fs::write(path, value).map_err(|e| ResourceError::Io {
        path: path.display().to_string(),
        source: e,
    })
}
