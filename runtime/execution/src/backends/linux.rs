//! Linux PlatformBackend delegating to Phase N3 (`kernel`, `resources`).
//!
//! Phase N4-R3 guarantees:
//! - Cgroup unit is created whenever ANY cgroup-backed budget (`hard_memory_max_bytes`,
//!   `cpu_quota_us`+`cpu_period_us`, `pids_max`) is requested.
//! - `cgroup.procs` is pre-opened BEFORE `fork()` and written via async-signal-safe
//!   `resources::write_pid_to_fd` (zero heap allocation, no `CString`, no `open` in `pre_exec`).
//! - Process runs in its own session/process group (`setsid()`) so `terminate()` / `kill()`
//!   signal and verify the entire process tree (`-pgid`) plus `cgroup.kill` when available.
//! - Child handle is retained until a successful reap or explicit `ECHILD`; `EINTR` is retried.
//! - All termination and wait errors are propagated (distinguishing `ESRCH`, `ECHILD`, `EINTR`).

use crate::adapters::ternis::TernisInstance;
use crate::core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionInstance,
    ExitStatus, InstanceId, LifecycleState, PlatformBackend, ResourceAccounting,
    ResourceEnforcement, Result, SpawnRequest, WorkloadSpec,
};
use resources::CgroupV2Controller;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct LinuxBackend;

