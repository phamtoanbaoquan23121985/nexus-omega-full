# HELLGATE Security Model (Phase N5-B)

HELLGATE is the fail-closed runtime security enforcement boundary for NEXUS Ω.

## Core Invariants
1. **Fail-Closed:** If a requested security or resource capability is `Unsupported`, `validate_policy()` rejects the request before spawning.
2. **No Silent Downgrade:** Security tiers (`Strict`, `Standard`, `ComputeSubstrate`) and resource budgets are never weakened automatically.
3. **Kernel Truth:** `CapabilityDescriptor` reports actual host capabilities probed from the kernel (`probe_kernel_features()`), never assumed defaults.
4. **Fork Safety:** Every `pre_exec` operation is async-signal-safe (pre-opened `cgroup.procs` FD, stack-only `write_pid_to_fd`, `setsid`, `setrlimit`, `prctl`).
5. **Tree Containment:** `terminate()` / `kill()` verify process-group and cgroup emptiness before transitioning to `Stopped` or `Destroyed`.

## Enforced Controls on Environment A (Linux 6.18.65, unprivileged)
- **Rootless Namespaces (`unshare -Urpf` / `unshare -Urn`):** Verified.
- **`PR_SET_NO_NEW_PRIVS`:** Verified.
- **`seccomp-BPF`:** Verified.
- **`RLIMIT_AS` / `RLIMIT_CPU`:** Verified.
- **Delegated cgroups v2 (`memory.max`, `cpu.max`, `pids.max`, `cgroup.kill`):** **NOT VERIFIED** on Env A (read-only `/sys/fs/cgroup`); fail-closed behavior is verified.
- **Landlock / Read-only Rootfs:** Planned (N5-D).
