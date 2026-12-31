# Phase N3.1-C — Lifecycle Report

**Date:** 2026-12-31  
**Baseline Commit:** `abb3356`

## Workstream 3 — Concurrency-Safe Cleanup Lifecycle
- `cleanup_unit()` opens `base_path` and `unit` with `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC` and verifies ownership via `fstat`.
- Reads `cgroup.procs` via `openat(O_RDONLY | O_NOFOLLOW | O_CLOEXEC)`; returns `ResourceError::UnitNotEmpty` if any PID remains.
- Removes the directory via `libc::unlinkat(base_fd, name, AT_REMOVEDIR)` with bounded `EBUSY` retries (`3` retries, `10ms` delay).
- Treats `ENOENT` as already removed (safe for concurrent callers).
- Never uses recursive deletion; returns `Err` on `ENOTEMPTY` or persistent `EBUSY`.

## Test Results (`runtime/resources/tests/n3_1_c_security.rs`)

| Test ID | Criteria | Status |
|---|---|---|
| N3.1-C-AT09 | Cleanup refused with active process | **PASS** |
| N3.1-C-AT10 | Concurrent cleanup | **PASS** |
| N3.1-C-AT11 | Descendant process cleanup | **PASS** |
| N3.1-C-AT12 | Cleanup non-empty failure (no false success) | **PASS** |

## Honest Separation
- **N3.1-C IMPLEMENTED:** **YES**
- **N3.1-C TESTED (Env A):** **YES** (12/12 real fd/process tests passing)
- **N3.1 ACCEPTED:** **NO** (`N3.1-AT01..AT09` remain `IGNORED / NOT TESTED` pending delegated cgroups v2 host)
