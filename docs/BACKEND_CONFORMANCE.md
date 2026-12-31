# Backend Conformance Matrix

This document records the honest, host-verified capability matrix for all NEXUS Ω execution and compute backends on the current Linux host.

| Backend | Module | Host Status | Runtime / Dependency | Verified Capabilities | Unsupported / Blocked |
|---|---|---|---|---|---|
| `LinuxNativeBackend` | `runtime/execution/src/backends/linux.rs` | Primary Reference | Linux kernel | Real process spawning, reaping, PGID/`setsid` isolation, FD-based `pre_exec`, `RLIMIT_*`, namespace & seccomp helpers, N3/N4/N4-R2/N4-R3 suites | Delegated cgroup v2 hard limits (`memory.max`, `cpu.max`, `pids.max`, `io.max`, `cgroup.kill`) blocked on this host when `/sys/fs/cgroup` is read-only without delegation |
| `OCIBackend` | `runtime/execution/src/backends/oci.rs` | Adapter Implemented | `runc` 1.5.3 present on host | Runtime discovery, version detection, OCI bundle & `config.json` generation, lifecycle translation (`create`/`start`/`state`/`kill`/`delete`) | Full rootless container execution requires host cgroup delegation & rootfs bundle provisioning |
| `WASMBackend` | `runtime/execution/src/backends/wasm.rs` | Unsupported | No `wasmtime` or `wasmer` installed | Trait contract and explicit `Unsupported` reporting | Module validation, WASI execution, fuel metering, memory/fs/net sandboxing |
| `WindowsBackend` | `runtime/execution/src/backends/windows.rs` | Unsupported | Windows-only APIs | Trait contract and explicit `Unsupported` reporting on non-Windows hosts | Job Objects, Restricted Tokens, Windows process/fs/net isolation |
| `MacOSBackend` | `runtime/execution/src/backends/macos.rs` | Unsupported | macOS-only APIs | Trait contract and explicit `Unsupported` reporting on non-macOS hosts | macOS sandbox policies, process/fs/net isolation |
| `TernisComputeBackend` | `runtime/execution/src/adapters/ternis.rs` | Scalar Verified | `compute/ternis-24` | Scalar ternary encoding, compact 5-bit representation, reference decoder, `ComputeBackend` trait, `ExecutionProof` conversion | AVX2 SIMD and GPU hardware execution are unsupported / not verified on this host |

## Policy
- Unsupported or host-blocked capabilities MUST return `Unsupported` or fail closed; they are never silently downgraded or reported as verified.
- Linux-specific APIs remain inside platform adapters and do not leak into Layer 1 (`runtime/execution/src/core/`).
