//! Rootless-first Linux process isolation runner (`unshare`, `rlimit`, `no_new_privs`, `seccomp-BPF`).

#![cfg(target_os = "linux")]

use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum IsolationError {
    #[error("failed to spawn isolated process: {0}")]
    Spawn(#[from] io::Error),
}

pub type Result<T> = std::result::Result<T, IsolationError>;

#[derive(Debug, Clone)]
pub struct IsolationResult {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, Default)]
pub struct NamespaceOptions {
    pub user_rootless: bool,
    pub pid: bool,
    pub net: bool,
    pub uts: bool,
    pub ipc: bool,
    pub mount: bool,
}

/// Execute `cmd` inside new Linux namespaces using `unshare` (rootless-first via `-Ur`).
pub fn run_in_namespaces(
    ns: &NamespaceOptions,
    cmd: &str,
    args: &[&str],
) -> Result<IsolationResult> {
    let mut command = Command::new("unshare");
    if ns.user_rootless {
        command.arg("-Ur");
    }
    if ns.pid {
        command.arg("-p").arg("-f");
    }
    if ns.net {
        command.arg("-n");
    }
    if ns.uts {
        command.arg("-u");
    }
    if ns.ipc {
        command.arg("-i");
    }
    if ns.mount {
        command.arg("-m");
    }
    command.arg(cmd).args(args);

    let out = command.output()?;
    use std::os::unix::process::ExitStatusExt;
    Ok(IsolationResult {
        exit_code: out.status.code(),
        signal: out.status.signal(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    })
}

#[derive(Debug, Clone, Default)]
pub struct ProcessLimits {
    pub memory_as_bytes: Option<u64>,
    pub cpu_seconds: Option<u64>,
    pub fsize_bytes: Option<u64>,
    pub no_new_privs: bool,
    pub deny_syscall_nr: Option<u32>,
}

/// Execute `cmd` with kernel `setrlimit`, `PR_SET_NO_NEW_PRIVS`, and optional `seccomp-BPF`
/// applied inside the child process before `exec`.
pub fn run_with_limits(
    limits: &ProcessLimits,
    cmd: &str,
    args: &[&str],
) -> Result<IsolationResult> {
    let lim = limits.clone();
    let mut command = Command::new(cmd);
    command.args(args);

    unsafe {
        command.pre_exec(move || {
            if let Some(bytes) = lim.memory_as_bytes {
                kernel::set_rlimit(libc::RLIMIT_AS, bytes, bytes)
                    .map_err(|e| io::Error::other(e.to_string()))?;
            }
            if let Some(secs) = lim.cpu_seconds {
                kernel::set_rlimit(libc::RLIMIT_CPU, secs, secs)
                    .map_err(|e| io::Error::other(e.to_string()))?;
            }
            if let Some(bytes) = lim.fsize_bytes {
                kernel::set_rlimit(libc::RLIMIT_FSIZE, bytes, bytes)
                    .map_err(|e| io::Error::other(e.to_string()))?;
            }
            if lim.no_new_privs {
                kernel::set_no_new_privileges().map_err(|e| io::Error::other(e.to_string()))?;
            }
            if let Some(nr) = lim.deny_syscall_nr {
                kernel::install_seccomp_deny_syscall(nr)
                    .map_err(|e| io::Error::other(e.to_string()))?;
            }
            Ok(())
        });
    }

    let out = command.output()?;
    use std::os::unix::process::ExitStatusExt;
    Ok(IsolationResult {
        exit_code: out.status.code(),
        signal: out.status.signal(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    })
}
