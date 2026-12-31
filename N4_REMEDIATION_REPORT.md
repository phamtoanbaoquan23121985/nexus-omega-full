# Phase N4 — Remediation Report

**Date:** 2026-12-31  
**Target Commit:** `82fda83`

## Critical Issues Resolved

1. **CRITICAL-01 (Real Process Lifecycle):** `LinuxBackend::spawn()` now immediately spawns and stores the real OS `std::process::Child` handle. `wait()` waits on the real child; `terminate()` sends `SIGTERM` and reaps (escalating to `SIGKILL` if needed); `kill()` sends `SIGKILL` and reaps; `destroy()` kills/reaps any live child and cleans up any cgroup unit.
2. **CRITICAL-02 (Unified Security Enforcement):** Merged the namespace and direct execution paths so `unshare` ALWAYS runs with `pre_exec` applying `RLIMIT_AS`, `RLIMIT_CPU`, and `PR_SET_NO_NEW_PRIVS`. Verified by `n4_at05_real_resource_enforcement` (`pid_namespace: true` + `RLIMIT_AS = 16 MiB` vs 64 MiB `python3` alloc).
3. **CRITICAL-03 (Resource Controller Integration):** Connected `runtime/resources` (`CgroupV2Controller`) to `LinuxBackend` via `runtime/execution/Cargo.toml` for delegated `pids.max` / `memory.max` setup and cleanup (still fail-closed when non-delegated).
4. **HIGH-04 (Independent Acceptance Tests):** Split tests into 14 independently identifiable functions (`n4_at01` .. `n4_at14`) covering core OS-leakage audit, real capability detection, real long-running `sleep 30` spawn/terminate/destroy, namespace+limit enforcement, invariant #6 cleanup failure, recovery, concurrency, idempotency, Native+TERNiS shared contract, and fail-closed `avx2`.

## Honest Remaining Limits
- `n3_1_at01..at09` remain **IGNORED / NOT TESTED** pending a delegated cgroups v2 host (Environment B).
- `WindowsBackend` and `MacOsBackend` remain **UNVERIFIED / NOT IMPLEMENTED**.
- SIMD/GPU execution through CIU remains **LOCKED / FAIL-CLOSED**.
