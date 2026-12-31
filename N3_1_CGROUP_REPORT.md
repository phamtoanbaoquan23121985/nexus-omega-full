# Phase N3.1 — Delegated cgroups v2 Report

**Date:** 2026-12-31

## Environment A — Current Host (Tested)
- **Kernel:** `6.18.65` (`x86_64`)
- **`/proc/self/cgroup`:** `0::/cmdlauncher.slice`
- **`/sys/fs/cgroup/cgroup.controllers`:** `cpuset cpu io memory hugetlb pids`
- **`/sys/fs/cgroup/cgroup.subtree_control`:** `cpuset cpu io memory pids`
- **`/sys/fs/cgroup` permissions:** `dr-xr-xr-x` (root-owned, read-only, non-delegated to unprivileged user)
- **Verified behavior:** `verify_delegation()` and `create_unit()` **fail closed** with `ResourceError::CgroupUnavailable`. No parent cgroup is modified and no `RLIMIT_*` fallback is reported as cgroup enforcement.

## Environment B — Delegated cgroups v2 Host (Not Available)
- Status: **NOT TESTED** (requires a writable delegated cgroups v2 subtree set via `NEXUS_DELEGATED_CGROUP`).
- Command to run on Environment B:
  ```bash
  NEXUS_DELEGATED_CGROUP=/sys/fs/cgroup/<delegated-slice> \
    cargo test -p resources --test n3_1_cgroup -- --ignored
  ```
