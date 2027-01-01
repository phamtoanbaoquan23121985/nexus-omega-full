# Explorer A2 Handoff Report — `runtime/execution/` Architecture & Gap Audit

## Core Summary
`runtime/execution/` is a clean, working Phase N4/N4-R2/N4-R3 Rust crate with strict OS-agnostic separation in `src/core/`, a real `LinuxBackend` in `src/backends/linux.rs` delegating to `kernel` and `resources`, and a scalar-only `TernisInstance` adapter in `src/adapters/ternis.rs`. However, compared to `ORIGINAL_REQUEST.md` §§2–7 and 13–15, it is missing the full CIU-first core types (`ExecutionUnit`, `ExecutionIdentity`, `ExecutionManifest`, `ExecutionRequest`, `ExecutionResult`, `ExecutionState`, `ExecutionEvent`, `ExecutionProof`, `CapabilityEvidence`), the Layer 2 UES trait suite (`ExecutionAdapter`, `IsolationBackend`, `ResourceController`, `FilesystemBackend`, `NetworkBackend`, `ProcessSupervisor`, `ComputeBackend`), non-Linux/non-native backends (`OCIBackend`, `WASMBackend`, `WindowsBackend`, `MacOSBackend`), the full 9-state lifecycle, HELLGATE security engine, filesystem/network isolation backends, supervisor/recovery daemon, OBSIDIAN artifact protection, and structured JSON execution proofs.

---

## 1. Observation

### 1.1 All Crates Under `runtime/`
Directory listing of `/home/antigravity/nexus-omega-full/runtime/` returned 10 subdirectories:
- `runtime/accounting/` (`Cargo.toml`, `src/lib.rs`)
- `runtime/ciu-spec/` (`Cargo.toml`, `src/canonical.rs`, `src/error.rs`, `src/identity.rs`, `src/lib.rs`, `src/schema.rs`, `src/validation.rs`)
- `runtime/dream/` (`Cargo.toml`, `src/lib.rs`)
- `runtime/execution/` (detailed below)
- `runtime/filesystem/` (`Cargo.toml`, `src/lib.rs`)
- `runtime/isolation/` (`Cargo.toml`, `src/lib.rs`, `tests/n3_acceptance.rs`)
- `runtime/kernel/`
- `runtime/oci/`
- `runtime/resources/`
- `runtime/ternis-adapter/`

### 1.2 `runtime/execution/Cargo.toml`
- Package name: `execution`
- Dependencies: `ciu-spec`, `ternis-adapter`, `serde`, `thiserror`
- Linux-only dependencies (`[target.'cfg(target_os = "linux")'.dependencies]`): `kernel`, `resources`, `libc`
- Dev dependencies: `serde_json`, `tempfile`, `ternis-codec`, `ternis-spec`

### 1.3 `runtime/execution/src/lib.rs`
Re-exports `adapters`, `backends`, `core`, and flatly re-exports:
`validate_policy`, `BackendCapabilities`, `CapabilityDescriptor`, `ExecutionError`, `ExecutionInstance`, `ExecutionPolicy`, `ExitStatus`, `InstanceId`, `LifecycleManager`, `LifecycleState`, `PlatformBackend`, `ResourceAccounting`, `ResourceBudget`, `ResourceEnforcement`, `Result`, `SecurityTier`, `SpawnRequest`, `WorkloadSpec`.