impl LinuxBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LinuxBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformBackend for LinuxBackend {
    fn name(&self) -> &'static str {
        "linux"
    }

    fn capabilities(&self) -> BackendCapabilities {
        let probed = kernel::probe_kernel_features();
        let pid_limit_desc = if probed.cgroup_v2_writable {
            CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "delegated cgroups v2 writable",
            )
        } else {
            CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                true,
                "non-delegated cgroups v2 (read-only on current host)",
            )
        };

        let seccomp_desc = if probed.seccomp_supported {
            // Honest report (N4.5 L6): allowlist profile is installed in spawn
            // pre-exec when policy requires it; profile completeness for
            // arbitrary workloads is not yet verified, hence BestEffort.
            CapabilityDescriptor::new(
                ResourceEnforcement::BestEffort,
                false,
                "seccomp allowlist installed in pre-exec when require_syscall_filter; profile coverage BLOCKED (no Linux run yet)",
            )
        } else {
            CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "seccomp not reported in /proc/self/status",
            )
        };

        BackendCapabilities {
            backend_name: format!("linux-{}", probed.kernel_release),
            pid_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "rootless user+PID namespace via unshare -Urpf",
            ),
            net_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "rootless network namespace via unshare -Urn",
            ),
            fs_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "no mount/UTS/IPC namespace or Landlock enforcement in spawn path yet (N4.5 L2)",
            ),
            syscall_filter: seccomp_desc,
            memory_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "RLIMIT_AS applied via pre_exec on all paths",
            ),
            cpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "RLIMIT_CPU applied via pre_exec (distinct from cgroup cpu.max)",
            ),
            pid_limit: pid_limit_desc.clone(),
            resource_controller: pid_limit_desc,
            gpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                true,
                "GPU execution locked until Phase N4+ hardware validation",
            ),
            identity_restriction: CapabilityDescriptor::new(
                ResourceEnforcement::BestEffort,
                false,
                "rootless user namespace when requested; no Windows-style restricted token",
            ),
        }
    }

    fn validate(&self, req: &SpawnRequest) -> Result<()> {
        let caps = self.capabilities();
        validate_policy(&caps, &req.policy, &req.budget)
    }

    fn spawn(&self, req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>> {
        self.validate(&req)?;
        let id = InstanceId(req.id);
        match req.workload {
            WorkloadSpec::Native {
                executable,
                args,
                pid_namespace,
                net_namespace,
                no_new_privs,
                cwd,
                env,
            } => {
                let mut cmd = if pid_namespace || net_namespace {
                    let mut c = Command::new("unshare");
                    c.arg("-Ur");
                    if pid_namespace {
                        c.arg("-p").arg("-f");
                    }
                    if net_namespace {
                        c.arg("-n");
                    }
                    c.arg("--").arg(&executable).args(&args);
                    c
                } else {
                    let mut c = Command::new(&executable);
                    c.args(&args);
                    c
                };
                cmd.env_clear()
                    .env(
                        "PATH",
                        "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                    )
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Some(dir) = &cwd {
                    cmd.current_dir(dir);
                }
                for entry in &env {
                    if let Some((k, v)) = entry.split_once('=') {
                        if !k.is_empty() {
                            cmd.env(k, v);
                        }
                    }
                }

                let mem_max = req.budget.memory_max_bytes;
                let cpu_secs = req.budget.cpu_time_seconds;
                let require_seccomp = req.policy.require_syscall_filter;
                // N4.5 L6: minimal allowlist profile for shell-like workloads.
                // Everything absent (incl. mkdir) gets EPERM. Other arches
                // receive an empty list -> UnsupportedArch -> fail-closed.
                #[cfg(target_arch = "x86_64")]
                const SECCOMP_ALLOWED: &[u32] = &[
                    0, 1, 2, 3, 5, 8, 9, 11, 12, 16, 17, 19, 20, 22, 24, 33, 39, 56, 57, 59, 60,
                    61, 72, 79, 158, 202, 218, 228, 231, 273, 302, 318, 334,
                ];
                #[cfg(not(target_arch = "x86_64"))]
                const SECCOMP_ALLOWED: &[u32] = &[];

                // Create a delegated cgroup unit whenever ANY cgroup-backed budget is requested.
                let needs_cgroup = req.budget.hard_memory_max_bytes.is_some()
                    || req.budget.cpu_quota_us.is_some()
                    || req.budget.pids_max.is_some();

                let mut cgroup_unit: Option<PathBuf> = None;
                let mut preopened_procs = None;
                if needs_cgroup {
                    let cg = CgroupV2Controller::new("/sys/fs/cgroup");
                    let unit = cg
                        .create_unique_unit("nexus_n4")
                        .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    let setup_res = (|| -> Result<_> {
                        if let Some(m) = req.budget.hard_memory_max_bytes {
                            cg.set_memory_max(&unit, m)
                                .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                        }
                        if let (Some(q), Some(p)) =
                            (req.budget.cpu_quota_us, req.budget.cpu_period_us)
                        {
                            cg.set_cpu_max(&unit, q, p)
                                .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                        }
                        if let Some(pm) = req.budget.pids_max {
                            cg.set_pids_max(&unit, pm)
                                .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                        }
                        cg.open_procs_fd(&unit)
                            .map_err(|e| ExecutionError::BackendError(e.to_string()))
                    })();
                    match setup_res {
                        Ok(procs_fd) => {
                            preopened_procs = Some(procs_fd);
                            cgroup_unit = Some(unit);
                        }
                        Err(e) => {
                            let _ = cg.cleanup_unit(&unit);
                            return Err(e);
                        }
                    }
                }

                let procs_raw_fd = preopened_procs.as_ref().map(|fd| fd.as_raw_fd());

                // SAFETY: Every operation inside `pre_exec` is async-signal-safe:
                // `setsid`, `write_pid_to_fd` (stack-only), `setrlimit`, and `prctl`.
                // Zero heap allocation, zero `CString`, zero `open()` calls after `fork()`.
                unsafe {
                    cmd.pre_exec(move || {
                        if libc::setsid() < 0 {
                            return Err(io::Error::last_os_error());
                        }
                        if let Some(fd) = procs_raw_fd {
                            resources::write_pid_to_fd(fd)?;
                        }
                        if let Some(bytes) = mem_max {
                            kernel::set_rlimit(libc::RLIMIT_AS, bytes, bytes)
                                .map_err(|e| io::Error::other(e.to_string()))?;
                        }
                        if let Some(secs) = cpu_secs {
                            kernel::set_rlimit(libc::RLIMIT_CPU, secs, secs)
                                .map_err(|e| io::Error::other(e.to_string()))?;
                        }
                        if no_new_privs {
                            kernel::set_no_new_privileges()
                                .map_err(|e| io::Error::other(e.to_string()))?;
                        }
                        if require_seccomp {
                            // L6 fixed: install allowlist profile (also sets
                            // no_new_privs). Failure aborts spawn — fail-closed.
                            kernel::install_seccomp_allowlist(SECCOMP_ALLOWED)
                                .map_err(|e| io::Error::other(e.to_string()))?;
                        }
                        Ok(())
                    });
                }

                let started_at = Instant::now();
                let child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => {
                        drop(preopened_procs);
                        if let Some(ref unit) = cgroup_unit {
                            let cg = CgroupV2Controller::new("/sys/fs/cgroup");
                            let _ = cg.cleanup_unit(unit);
                        }
                        return Err(ExecutionError::BackendError(e.to_string()));
                    }
                };
                let os_pid = child.id();
                drop(preopened_procs);

                Ok(Box::new(LinuxNativeInstance {
                    id,
                    state: LifecycleState::Running,
                    child: Some(child),
                    os_pid,
                    started_at,
                    cgroup_unit,
                    accounting: ResourceAccounting::default(),
                    last_status: None,
                }))
            }
            WorkloadSpec::TernisScalar {
                ciu,
                model_bytes,
                num_groups,
                activations,
                scale,
            } => Ok(Box::new(TernisInstance::new(
                id,
                ciu,
                model_bytes,
                num_groups,
                activations,
                scale,
            ))),
        }
    }
}

