# Phase N3.1-C — Security Verification Report

**Date:** 2026-12-31  
**Baseline Commit:** `abb3356`

## Workstream 1 — Async-Signal-Safe `pre_exec` Migration
- `spawn_in_unit()` pre-opens `unit/cgroup.procs` via `openat(O_WRONLY | O_NOFOLLOW | O_CLOEXEC)` **before** `fork()`.
- Inside `CommandExt::pre_exec`, `spawn_with_procs_fd()` executes **only**:
  1. `libc::getpid()`
  2. `format_pid_stack()` (pure stack integer formatting, zero heap allocation)
  3. `write_all_raw()` (`libc::write` loop handling `EINTR` and short writes)
- Any failure returns `Err` from `pre_exec`, aborting the child **before `exec`**.

## Workstream 2 — TOCTOU-Safe Path & Ownership Security
- `validate_unit_name()` rejects empty names, `.`, `..`, `/`, and `\0`.
- `open_dir_nofollow()` and `openat_dir_nofollow()` use `O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`.
- `verify_ownership()` compares `fstat(fd).st_uid` against `libc::geteuid()`.

## Test Results (`runtime/resources/tests/n3_1_c_security.rs`)

| Test ID | Criteria | Status |
|---|---|---|
| N3.1-C-AT01 | Successful `pre_exec` migration | **PASS** |
| N3.1-C-AT02 | Migration permission denied (read-only fd) | **PASS** |
| N3.1-C-AT03 | Invalid cgroup descriptor (`-1`) | **PASS** |
| N3.1-C-AT04 | Workload cannot execute after migration failure | **PASS** |
| N3.1-C-AT05 | Path traversal rejection | **PASS** |
| N3.1-C-AT06 | Symlink rejection (`O_NOFOLLOW`) | **PASS** |
| N3.1-C-AT07 | Ownership mismatch rejection (`fstat`) | **PASS** |
| N3.1-C-AT08 | Concurrent path replacement (pinned fd inode) | **PASS** |
