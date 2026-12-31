# Phase N3.1-B — Delegated Host Validation Report

**Date:** 2026-12-31  
**Checkpoint:** `18e8c9f` (hardened in this commit)

## Environment A Probe (Current Host)
- `find /sys/fs/cgroup -maxdepth 2 -writable` → **empty** (all entries owned by `root:root`, `/sys/fs/cgroup` is `dr-xr-xr-x`).
- Conclusion: **No writable delegated cgroups v2 subtree is available on this host.**

## 5 Hardening Checks Implemented (`runtime/resources/src/lib.rs`)
1. **Cgroup ownership & path safety:** `create_unit()` rejects empty names, `/`, and `..`; all operations call `ensure_owned_unit()`.
2. **Process migration before workload execution:** `spawn_in_unit()` writes `libc::getpid()` into `unit/cgroup.procs` inside `CommandExt::pre_exec` *before* `exec`.
3. **Controller activation:** `verify_delegation()` verifies both `cgroup.controllers` **and** `cgroup.subtree_control`.
4. **Concurrent execution safety:** `create_unique_unit()` appends PID + atomic sequence counter to avoid unit name collisions.
5. **Cleanup safety:** `cleanup_unit()` checks ownership and verifies `unit/cgroup.procs` is empty before calling `remove_dir`.

## Environment B Command (Pending Delegated Host)
```bash
NEXUS_DELEGATED_CGROUP=<delegated-writable-path> \
  cargo test -p resources --test n3_1_cgroup -- --include-ignored --test-threads=1
```

## Acceptance Status
- **N3.1 IMPLEMENTED:** **YES**
- **N3.1 TESTED ON CURRENT HOST:** **YES** (`N3.1-AT10` **PASS**; `AT01..AT09` **IGNORED / NOT TESTED**)
- **N3.1 TESTED ON DELEGATED CGROUP HOST:** **NO**
- **N3.1 ACCEPTED:** **NO** (do not enable SIMD/GPU through CIU until Env B passes)