/// Signal an entire process group (`-pgid`). Treats `ESRCH` as already exited;
/// propagates all other errors.
fn signal_process_group(pgid: i32, sig: i32) -> Result<()> {
    // SAFETY: `pgid` is our own child's session/process group ID (> 0).
    let rc = unsafe { libc::kill(-pgid, sig) };
    if rc == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::ESRCH) {
        return Ok(());
    }
    Err(ExecutionError::BackendError(format!(
        "kill(-{pgid}, {sig}) failed: {err}"
    )))
}

/// Check whether any process in process group `pgid` is still alive (`kill(-pgid, 0)`).
/// Returns `Ok(false)` on `ESRCH`, `Ok(true)` on `0` or `EPERM`, and propagates other errors.
fn process_group_alive(pgid: i32) -> Result<bool> {
    // SAFETY: `pgid` is our own child's session/process group ID (> 0); signal 0 only probes.
    let rc = unsafe { libc::kill(-pgid, 0) };
    if rc == 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::ESRCH) => Ok(false),
        Some(libc::EPERM) => Ok(true),
        _ => Err(ExecutionError::BackendError(format!(
            "kill(-{pgid}, 0) failed: {err}"
        ))),
    }
}

/// Check whether a delegated cgroup unit has zero remaining tasks in `cgroup.procs`.
fn cgroup_unit_empty(unit: &std::path::Path) -> Result<bool> {
    let procs_path = unit.join("cgroup.procs");
    let content = std::fs::read_to_string(&procs_path).map_err(|e| {
        ExecutionError::BackendError(format!("read {} failed: {e}", procs_path.display()))
    })?;
    Ok(content.trim().is_empty())
}

struct LinuxNativeInstance {
    id: InstanceId,
    state: LifecycleState,
    child: Option<Child>,
    os_pid: u32,
    started_at: Instant,
    cgroup_unit: Option<PathBuf>,
    accounting: ResourceAccounting,
    last_status: Option<ExitStatus>,
}

impl LinuxNativeInstance {
    /// Wait for the direct child process while preserving `self.child` on unexpected OS errors.
    /// Retries on `EINTR` and only drops `self.child` after a successful reap or explicit `ECHILD`.
    fn reap_child(&mut self) -> Result<ExitStatus> {
        let Some(ref mut child) = self.child else {
            return Ok(self.last_status.unwrap_or(ExitStatus {
                code: Some(0),
                signal: None,
            }));
        };

        loop {
            match child.wait() {
                Ok(raw) => {
                    self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                    let status = ExitStatus {
                        code: raw.code(),
                        signal: raw.signal(),
                    };
                    self.last_status = Some(status);
                    self.child = None;
                    self.state = if status.code == Some(0) {
                        LifecycleState::Stopped
                    } else {
                        LifecycleState::Failed
                    };
                    return Ok(status);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }
                Err(e) if e.raw_os_error() == Some(libc::ECHILD) => {
                    self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                    let status = self.last_status.unwrap_or(ExitStatus {
                        code: None,
                        signal: None,
                    });
                    self.last_status = Some(status);
                    self.child = None;
                    self.state = LifecycleState::Stopped;
                    return Ok(status);
                }
                Err(e) => {
                    // Retain `self.child` so subsequent wait/kill/destroy calls can retry.
                    self.state = LifecycleState::Failed;
                    return Err(ExecutionError::BackendError(format!("wait() failed: {e}")));
                }
            }
        }
    }