### 1.4 Core Modules (`runtime/execution/src/core/`)
| File | Key Types / Functions | Lines |
|---|---|---|
| `core/mod.rs` | Re-exports all 7 submodules | 18 |
| `core/backend.rs` | `WorkloadSpec` (`Native`, `TernisScalar`), `SpawnRequest`, `PlatformBackend` trait (`name`, `capabilities`, `validate`, `spawn`) | 39 |
| `core/capability.rs` | `ResourceEnforcement` (`Unsupported`, `BestEffort`, `Enforced`, `Verified`), `CapabilityDescriptor`, `BackendCapabilities` (`backend_name`, `pid_isolation`, `net_isolation`, `fs_isolation`, `syscall_filter`, `memory_limit`, `cpu_limit`, `pid_limit`, `resource_controller`, `gpu_limit`) | 53 |
| `core/error.rs` | `ExecutionError` (`UnsupportedCapability`, `PolicyViolation`, `InvalidTransition`, `CleanupFailed`, `BackendError`, `TernisError`), `Result<T>` | 25 |
| `core/instance.rs` | `InstanceId(String)`, `LifecycleState` (`Created`, `Validated`, `Reserved`, `Running`, `Stopped`, `Failed`, `Recovering`, `Destroyed`), `ExitStatus { code, signal }`, `ExecutionInstance` trait (`id`, `state`, `wait`, `terminate`, `kill`, `accounting`, `destroy`) | 50 |
| `core/lifecycle.rs` | `LifecycleManager` wrapping `Mutex<(LifecycleState, Box<dyn ExecutionInstance>)>` with `id`, `state`, `accounting`, `wait`, idempotent `terminate`, idempotent `destroy` (invariant #6: failure -> `Failed`, never `Destroyed`), `recover` (`Failed -> Recovering -> Stopped`) | 106 |
| `core/policy.rs` | `SecurityTier` (`Strict`, `Standard`, `ComputeSubstrate`), `ExecutionPolicy { tier, require_pid_isolation, require_net_isolation, require_syscall_filter, allow_privileged }`, `validate_policy()` (fail-closed, validates incomplete/zero CPU quota, checks `resource_controller` independently from `pid_limit`, checks `Strict` requires `pid_isolation` + `syscall_filter`) | 96 |
| `core/resource.rs` | `ResourceBudget` (`memory_max_bytes`, `hard_memory_max_bytes`, `cpu_time_seconds`, `cpu_quota_us`, `cpu_period_us`, `pids_max`, `gpu_memory_bytes`), `ResourceAccounting` (`peak_memory_bytes`, `cpu_time_us`, `elapsed_us`) | 29 |

### 1.5 Adapters & Backends
- **`src/adapters/ternis.rs`** (`124 lines`): `TernisInstance` implements `ExecutionInstance` for `WorkloadSpec::TernisScalar`. Calls `ternis_adapter::execute_scalar` inside `wait()`, records `peak_memory_bytes` / `cpu_time_us` / `elapsed_us` from `ExecutionReceipt`, stores `receipt`, and fails closed with `ExecutionError::TernisError` on unsupported SIMD backends (e.g., `avx2`).
- **`src/backends/mod.rs`** (`3 lines`): Only `#[cfg(target_os = "linux")] pub mod linux;`.
- **`src/backends/linux.rs`** (`516 lines`): `LinuxBackend` implements `PlatformBackend`.
  - **Capabilities**: Probes via `kernel::probe_kernel_features()`. Reports `pid_isolation`/`net_isolation` as `Enforced` (via `unshare -Urpf` / `unshare -Urn`), `fs_isolation` as `BestEffort` (Landlock not enforced), `syscall_filter` as `Enforced` or `Unsupported` depending on `/proc/self/status`, `memory_limit` (`RLIMIT_AS`) and `cpu_limit` (`RLIMIT_CPU`) as `Enforced`, `pid_limit` and `resource_controller` as `Enforced` if `cgroup_v2_writable` else `Unsupported`, and `gpu_limit` as `Unsupported`.
  - **Cgroup v2**: Creates unique unit (`nexus_n4`) when any of `hard_memory_max_bytes`, `cpu_quota_us`+`cpu_period_us`, or `pids_max` is set; pre-opens `cgroup.procs` fd before `fork()`.
  - **Fork safety (`pre_exec`, lines 189–209)**: Runs only `libc::setsid()`, `resources::write_pid_to_fd(fd)` (stack-only, zero heap allocation, no `CString`, no `open()`), `kernel::set_rlimit(RLIMIT_AS/RLIMIT_CPU)`, and `kernel::set_no_new_privileges()`.
  - **Process-tree containment & supervision**: Uses `-pgid` signaling (`signal_process_group`, `process_group_alive`) + `cgroup_unit_empty` + `cg.kill_unit(unit)` on escalation. Retains `self.child` on unexpected `wait()` errors; retries `EINTR`; handles `ECHILD`. `terminate()` sends `SIGTERM`, polls 500ms, escalates to `SIGKILL` + `cgroup.kill`, waits 500ms for tree exit. `destroy()` kills if alive, calls `cg.cleanup_unit(unit)`, transitions to `Failed` on error (never `Destroyed`).

### 1.6 Existing Tests in `runtime/execution/tests/`
- **`n4_acceptance.rs`** (`392 lines`, 14 tests `N4-AT01`..`N4-AT14`): Core OS-leakage audit, real capability detection, fail-closed policy, real process spawn, `RLIMIT_AS` under PID namespace, prompt termination, cleanup failure -> `Failed`, recovery, concurrent `destroy()`, idempotent `destroy()`, no orphan processes, capability verification, Native & TERNIS shared contract, unsupported TERNIS `avx2` fail-closed.
- **`n4_r2_hardening.rs`** (`344 lines`, 11 tests `N4-R2-AT01`..`N4-R2-AT11`): FD-based cgroup migration, `pre_exec` no-heap audit, 3 `#[ignore]` cgroup v2 tests (`memory.max`, `cpu.max`, `pids.max`), missing delegation & incomplete/zero CPU quota fail-closed, process-group termination, namespace descendant termination, no orphan verification, cleanup failure propagation, destroy idempotency.
- **`n4_r3_lifecycle.rs`** (`350 lines`, 16 tests `N4-R3-AT01`..`AT07`, `AT11`..`AT20`): Leader exit with surviving descendant, SIGTERM-ignoring descendant escalation, multiple descendants, PID namespace descendant, 1 `#[ignore]` `cgroup.kill` test, no surviving workload after destroy, idempotent terminate/wait/destroy, `resource_controller` independent capability check, `memory_limit`/`cpu_quota`/`pids_max`/`gpu_limit` isolation, `ResourceBudget` JSON round-trip, invalid CPU quota rejection, spec/source consistency.

---

## 2. Logic Chain
1. Because `runtime/execution/src/core/` already enforces a zero-OS-token invariant (verified by `n4_at01_core_os_leakage_audit`), the existing crate provides a sound Layer 1 foundation that can be extended without breaking N4/N4-R2/N4-R3 consumers.
2. However, comparing the current `src/core/` types and `src/backends/linux.rs` against `ORIGINAL_REQUEST.md` §§2–7 and 13–15 reveals systematic gaps:
   - **§2 Layer 1 (Core)**: Missing `ExecutionUnit`, `ExecutionIdentity`, `ExecutionManifest`, `ExecutionRequest`, `ExecutionResult`, `ExecutionState`, `ExecutionEvent`, `ExecutionProof`, `CapabilityEvidence`. `WorkloadSpec` is a 2-variant enum rather than a CIU-first contract.
   - **§2 Layer 2 (UES)**: Only `PlatformBackend` exists; missing `ExecutionAdapter`, `IsolationBackend`, `ResourceController`, `FilesystemBackend`, `NetworkBackend`, `ProcessSupervisor`, `ComputeBackend`.
   - **§2 Layer 3 (Backends)**: Only `LinuxBackend` exists inside `runtime/execution/`; missing `OCIBackend`, `WASMBackend`, `WindowsBackend`, `MacOSBackend` adapters returning real implementations or explicit `Unsupported`.
   - **§3 (Identity)**: Identity lives in `runtime/ciu-spec`, not yet integrated into `runtime/execution`'s `SpawnRequest`/`ExecutionInstance`.
   - **§4 (Linux Backend)**: `LifecycleState` is `Created → Validated → Reserved → Running → Stopped → Failed → Recovering → Destroyed` (8 states) instead of `Created → Validating → Preparing → Starting → Running → Terminating → Stopping → Destroying → Destroyed` (9 states + `Failed`). Does not yet close unintended inherited FDs in `pre_exec`. Does not yet distinguish leader/workload/CIU/backend/cleanup states separately.
   - **§5 (Resource Enforcement)**: Missing `io.max`, `sched_setaffinity`, `RLIMIT_NOFILE`, network bandwidth, and explicit Requested/Configured/Enforced/Observed tracking structs.
   - **§6 (Security / HELLGATE)**: Only `validate_policy()` and `no_new_privs` are wired. No `SecurityPolicyEngine`, `CapabilityEvaluator`, `SyscallPolicy`, `FilesystemPolicy`, `NetworkPolicy`, `PrivilegePolicy`, `ResourcePolicy`, `SecurityEvidence`, `SecurityAuditLog`, Seccomp-BPF filter loading, or Landlock enforcement in `runtime/execution/`.
   - **§7 (Filesystem & Network)**: `fs_isolation` is `BestEffort`; no bind-mount policy, read-only rootfs, writable workspace, path-traversal protection, DNS/egress policy, or network accounting wired into `runtime/execution/`.
   - **§13 (Supervisor & Recovery)**: Only in-process `LifecycleManager::recover()`. No persistent heartbeat, orphan detection, startup reconciliation, cleanup retry loop, or event persistence.
   - **§14 (OBSIDIAN)**: No artifact hashing, signed manifests, provenance, or secret isolation in `runtime/execution/`.
   - **§15 (Execution Proof)**: Only `TernisInstance` produces an `ExecutionReceipt`; `LinuxNativeInstance` produces no structured JSON `ExecutionProof` distinguishing Requested/Supported/Configured/Enforced/Verified/Observed.

---

## 3. Caveats
- This audit focused strictly on `runtime/execution/` (its `Cargo.toml`, `src/`, and `tests/`). Other crates under `runtime/` (`accounting`, `ciu-spec`, `dream`, `filesystem`, `isolation`, `kernel`, `oci`, `resources`, `ternis-adapter`) were only listed, not read line-by-line (handled by parallel explorers).
- No `cargo test` commands were executed in this read-only audit; test pass/ignore status is based on static inspection of the test files.

---

## 4. Conclusion
Preserve all existing N4/N4-R2/N4-R3 behavior and acceptance tests in `runtime/execution/` (`n4_acceptance.rs`, `n4_r2_hardening.rs`, `n4_r3_lifecycle.rs`), especially:
- Zero OS-specific leakage in `src/core/` (`n4_at01`).
- Async-signal-safe `pre_exec` with pre-opened `cgroup.procs` fd (`n4_r2_at01`, `n4_r2_at02`).
- Fail-closed policy & independent `resource_controller` / `memory_limit` / `cpu_limit` / `pid_limit` / `gpu_limit` checks (`n4_at03`, `n4_r2_at06`, `n4_r3_at13`..`at20`).
- Process-group + cgroup descendant termination & escalation (`n4_r2_at07`, `n4_r2_at08`, `n4_r3_at01`..`at06`).
- Security Invariant #6: cleanup failure transitions to `Failed`, never `Destroyed` (`n4_at07`, `n4_r2_at10`).
- Shared `ExecutionInstance` contract for Native & TERNIS-24 Scalar (`n4_at13`, `n4_at14`).

Extend `runtime/execution/` additively to satisfy `ORIGINAL_REQUEST.md` §§2–7 and 13–15.

---

## 5. Verification Method
- Inspect files directly at `/home/antigravity/nexus-omega-full/runtime/execution/`.
- Run `cargo test -p execution` to verify baseline test results (note: 4 tests are `#[ignore]` pending a delegated cgroups v2 host).
- Invalidation condition: any new commit after HEAD modifying `runtime/execution/src/` or `runtime/execution/tests/`.
