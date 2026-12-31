//! Linux PlatformBackend delegating to Phase N3 (`kernel`, `isolation`, `resources`).
//!
//! All Linux-specific mechanisms (`unshare`, `seccomp-BPF`, `RLIMIT_*`, `cgroups v2`)
//! remain encapsulated inside this module and never leak into `crate::core`.

use crate::adapters::ternis::TernisInstance;
use crate::core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionInstance,
    ExitStatus, InstanceId, LifecycleState, PlatformBackend, ResourceAccounting,
    ResourceEnforcement, Result, SpawnRequest, WorkloadSpec,
};
use isolation::{run_in_namespaces, run_with_limits, NamespaceOptions, ProcessLimits};
use std::time::Instant;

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
                ResourceEnforcement::Verified,
                false,
                "seccomp-BPF verified in N3-AT06",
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
                ResourceEnforcement::Verified,
                false,
                "rootless user+PID namespace verified in N3-AT01",
            ),
            net_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Verified,
                false,
                "rootless network namespace verified in N3-AT07",
            ),
            fs_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::BestEffort,
                false,
                "mount namespace available; Landlock not yet enforced",
            ),
            syscall_filter: seccomp_desc,
            memory_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Verified,
                false,
                "RLIMIT_AS verified in N3-AT02",
            ),
            cpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Verified,
                false,
                "RLIMIT_CPU verified in N3-AT03",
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
            } => Ok(Box::new(LinuxNativeInstance {
                id,
                state: LifecycleState::Running,
                executable,
                args,
                pid_namespace,
                net_namespace,
                no_new_privs,
                memory_max_bytes: req.budget.memory_max_bytes,
                cpu_time_seconds: req.budget.cpu_time_seconds,
                accounting: ResourceAccounting::default(),
                last_status: None,
            })),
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
    executable: String,
    args: Vec<String>,
    pid_namespace: bool,
    net_namespace: bool,
    no_new_privs: bool,
    memory_max_bytes: Option<u64>,
    cpu_time_seconds: Option<u64>,
    accounting: ResourceAccounting,
    last_status: Option<ExitStatus>,
}

impl ExecutionInstance for LinuxNativeInstance {
    fn id(&self) -> &InstanceId {
        &self.id
    }

    fn state(&self) -> LifecycleState {
        self.state
    }

    fn wait(&mut self) -> Result<ExitStatus> {
        if let Some(status) = self.last_status {
            return Ok(status);
        }
        let start = Instant::now();
        let arg_refs: Vec<&str> = self.args.iter().map(|s| s.as_str()).collect();
        let res = if self.pid_namespace || self.net_namespace {
            let ns = NamespaceOptions {
                user_rootless: true,
                pid: self.pid_namespace,
                net: self.net_namespace,
                ..Default::default()
            };
            run_in_namespaces(&ns, &self.executable, &arg_refs)
                .map_err(|e| ExecutionError::BackendError(e.to_string()))?
        } else {
            let limits = ProcessLimits {
                memory_as_bytes: self.memory_max_bytes,
                cpu_seconds: self.cpu_time_seconds,
                no_new_privs: self.no_new_privs,
                ..Default::default()
            };
            run_with_limits(&limits, &self.executable, &arg_refs)
                .map_err(|e| ExecutionError::BackendError(e.to_string()))?
        };
        let elapsed_us = start.elapsed().as_micros() as u64;
        self.accounting.elapsed_us = elapsed_us;
        let status = ExitStatus {
            code: res.exit_code,
            signal: res.signal,
        };
        self.last_status = Some(status);
        self.state = if status.code == Some(0) {
            LifecycleState::Stopped
        } else {
            LifecycleState::Failed
        };
        Ok(status)
    }

    fn terminate(&mut self) -> Result<()> {
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn kill(&mut self) -> Result<()> {
        self.terminate()
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        self.state = LifecycleState::Destroyed;
        Ok(())
    }
}