    fn workload_alive(&self) -> Result<bool> {
        if process_group_alive(self.os_pid as i32)? {
            return Ok(true);
        }
        if let Some(ref unit) = self.cgroup_unit {
            if !cgroup_unit_empty(unit)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn escalate_kill_all(&mut self) -> Result<()> {
        signal_process_group(self.os_pid as i32, libc::SIGKILL)?;
        if let Some(ref unit) = self.cgroup_unit {
            let cg = CgroupV2Controller::new("/sys/fs/cgroup");
            cg.kill_unit(unit)
                .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
        }
        Ok(())
    }

    fn wait_for_tree_exit(&self, timeout: Duration) -> Result<bool> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if !self.workload_alive()? {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(!self.workload_alive()?)
    }
}

impl ExecutionInstance for LinuxNativeInstance {
    fn id(&self) -> &InstanceId {
        &self.id
    }

    fn state(&self) -> LifecycleState {
        self.state
    }

    fn wait(&mut self) -> Result<ExitStatus> {
        self.reap_child()
    }

    fn terminate(&mut self) -> Result<()> {
        if self.state == LifecycleState::Destroyed {
            return Ok(());
        }
        if self.child.is_none() && !self.workload_alive()? {
            self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
            self.state = LifecycleState::Stopped;
            return Ok(());
        }

        // Send SIGTERM to the entire process group first.
        signal_process_group(self.os_pid as i32, libc::SIGTERM)?;

        let deadline = Instant::now() + Duration::from_millis(500);
        let mut leader_status = self.last_status;
        while Instant::now() < deadline {
            if let Some(ref mut child) = self.child {
                match child.try_wait() {
                    Ok(Some(raw)) => {
                        let status = ExitStatus {
                            code: raw.code(),
                            signal: raw.signal(),
                        };
                        self.last_status = Some(status);
                        leader_status = Some(status);
                        self.child = None;
                    }
                    Ok(None) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) if e.raw_os_error() == Some(libc::ECHILD) => {
                        self.child = None;
                    }
                    Err(e) => {
                        self.state = LifecycleState::Failed;
                        return Err(ExecutionError::BackendError(format!(
                            "try_wait() failed: {e}"
                        )));
                    }
                }
            }

            // Only mark Stopped once both the direct child AND all descendants/cgroup tasks exit.
            if self.child.is_none() && !self.workload_alive()? {
                self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                self.last_status = leader_status;
                self.state = LifecycleState::Stopped;
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        // Grace period expired with leader or descendants still alive: escalate to SIGKILL.
        self.escalate_kill_all()?;
        if self.child.is_some() {
            let _ = self.reap_child()?;
        }
        if !self.wait_for_tree_exit(Duration::from_millis(500))? {
            self.state = LifecycleState::Failed;
            return Err(ExecutionError::BackendError(
                "descendant processes survived SIGKILL escalation".into(),
            ));
        }
        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn kill(&mut self) -> Result<()> {
        if self.state == LifecycleState::Destroyed {
            return Ok(());
        }
        if self.child.is_some() || self.workload_alive()? {
            self.escalate_kill_all()?;
            if self.child.is_some() {
                self.reap_child()?;
            }
            if !self.wait_for_tree_exit(Duration::from_millis(500))? {
                self.state = LifecycleState::Failed;
                return Err(ExecutionError::BackendError(
                    "descendant processes survived SIGKILL".into(),
                ));
            }
        }
        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        if self.state == LifecycleState::Destroyed {
            return Ok(());
        }
        if self.child.is_some() || self.workload_alive()? {
            if let Err(e) = self.kill() {
                self.state = LifecycleState::Failed;
                return Err(e);
            }
        }
        if let Some(ref unit) = self.cgroup_unit {
            let cg = CgroupV2Controller::new("/sys/fs/cgroup");
            if let Err(e) = cg.cleanup_unit(unit) {
                self.state = LifecycleState::Failed;
                return Err(ExecutionError::CleanupFailed(e.to_string()));
            }
            self.cgroup_unit = None;
        }
        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
        self.state = LifecycleState::Destroyed;
        Ok(())
    }
}
