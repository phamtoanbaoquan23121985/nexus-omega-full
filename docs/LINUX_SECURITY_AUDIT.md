# N4.5 — Linux Security Audit

Status key: IMPLEMENTED = code exists · TESTED = runnable test exists ·
VERIFIED = test observed passing on a Linux host in this session ·
BLOCKED = cannot be verified on this Windows host (Linux test suites are
`#[cfg(target_os = "linux")]` and did not execute here).

**Environment for this audit:** Windows host, Rust 1.101 MSVC.
`cargo test --workspace` on Windows: 28 passed, 0 failed, 0 ignored —
Linux suites were excluded by cfg, **not** skipped silently and **not** counted as passing.

## Findings

| # | Area | Implementation evidence | Status |
|---|------|------------------------|--------|
| L1 | User/PID/net namespaces | `runtime/execution/src/backends/linux.rs:136` (`unshare -Ur` + `-p -f` / `-n`), gated by `WorkloadSpec::Native` flags; `runtime/isolation/src/lib.rs:42` | IMPLEMENTED / BLOCKED (not run on Linux here) |
| L2 | Mount/UTS/IPC namespaces | Claimed in docs only; `unshare` invocation does not request `-m/-u/-i` | NOT IMPLEMENTED — capability text must not claim these |
| L3 | `no_new_privs` | `runtime/kernel/src/lib.rs:76` (`prctl PR_SET_NO_NEW_PRIVS`), applied in pre-exec when requested (`linux.rs` pre_exec) | IMPLEMENTED / BLOCKED |
| L4 | RLIMIT_AS / RLIMIT_CPU | `runtime/kernel/src/lib.rs:86` `set_rlimit`; applied in pre-exec (`linux.rs:202,206`). Distinct from cgroup `memory.max`/`cpu.max` — correctly separated in `core/resource.rs` | IMPLEMENTED / BLOCKED |
| L5 | cgroup v2 hard limits | `runtime/resources/src/lib.rs` (delegated, fail-closed, `memory.max`, `cpu.max`, `pids.max`); `kill_unit` via `cgroup.kill` (`resources/lib.rs:459`) | IMPLEMENTED / BLOCKED |
| L6 | Seccomp-BPF | Allowlist filter builder+installer in `runtime/kernel/src/lib.rs` (`build_allowlist_filter`/`install_seccomp_allowlist`, unit tests for jump targets); `LinuxBackend` pre-exec installs the profile when `require_syscall_filter`, aborting spawn on failure. Capability stays `BestEffort` until a Linux run verifies profile coverage. Cross-compile verified; runtime BLOCKED | IMPLEMENTED (install path) / BLOCKED (Linux run) |
| L7 | Pre-exec safety | `linux.rs:190-206` async-signal-safe ops only (setsid, stack write, setrlimit, prctl); automated audit test `n4_r2_at02_no_heap_allocation_in_pre_exec` forbids `CString::new`/`libc::open` in pre-exec | IMPLEMENTED / BLOCKED |
| L8 | Process lifecycle / reap ownership | `linux.rs:311` `reap_child()` retains `self.child` on unexpected OS errors, retries EINTR, drops only after successful reap or ECHILD; errors propagated, `Failed` never silently becomes `Destroyed` (`LifecycleManager` invariant) | IMPLEMENTED / BLOCKED |
| L9 | Process-tree containment | setsid + process-group signalling (`linux.rs:195`, `signal_process_group`), escalated with `cgroup.kill` when a unit exists (`linux.rs:375`). **Gap:** without a delegated cgroup, a descendant calling `setsid()` escapes pgid signalling — containment then relies on pgid only. Policy must fail closed (require cgroup) for tiers that promise containment. | IMPLEMENTED (partial) / BLOCKED |
| L10 | Filesystem isolation | `capabilities()` honestly reports `BestEffort` ("Landlock not yet enforced") | IMPLEMENTED as honest report; enforcement NOT IMPLEMENTED |
| L11 | GPU limits | `capabilities()` reports `Unsupported`, policy fails closed | IMPLEMENTED (fail-closed) |

## Corrections required before Linux backend can be marked VERIFIED

1. **L6:** Either install the seccomp filter inside `LinuxBackend` pre-exec, or
   change `syscall_filter` capability to `BestEffort`/`Unsupported` so the
   report matches actual spawn behavior. (Directive rule: never report a
   capability as enforced merely because it was probed.)
2. **L2:** Remove mount/UTS/IPC claims from capability text/docs until implemented.
3. **L9:** For `SecurityTier::Strict`, require a delegated cgroup unit when
   containment is promised; fail closed if delegation is unavailable.
4. Run the Linux suites (`n3_acceptance`, `n3_1_cgroup`, `n3_1_c_security`,
   `n4_acceptance`, `n4_r2_hardening`, `n4_r3_lifecycle`) on a real Linux host
   — on this Windows host they are BLOCKED, not passing.

## Corrections applied after initial audit

- **L2 fixed (code):** `fs_isolation` capability note no longer claims mount
  namespace; it states no mount/UTS/IPC/Landlock enforcement exists yet.
- **L6 fixed (code):** LinuxBackend `syscall_filter` downgraded Enforced →
  BestEffort (probe ≠ installed in spawn path).
- **L9 fixed (code):** `validate_policy` now requires `resource_controller`
  for Strict tier — pgid-only containment fails closed.
- **L6 fixed (code):** seccomp filter installed in `LinuxBackend` pre-exec
  when required (deny mkdir SYS 83 on x86_64; other arches fail closed via
  `UnsupportedArch`). Verified by cross-compile only:
  `cargo check -p execution -p kernel -p resources -p isolation --target x86_64-unknown-linux-gnu --all-targets` → EXIT=0 (33s). **Not** a runtime pass.
- **HELLGATE Phase 3 core:** `core::hellgate::{evaluate, HellgateProfile}` —
  fail-closed profile evaluation (4 unit tests passing on Windows host).
  Linux runtime behavior remains BLOCKED until suites run on a Linux host.

## Defects found and fixed in code (2026-12-31 session)

| ID | Defect | Fix | Test evidence |
|----|--------|-----|---------------|
| D1 | `n4_r3_at01/at02`: pid-file verification was conditional (`if let Ok(...)`) — missing evidence silently PASSED | Mandatory `expect()` on read + parse; missing pid-file now FAILS the test | BLOCKED (Linux-only test; not run on this Windows host) |
| D2 | `resources::kill_unit`: silently returned `Ok` when `cgroup.kill` absent — callers believed escalation happened | Returns `CgroupUnavailable` error when `cgroup.kill` is missing | BLOCKED (Linux-only) |
| D3 | `resources::cleanup_unit`: live-PID check skipped silently if `cgroup.procs` open failed, proceeding toward removal | Open failure now propagates (`?`) and aborts cleanup | BLOCKED (Linux-only) |

Regression command for a Linux host (must be run before marking VERIFIED):

```bash
cargo test -p execution --test n4_r3_lifecycle --test n4_acceptance --test n4_r2_hardening
cargo test -p resources --test n3_1_cgroup --test n3_1_c_security
cargo test -p isolation --test n3_acceptance
bash scripts/ci_gate.sh
```

## Verified on this host (Windows)

- `cargo check --workspace --all-targets` — clean
- `cargo test --workspace` — 28 passed / 0 failed / 0 ignored
  (3 CIU + 5 G12 Windows + 13 WIN-AT + 7 TERNIS-adapter; Linux suites cfg-excluded)
- Commit: `6a5dfe7 feat(windows): harden NEXUS execution backend`
