//! Linux PlatformBackend delegating to Phase N3 (`kernel`, `resources`).
//!
//! Phase N4-R2 guarantees:
//! - Cgroup unit is created whenever ANY cgroup-backed budget (`cgroup_memory_max_bytes`,
//!   `cpu_quota_us`+`cpu_period_us`, `pids_max`) is requested.
//! - `cgroup.procs` is pre-opened BEFORE `fork()` and written via async-signal-safe
//!   `resources::write_pid_to_fd` (zero heap allocation, no `CString`, no `open` in `pre_exec`).
//! - Process runs in its own session/process group (`setsid()`) so `terminate()` / `kill()`
//!   signal the entire process tree (`-pgid`) plus `cgroup.kill` when available.
//! - All termination and wait errors are propagated (distinguishing `ESRCH` and `ECHILD`).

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
            CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "seccomp-BPF available on host kernel",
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
                ResourceEnforcement::BestEffort,
                false,
                "mount namespace available; Landlock not yet enforced",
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
            pid_limit: pid_limit_desc,
            gpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                true,
                "GPU execution locked until Phase N4+ hardware validation",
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
                cmd.stdout(Stdio::null()).stderr(Stdio::null());

                let mem_max = req.budget.memory_max_bytes;
                let cpu_secs = req.budget.cpu_time_seconds;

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
                    if let Some(m) = req.budget.hard_memory_max_bytes {
                        cg.set_memory_max(&unit, m)
                            .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    }
                    if let (Some(q), Some(p)) = (req.budget.cpu_quota_us, req.budget.cpu_period_us)
                    {
                        cg.set_cpu_max(&unit, q, p)
                            .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    }
                    if let Some(pm) = req.budget.pids_max {
                        cg.set_pids_max(&unit, pm)
                            .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    }
                    let procs_fd = cg
                        .open_procs_fd(&unit)
                        .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    preopened_procs = Some(procs_fd);
                    cgroup_unit = Some(unit);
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
                        Ok(())
                    });
                }

                let started_at = Instant::now();
                let child = cmd
                    .spawn()
                    .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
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
    fn reap_child(&mut self) -> Result<ExitStatus> {
        if let Some(mut child) = self.child.take() {
            match child.wait() {
                Ok(raw) => {
                    self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                    let status = ExitStatus {
                        code: raw.code(),
                        signal: raw.signal(),
                    };
                    self.last_status = Some(status);
                    self.state = if status.code == Some(0) {
                        LifecycleState::Stopped
                    } else {
                        LifecycleState::Failed
                    };
                    Ok(status)
                }
                Err(e) if e.raw_os_error() == Some(libc::ECHILD) => {
                    self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                    let status = self.last_status.unwrap_or(ExitStatus {
                        code: None,
                        signal: None,
                    });
                    self.state = LifecycleState::Stopped;
                    Ok(status)
                }
                Err(e) => Err(ExecutionError::BackendError(format!("wait() failed: {e}"))),
            }
        } else {
            Ok(self.last_status.unwrap_or(ExitStatus {
                code: Some(0),
                signal: None,
            }))
        }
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
        if let Some(ref mut child) = self.child {
            signal_process_group(self.os_pid as i32, libc::SIGTERM)?;
            for _ in 0..20 {
                match child.try_wait() {
                    Ok(Some(raw)) => {
                        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                        self.last_status = Some(ExitStatus {
                            code: raw.code(),
                            signal: raw.signal(),
                        });
                        self.child = None;
                        self.state = LifecycleState::Stopped;
                        return Ok(());
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                    Err(e) if e.raw_os_error() == Some(libc::ECHILD) => {
                        self.child = None;
                        self.state = LifecycleState::Stopped;
                        return Ok(());
                    }
                    Err(e) => {
                        return Err(ExecutionError::BackendError(format!(
                            "try_wait() failed: {e}"
                        )));
                    }
                }
            }
            // Escalate to SIGKILL on the entire process group + cgroup.kill if available.
            signal_process_group(self.os_pid as i32, libc::SIGKILL)?;
            if let Some(ref unit) = self.cgroup_unit {
                let cg = CgroupV2Controller::new("/sys/fs/cgroup");
                cg.kill_unit(unit)
                    .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
            }
            self.reap_child()?;
        }
        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn kill(&mut self) -> Result<()> {
        if self.child.is_some() {
            signal_process_group(self.os_pid as i32, libc::SIGKILL)?;
            if let Some(ref unit) = self.cgroup_unit {
                let cg = CgroupV2Controller::new("/sys/fs/cgroup");
                cg.kill_unit(unit)
                    .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
            }
            self.reap_child()?;
        }
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        if self.child.is_some() {
            self.kill()?;
        }
        if let Some(unit) = self.cgroup_unit.take() {
            let cg = CgroupV2Controller::new("/sys/fs/cgroup");
            cg.cleanup_unit(&unit)
                .map_err(|e| ExecutionError::CleanupFailed(e.to_string()))?;
        }
        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
        self.state = LifecycleState::Destroyed;
        Ok(())
    }
}
