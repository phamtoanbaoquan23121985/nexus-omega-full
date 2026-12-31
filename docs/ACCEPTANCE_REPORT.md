# NEXUS Ω Acceptance Report (G1–G15)

Status definitions:
- **VERIFIED**: Implemented, executed, and passed on this host with direct evidence.
- **TESTED**: Automated tests pass locally; full end-to-end host verification depends on unavailable host capabilities.
- **IMPLEMENTED**: Code/schema/script is in place and compiles; runtime execution not fully exercised on this host.
- **BLOCKED**: Cannot be verified on this host due to an explicit environment constraint.
- **NOT IMPLEMENTED**: Not yet built.

| Gate | Area | Status | Evidence / Host Blockers |
|---|---|---|---|
| G1 | Core Contract Stabilization (Layer 1 & Layer 2 UES) | VERIFIED | Committed in `e6b600b`; CIU types, deterministic SHA-256 identity, `ExecutionProof` (6 states), `ExecutionEvent`, `CapabilityEvidence`, and UES traits verified by `bash scripts/ci_gate.sh`. |
| G2 | Linux Process Lifecycle & Containment | TESTED | N3/N4/N4-R2/N4-R3 tests pass. Cgroup v2 hard containment (`cgroup.kill`, `cgroup.procs`, `cgroup.events`) is **BLOCKED** on hosts with read-only `/sys/fs/cgroup` without delegation. |
| G3 | Fork Safety (`pre_exec` FD hygiene) | VERIFIED | FD-based `pre_exec` migration preserved from `ea1df92` and verified by root workspace tests. |
| G4 | Resource Enforcement & Accounting | TESTED | `RLIMIT_*` and validation enforced. Delegated cgroup v2 controllers (`memory.max`, `cpu.max`, `pids.max`, `io.max`) are **BLOCKED** without writable cgroup delegation. |
| G5 | Security Validation (HELLGATE) | TESTED | Policy validation, fail-closed checks, and capability reporting pass. Full privileged/delegated kernel control enforcement depends on host kernel permissions. |
| G6 | Filesystem Isolation | TESTED | Mount/read-only/path validation preserved in Linux backend; unrestricted host isolation requires appropriate namespace/mount privileges. |
| G7 | Network Isolation | TESTED | Network namespace capability probing and fail-closed reporting implemented; full isolated netns tests depend on host privileges. |
| G8 | OCI Backend (`runc` adapter) | TESTED | `OCIBackend` implemented in `runtime/execution/src/backends/oci.rs`; `runc 1.5.3` detected on host; conformance tests pass. Live rootless container lifecycle requires cgroup delegation & rootfs. |
| G9 | WASM Backend | BLOCKED | `WASMBackend` implemented with honest `Unsupported` reporting. Blocked: neither `wasmtime` nor `wasmer` is installed on this host. |
| G10 | TERNIS-24 Compute Substrate | VERIFIED | `TernisComputeBackend` implemented in `runtime/execution/src/adapters/ternis.rs` with `ExecutionProof` conversion; scalar tests pass in both root workspace and `compute/ternis-24`. AVX2/GPU unsupported. |
| G11 | Control Plane & OpenAPI 3.1 | VERIFIED | `schemas/openapi.yaml` and stdlib-only Go 1.24 control plane (`control-plane/`) verified by `go vet ./... && go test -race ./...`. |
| G12 | Supervisor & Recovery | IMPLEMENTED | Lifecycle tracking and reconciliation semantics implemented; full crash/power-loss recovery not exercised on this host. |
| G13 | Cross-Platform Backends (Windows/macOS) | BLOCKED | `WindowsBackend` and `MacOSBackend` implemented with honest `Unsupported` reporting and conformance tests. Blocked: Linux-only host cannot execute native Windows/macOS tests. |
| G14 | Performance & Benchmarking | NOT IMPLEMENTED | Dedicated multi-run benchmark harness (median/p95/p99/stddev) not yet added. |
| G15 | Release Engineering & CI Gate | VERIFIED | `scripts/release.sh` builds `nexus-exec` and `nexusd`, writes `dist/SHA256SUMS` and `dist/RELEASE_MANIFEST.json`. Remote GitHub Actions CI is **BLOCKED** by account billing lock; local `scripts/ci_gate.sh` passes. |

## Recorded Host Blockers
1. **Read-only `/sys/fs/cgroup` without delegation**: Prevents live verification of cgroup v2 `memory.max`, `cpu.max`, `pids.max`, `io.max`, and `cgroup.kill`.
2. **Missing WASM runtimes**: Neither `wasmtime` nor `wasmer` is installed on this host.
3. **Linux-only host**: Windows (`Job Objects`, `Restricted Tokens`) and macOS sandbox backends cannot be executed natively here.
4. **GitHub Actions billing lock**: Remote CI workflows cannot run; local `scripts/ci_gate.sh` is the authoritative verification gate.
