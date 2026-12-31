# Backend Conformance Matrix

Generated from actual `BackendCapabilities` code. Statuses:
IMPLEMENTED = code exists · TESTED = test observed passing in this session ·
VERIFIED = passing on the relevant host OS · BLOCKED = not runnable here ·
NOT IMPLEMENTED = no code.

| Capability | Linux (`backends/linux.rs`) | Windows (`backends/windows.rs`) |
|---|---|---|
| Process creation | IMPLEMENTED / BLOCKED (Linux suites cfg-gated; not run on Windows host) | IMPLEMENTED / TESTED / VERIFIED on Windows host (WIN-AT03, G12-AT01) |
| PID isolation | Enforced (user+PID ns via `unshare -Urpf`) / BLOCKED | Enforced (Job Object KILL_ON_JOB_CLOSE) / TESTED (WIN-AT05, G12-AT04) — **not** a PID namespace |
| Net isolation | Enforced (`unshare -n`) / BLOCKED | Unsupported (honest) |
| FS isolation | BestEffort; no mount/UTS/IPC/Landlock in spawn path (N4.5 L2) | Unsupported (honest) |
| Syscall filter | BestEffort — filter exists in `kernel`/`isolation`, not installed by backend spawn (N4.5 L6) | Unsupported |
| Memory limit | Enforced RLIMIT_AS (`memory_limit`) + cgroup `memory.max` (`resource_controller`) / BLOCKED | BestEffort descriptor; `hard_memory_max_bytes` requests fail closed (WIN-AT08) |
| CPU limit | Enforced RLIMIT_CPU; `cpu.max` via cgroup when delegated / BLOCKED | CPU-quota requests fail closed (WIN-AT09); no bandwidth quota claimed |
| PID limit | Enforced when delegated cgroup writable, else Unsupported / BLOCKED | Enforced (`JOB_OBJECT_LIMIT_ACTIVE_PROCESS`, WIN-AT07) |
| Resource controller | Delegated cgroups v2, fail-closed / BLOCKED | Job Object extended limits / TESTED |
| GPU limit | Unsupported (fail-closed) | Unsupported (fail-closed) |
| Identity restriction | BestEffort (user namespace when requested) | Probed: Available/Unavailable by host privileges (WIN-AT01/02/12). This host: **Unavailable → restricted-token path BLOCKED**, Job Object still works |

## Backends that do not exist yet

| Backend | Status | Note |
|---|---|---|
| OCI | VALIDATION + SPAWN + CWD IMPLEMENTED / MOUNT NOT IMPLEMENTED | `runtime/oci` validates bundle incl. cwd containment inside rootfs; `nexus-exec oci-run` spawns via platform backend with cwd applied (Windows `lp_currentDirectory`, Linux `current_dir`). Rootfs mount/namespaces/env from bundle are **not** applied yet |
| WASM | NOT IMPLEMENTED | No runtime integrated; do not claim support |
| MicroVM | NOT IMPLEMENTED | No Firecracker-equivalent integration; host prereqs unverified |
| macOS | NOT IMPLEMENTED | No backend code; Linux/Windows claims must not be reused |
| Distributed | NOT IMPLEMENTED | Explicitly deferred until execution lifecycle gaps close |

`backends::default_backend()` returns `None` on unsupported platforms (fail-closed).
