# NEXUS Ω — Phase N5-A Threat Model

- **Baseline:** `231ad51` (`main`)
- **Goal:** Measurable blast-radius reduction under explicit, fail-closed security boundaries. (Zero host impact is NOT claimed.)

## Assets & Trust Boundaries
1. **Host Kernel & Filesystem:** Protected by rootless namespaces (`unshare -Ur`), `PR_SET_NO_NEW_PRIVS`, `seccomp-BPF`, and `RLIMIT_*`.
2. **CIU Workload Boundary:** Defined by `ExecutionPolicy`, `ResourceBudget`, and `ExecutionIdentity` (SHA-256 canonical digest).
3. **Delegated Cgroup Subtree:** Preferred containment boundary for CPU/memory/PID limits and `cgroup.kill` (when writable on Env B).
4. **TERNIS-24 Model Artifacts:** Verified by SHA-256 digest and strict Compact/Native decoding (fail-closed on invalid states or non-finite scales).
5. **Control Plane API (`nexusd`):** Exposed HTTP boundary; requires auth/input validation and audit logging.

## Key Threats & Mitigations
| Threat | Current Mitigation | Residual Risk / Status |
| :--- | :--- | :--- |
| **Descendant escapes `SIGTERM` or outlives leader** | `setsid()` + `kill(-pgid, SIGKILL)` + `process_group_alive()` verification | **Medium** — A descendant calling `setsid()` escapes `-pgid` without delegated cgroups v2 (`cgroup.kill`) |
| **Symlink / TOCTOU in cgroup path handling** | Pre-opened `Dir` FD + `openat(..., O_NOFOLLOW)` + `fstat` ownership check | **Low** — Env B concurrent stress tests pending |
| **Unsafe `pre_exec` deadlock after `fork()`** | Pre-open `cgroup.procs` before `fork()`; stack-only `write_pid_to_fd()` | **Low** — Verified by `n3_1_c_at01..04` |
| **Invalid TERNIS-24 encoding / NaN scale** | Strict 24-state validator + finite `f32` check + exact integer accumulator | **Low** — Verified by Gate A+B + X1-AT01..06 |
| **Silent security downgrade** | `validate_policy()` fails closed on `UnsupportedCapability` | **Low** — Verified by N4/N4-R3 acceptance tests |
| **GPU / WASM / Cross-platform false claims** | Explicit `Unsupported` capabilities, fail-closed validation | **Low** — No mock execution allowed |
