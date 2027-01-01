# HELLGATE Security Model

HELLGATE is the runtime security subsystem (`runtime/execution/src/core/hellgate.rs`).
Purpose: reduce blast radius of compromised workloads. It does **not** claim
host impact is impossible, and it does not treat accepted configuration as
enforcement — only backend-reported `Enforced`/`Verified` capabilities count.

## Profile evaluation (`hellgate_evaluate`)

| Tier | Mandatory (Enforced/Verified required) | Fallback |
|---|---|---|
| Strict | pid isolation, net isolation, syscall filter, resource-controller containment | **Denied** (`PolicyViolation` listing every unmet capability) |
| Standard | none by default (request-specific requires enforced by `validate_policy`) | Granted |
| ComputeSubstrate | none (TERNIS scalar path) | Granted |

Rules:
- No silent tier downgrade: a denied profile is an error, never a weaker profile.
- Containment means delegated cgroup (`cgroup.kill`) or Job Object — process-group
  signalling alone is insufficient (N4.5 L9), because a descendant can `setsid()`.
- Capability descriptors must reflect probed/installed reality (see N4.5 L6:
  Linux syscall filter is BestEffort until the backend installs it).

## Domains (Phase 3 roadmap → current state)

| Domain | State |
|---|---|
| Identity/trust boundaries | Partial — Windows restricted token probe-gated (WIN-AT01/02); Linux user-ns BestEffort |
| Capability-based authorization | Implemented — `validate_policy` + `hellgate_evaluate`, fail-closed |
| Namespace isolation | Linux pid/net (BLOCKED verify); Windows: none claimed |
| Filesystem restrictions | Not enforced on either backend (honest Unsupported/BestEffort) |
| Syscall filtering | Linux: implemented in `kernel`/`isolation`, not yet in backend spawn (L6). Windows: none |
| Network restrictions | Linux net ns (BLOCKED verify). Windows: none |
| Resource exhaustion | RLIMIT + cgroup (Linux, BLOCKED); Job Object limits + fail-closed budgets (Windows, TESTED) |
| Process-tree containment | cgroup.kill / Job Object TerminateJobObject (WIN-AT05/06 TESTED on Windows) |
| Artifact integrity | CIU SHA-256 identity (3 tests passing); OBSIDIAN not implemented |
| Policy validation | Implemented + unit tests (32 workspace tests passing) |
| Audit logging | Not implemented |
| Security failure handling | Fail-closed everywhere; cleanup failure → `Failed`, never `Destroyed` |

## Known limitations (explicit)

1. Restricted-token *successful* creation is unproven — needs a Windows host
   holding `SeAssignPrimaryTokenPrivilege` + `SeIncreaseQuotaPrivilege`.
2. Linux enforcement is BLOCKED until suites run on a real Linux host.
3. Job Object ≠ Sandbox/AppContainer: no FS/network isolation on Windows.
4. Memory/CPU "BestEffort" descriptors are not enforcement claims.
