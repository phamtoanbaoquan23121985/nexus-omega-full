# Phase N3 — Linux Isolation Engine Report

**Date:** 2026-12-31  
**Host Kernel:** `Linux 6.18.65` (`x86_64`)  
**Host Privileges:** Unprivileged (`CapEff: 0000000000000000`), rootless `unshare -Ur` enabled, `/sys/fs/cgroup` mounted as `cgroup2fs` (read-only, non-delegated).

## Acceptance Matrix (N3-AT01 .. N3-AT10)

| Test ID | Criteria | Mechanism Tested | Status |
|---|---|---|---|
| N3-AT01 | CIU process isolation | `unshare -Urpf` (PID == 1 in child) | **PASS** (real process) |
| N3-AT02 | Memory limit enforcement | `RLIMIT_AS = 16 MiB` vs 64 MiB alloc | **PASS** (real process) |
| N3-AT03 | CPU quota/limit enforcement | `RLIMIT_CPU = 1s` vs busy loop | **PASS** (real process) |
| N3-AT04 | PID limit enforcement | `CgroupV2Controller::set_pids_max` (fail-closed when non-delegated) | **PASS (fail-closed)**; delegated cgroups v2 write **NOT TESTED** on non-delegated container |
| N3-AT05 | Namespace separation | `unshare -Urpf -u -i` (isolated UTS hostname + PID 1) | **PASS** (real process) |
| N3-AT06 | Seccomp syscall denial | Classic `seccomp-BPF` (`AUDIT_ARCH_X86_64`, deny `SYS_mkdir` with `EPERM`) | **PASS** (real kernel filter) |
| N3-AT07 | Network isolation | `unshare -Urn` (only `lo` interface visible) | **PASS** (real process) |
| N3-AT08 | Host privilege boundary | `PR_SET_NO_NEW_PRIVS = 1`, `CapEff = 0` | **PASS** (real process) |
| N3-AT09 | Cleanup after termination | Child exit + temp dir removal | **PASS** |
| N3-AT10 | Isolation failure fail-closed | Invalid/unwritable cgroup2 root returns `Err` | **PASS** |

## Honest Notes
- Rootless **namespaces** (user, PID, UTS, IPC, net), **`PR_SET_NO_NEW_PRIVS`**, **`RLIMIT_AS` / `RLIMIT_CPU`**, and **`seccomp-BPF`** were all verified directly against Linux kernel `6.18.65` with zero mocks.
- Delegated **cgroups v2** (`memory.max`, `cpu.max`, `pids.max`) enforcement is implemented in `runtime/resources` and verified to **fail closed** when `/sys/fs/cgroup` is read-only; live write enforcement requires a host with delegated cgroups v2.
- SIMD/GPU backends through CIU remain **locked / fail-closed**.
