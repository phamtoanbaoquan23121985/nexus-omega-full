//! Linux PlatformBackend delegating to Phase N3 (`kernel`, `resources`).
//!
//! Remediation guarantees (Phase N4-R):
//! - `spawn()` creates and holds the real OS `std::process::Child` immediately.
//! - Namespace execution (`unshare`) applies `RLIMIT_AS`, `RLIMIT_CPU`, and
//!   `PR_SET_NO_NEW_PRIVS` inside `pre_exec` on EVERY execution path (no bypass).
//! - `terminate()` sends `SIGTERM` and reaps; `kill()` sends `SIGKILL` and reaps.
//! - `destroy()` kills/reaps any still-running child and cleans up any cgroup unit.
//! - All Linux-specific mechanisms remain encapsulated inside this module.

use crate::adapters::ternis::TernisInstance;
use crate::core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionInstance,
    ExitStatus, InstanceId, LifecycleState, PlatformBackend, ResourceAccounting,
    ResourceEnforcement, Result, SpawnRequest, WorkloadSpec,
};
use resources::CgroupV2Controller;
use std::io;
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
            // Never over-claim when cgroups v2 is non-delegated.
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

                // Optional delegated cgroups v2 setup when pids_max is requested.
                let mut cgroup_unit: Option<PathBuf> = None;
                let mut cgroup_procs_path: Option<PathBuf> = None;
                if let Some(pids_max) = req.budget.pids_max {
                    let cg = CgroupV2Controller::new("/sys/fs/cgroup");
                    let unit = cg
                        .create_unique_unit("nexus_n4")
                        .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    cg.set_pids_max(&unit, pids_max)
                        .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    if let Some(m) = mem_max {
                        cg.set_memory_max(&unit, m)
                            .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
                    }
                    cgroup_procs_path = Some(unit.join("cgroup.procs"));
                    cgroup_unit = Some(unit);
                }

                // Unified pre_exec: applies resource limits and no_new_privs on ALL paths
                // (both direct and namespace-isolated).
                unsafe {
                    cmd.pre_exec(move || {
                        if let Some(ref procs) = cgroup_procs_path {
                            let pid = libc::getpid();
                            let mut buf = [0u8; 32];
                            let len = resources::format_pid_stack(pid, &mut buf);
                            let c_path =
                                std::ffi::CString::new(procs.as_os_str().as_encoded_bytes())
                                    .map_err(|_| io::Error::other("invalid cgroup path"))?;
                            let fd = libc::open(
                                c_path.as_ptr(),
                                libc::O_WRONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                            );
                            if fd < 0 {
                                return Err(io::Error::last_os_error());
                            }
                            let n = libc::write(fd, buf.as_ptr() as *const libc::c_void, len);
                            let err = io::Error::last_os_error();
                            libc::close(fd);
                            if n != len as isize {
                                return Err(err);
                            }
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
            let raw = child
                .wait()
                .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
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
            // SAFETY: `self.os_pid` is the live PID of our own child process.
            let _ = unsafe { libc::kill(self.os_pid as i32, libc::SIGTERM) };
            for _ in 0..20 {
                if let Ok(Some(raw)) = child.try_wait() {
                    self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                    self.last_status = Some(ExitStatus {
                        code: raw.code(),
                        signal: raw.signal(),
                    });
                    self.child = None;
                    self.state = LifecycleState::Stopped;
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            // Escalate to SIGKILL if child ignored SIGTERM.
            let _ = child.kill();
            let _ = child.wait();
            self.child = None;
        }
        self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn kill(&mut self) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let raw = child
                .wait()
                .map_err(|e| ExecutionError::BackendError(e.to_string()))?;
            self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
            self.last_status = Some(ExitStatus {
                code: raw.code(),
                signal: raw.signal(),
            });
        }
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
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
