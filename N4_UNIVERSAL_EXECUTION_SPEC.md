# N4 Universal Execution Specification (Single Source of Truth)

**Status:** AMENDED & LOCKED (v0.2 — All 5 Spec Audit Blockers Resolved)  
**Version:** 0.2  
**Baseline:** Phase N3.1-C (`c1896c5`, 70 passed, 0 failed, 9 ignored)

---

## 1. Blockers Resolved in v0.2

1. **Blocker 01 (OS Leakage):** Removed `cgroup_v2_delegated: bool` from Universal Core. Cgroup details live exclusively inside `backends::linux`.
2. **Blocker 02 (Incomplete Lifecycle):** Added full lifecycle methods to `ExecutionInstance`: `id`, `state`, `wait`, `terminate`, `kill`, `accounting`, `destroy`.
3. **Blocker 03 (Process != Universal Unit):** Replaced `UniversalProcess` with `ExecutionInstance` so Native, TERNIS-24, WASM (planned), MicroVM (planned), GPU (planned), and Distributed (planned) share one contract.
4. **Blocker 04 (Boolean Capabilities):** Replaced raw booleans with `ResourceEnforcement` (`Unsupported | BestEffort | Enforced | Verified`) and `CapabilityDescriptor`. Untested capabilities are never reported as `Verified`.
5. **Blocker 05 (Lifecycle & Cleanup Invariants):** Atomic state transitions (`Mutex<LifecycleState>`), idempotent `terminate()`/`destroy()`, and **Security Invariant #6**: cleanup failure transitions to `Failed`, never `Destroyed`.

---

## 2. Non-Negotiable Invariants

1. Zero OS-specific imports (`libc`, `unshare`, `seccomp`, `cgroups`, Win32, Seatbelt) in `runtime/execution/src/core/`.
2. Fail-closed by default — never silently downgrade `SecurityTier` or `ExecutionPolicy`.
3. Never report `Verified` for a capability that has not been tested on real hardware.
4. SIMD/GPU through CIU remain fail-closed until `X1` + `N4` acceptance pass.
5. All Phase N3, N3.1-C, and TERNIS-24 tests remain green.

---

## 3. Core Architecture (`runtime/execution/src/`)

- `core/error.rs` — `ExecutionError`
- `core/capability.rs` — `ResourceEnforcement`, `CapabilityDescriptor`, `BackendCapabilities`
- `core/resource.rs` — `ResourceBudget`, `ResourceAccounting`
- `core/policy.rs` — `SecurityTier`, `ExecutionPolicy`, `validate_policy()`
- `core/instance.rs` — `InstanceId`, `LifecycleState`, `ExitStatus`, `ExecutionInstance` trait
- `core/backend.rs` — `WorkloadSpec`, `SpawnRequest`, `PlatformBackend` trait
- `core/lifecycle.rs` — `LifecycleManager` (atomic transitions, idempotent `terminate`/`destroy`, invariant #6, `recover()`)
- `adapters/ternis.rs` — `TernisInstance` (Scalar-only via `ternis-adapter`)
- `backends/linux.rs` — `LinuxBackend` (`#[cfg(target_os = "linux")]`, delegates to `kernel`, `isolation`, `resources`)

---

## 4. Lifecycle State Machine

```text
Created -> Validated -> Reserved -> Running -> Stopped -> Destroyed
                                      |          |
                                      +-> Failed +-> Destroyed
                                            |
                                            +-> Recovering -> (Stopped | Failed)
```
- `terminate()` and `destroy()` are **idempotent**.
- If `instance.destroy()` returns `Err`, `LifecycleManager` moves to `Failed` (never `Destroyed`).
