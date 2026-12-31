# Phase N4-R2 — Resource & Process Tree Hardening Report

**Date:** 2026-12-31  
**Baseline Commit:** `1cf3e47`

## Critical Tasks Resolved
1. **Task 1 (Safe Cgroup FD Migration):** Replaced path-based `CString::new` + `libc::open` inside `pre_exec` with `CgroupV2Controller::open_procs_fd()` (called **before `fork()`**) and async-signal-safe `resources::write_pid_to_fd()` inside `pre_exec`.
2. **Task 2 (Complete Resource Enforcement):** Separated `memory_max_bytes` (`RLIMIT_AS`), `cpu_time_seconds` (`RLIMIT_CPU`), `cgroup_memory_max_bytes` (`memory.max`), `cpu_quota_us`+`cpu_period_us` (`cpu.max`), and `pids_max` (`pids.max`). Policy rejects incomplete CPU quota configs and fails closed when delegated cgroups v2 is absent.
3. **Task 3 (Process Tree Lifecycle):** `pre_exec` calls `libc::setsid()`; `terminate()` and `kill()` signal the entire process group (`-pgid`) and call `cg.kill_unit()` (`cgroup.kill`) when available.
4. **Task 4 (Error Propagation):** Removed ignored `let _ = libc::kill(...)` / `let _ = child.wait()` patterns; `signal_process_group` treats `ESRCH` as `Ok(())` and propagates all other errors; `reap_child` handles `ECHILD` explicitly.

## Test Matrix (`runtime/execution/tests/n4_r2_hardening.rs`)
- `n4_r2_at01_fd_based_cgroup_migration`: **PASS**
- `n4_r2_at02_no_heap_allocation_in_pre_exec`: **PASS**
- `n4_r2_at03_memory_max_enforcement`: **IGNORED (NOT TESTED — requires delegated cgroups v2 host)**
- `n4_r2_at04_cpu_max_enforcement`: **IGNORED (NOT TESTED — requires delegated cgroups v2 host)**
- `n4_r2_at05_pids_max_enforcement`: **IGNORED (NOT TESTED — requires delegated cgroups v2 host)**
- `n4_r2_at06_missing_delegation_fail_closed`: **PASS**
- `n4_r2_at07_process_group_termination`: **PASS**
- `n4_r2_at08_namespace_descendant_termination`: **PASS**
- `n4_r2_at09_no_orphan_process_verification`: **PASS**
- `n4_r2_at10_cleanup_failure_propagation`: **PASS**
- `n4_r2_at11_destroy_idempotency`: **PASS**
- `n4_r2_at12` (N3 regression suite): **PASS** (via `scripts/ci_gate.sh`)
