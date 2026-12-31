# N4 Universal Execution Specification (Single Source of Truth)

**Status:** LOCKED (Design Baseline for Phase N4)  
**Version:** 0.1  
**Baseline:** Phase N3 (`0d5818c`, `nexus-omega-full-v0.5.zip`, 57/57 tests passing)

---

## 1. Scope & Non-Negotiable Invariants

Phase N4 elevates NEXUS Ω from a Linux-only isolation engine into a cross-platform **Universal Execution Engine** serving as the execution subsystem for Universal OS.

1. **Zero OS Leakage into Universal Core:** No Linux (`libc`, `unshare`, `seccomp`, `cgroups`), Windows (`HANDLE`, Job Objects), or macOS (`sandbox_init`) types or syscalls may appear in the public API of the Universal Core (`runtime/execution`).
2. **Fail-Closed by Default:** If a requested `ExecutionPolicy` or `ResourceBudget` capability is unsupported by the host `PlatformBackend`, execution MUST be refused with an explicit `UnsupportedCapability` error — never silently downgraded.
3. **No Simulated Verification:** Every OS backend MUST be verified on its real target OS. Backends not yet executed on real hardware are explicitly labeled `UNVERIFIED` or `UNSUPPORTED`.
4. **Preserve N3 & X1 Guarantees:** All Phase N3 (`N3-AT01..N3-AT10`) and TERNIS-24 (`X1-AT01..X1-AT08`) acceptance tests MUST remain green with 0 errors and 0 warnings.

---

## 2. Core Components & Trait Boundaries

### 2.1 Universal Process Abstraction
```rust
pub struct ProcessId(pub u64);

pub struct SpawnRequest {
    pub executable: String,
    pub args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub working_dir: String,
    pub budget: ResourceBudget,
    pub policy: ExecutionPolicy,
}

pub struct ExitStatus {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}
```

### 2.2 Platform Backend (`PlatformBackend`)
```rust
pub struct BackendCapabilities {
    pub os: &'static str,
    pub pid_isolation: bool,
    pub net_isolation: bool,
    pub fs_isolation: bool,
    pub syscall_filter: bool,
    pub memory_limit: bool,
    pub cpu_limit: bool,
    pub pid_limit: bool,
    pub cgroup_v2_delegated: bool,
}

pub trait PlatformBackend {
    fn capabilities(&self) -> BackendCapabilities;
    fn validate_policy(&self, policy: &ExecutionPolicy, budget: &ResourceBudget) -> Result<()>;
    fn spawn(&self, req: &SpawnRequest) -> Result<Box<dyn UniversalProcess>>;
}
```
- **LinuxBackend** (`#[cfg(target_os = "linux")]`): Delegates to `runtime/kernel`, `runtime/resources`, `runtime/isolation`.
- **WindowsBackend** (`#[cfg(target_os = "windows")]`): Planned — Job Objects, AppContainer / Restricted Tokens (`UNVERIFIED`).
- **MacOsBackend** (`#[cfg(target_os = "macos")]`): Planned — Seatbelt / Sandbox profile, `setrlimit` (`UNVERIFIED`).

### 2.3 Universal Resource Controller
```rust
pub struct ResourceBudget {
    pub memory_max_bytes: Option<u64>,
    pub cpu_quota_us: Option<u64>,
    pub cpu_period_us: Option<u64>,
    pub cpu_time_seconds: Option<u64>,
    pub pids_max: Option<u64>,
    pub io_read_bps: Option<u64>,
    pub io_write_bps: Option<u64>,
    pub gpu_memory_bytes: Option<u64>,
}

pub struct ResourceAccounting {
    pub peak_memory_bytes: u64,
    pub cpu_time_us: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
}
```

### 2.4 Cross-Platform Isolation Matrix

| Capability | Linux (`runtime/isolation`) | Windows (Planned) | macOS (Planned) |
|---|---|---|---|
| PID Isolation | User+PID namespace (`unshare -Urpf`) | Job Object (process tree) | Process group (`UNVERIFIED`) |
| Network Isolation | Net namespace (`unshare -Urn`) | AppContainer network cap | Sandbox `deny network*` |
| Filesystem Isolation | Mount namespace / Landlock | Restricted Token / ACL | Sandbox file-write rules |
| Syscall Filter | `seccomp-BPF` (`AUDIT_ARCH`) | N/A (`UNSUPPORTED`) | Sandbox profile |
| Memory Limit | `RLIMIT_AS` / cgroups v2 `memory.max` | Job Object `ProcessMemoryLimit` | `RLIMIT_AS` |
| CPU Limit | `RLIMIT_CPU` / cgroups v2 `cpu.max` | Job Object CPU rate control | `RLIMIT_CPU` |
| PID Limit | cgroups v2 `pids.max` (fail-closed) | Job Object `ActiveProcessLimit` | `RLIMIT_NPROC` |

### 2.5 Execution Policy Engine
- Defines `SecurityTier` (`Strict`, `Standard`, `ComputeSubstrate`) and `ExecutionPolicy`.
- Rootless-first by default; privileged execution requires explicit opt-in.
- Evaluates `ExecutionPolicy` against `BackendCapabilities` before spawning; fails closed on any gap.

### 2.6 Runtime Compatibility Layer (`RuntimeAdapter`)
Unified adapter interface for:
- **Native Binary** (process execution under `PlatformBackend`)
- **WASM** (sandboxed WebAssembly module execution — planned)
- **TERNiS-24 Compute Substrate** (`runtime/ternis-adapter`, Scalar-first; SIMD/GPU remain locked until X1 + N4 acceptance pass)

### 2.7 Unified Lifecycle Manager
State machine enforced for every execution environment:
```text
Created -> Validated -> Reserved -> Running -> Stopped -> Destroyed
                                      |
                                      +-> Failed -> Recovering -> (Stopped | Destroyed)
```
Every state transition is deterministic and audited; `Destroy` guarantees cleanup of temporary state and OS resources.

---

## 3. Acceptance Criteria (`N4-AT01` .. `N4-AT08`)

| Test ID | Criteria | Required Evidence |
|---|---|---|
| N4-AT01 | Universal Core compiles with zero OS-specific imports in public API | `cargo clippy` + API audit |
| N4-AT02 | `PlatformBackend::capabilities()` accurately reports real host OS features | Real OS test |
| N4-AT03 | Policy Engine fails closed on any unsupported capability | Unit + integration test |
| N4-AT04 | `LinuxBackend` passes all N3 isolation guarantees via Universal API | Real Linux process test |
| N4-AT05 | `ResourceBudget` enforces limits or fails closed when kernel delegates are absent | Real OS test |
| N4-AT06 | Unified Lifecycle Manager transitions & cleanup leave no orphan resources | Integration test |
| N4-AT07 | Native Binary & TERNIS-24 adapters share the same lifecycle contract | Integration test |
| N4-AT08 | Non-Linux backends report `UNSUPPORTED` / `UNVERIFIED` cleanly on Linux hosts | Unit test |

---

## 4. Non-Goals (Phase N4 v0.1)
- Do **not** enable SIMD/GPU execution through CIU before `X1` + `N4` acceptance pass.
- Do **not** claim Windows or macOS backends are verified until executed on real Windows/macOS runners.
