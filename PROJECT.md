# Project: NEXUS Ω — Universal Execution Infrastructure

## Architecture
- **Layer 1 — Universal Execution Core** (`runtime/execution/src/core/`): OS-agnostic CIU contract, deterministic identity, manifest, lifecycle, policy, resource budgets, capability evidence, events, and execution proof.
- **Layer 2 — Universal Execution Substrate (UES)** (`runtime/execution/src/core/ues.rs`): Unified OS-agnostic backend traits (`PlatformBackend`, `ExecutionAdapter`, `IsolationBackend`, `ResourceController`, `FilesystemBackend`, `NetworkBackend`, `ProcessSupervisor`, `ComputeBackend`).
- **Layer 3 — Platform Backends** (`runtime/execution/src/backends/`):
  - `linux.rs` (`LinuxNativeBackend` — primary reference implementation, preserving N3/N4/N4-R2/N4-R3)
  - `oci.rs` (`OCIBackend` — adapter for installed `runc`)
  - `wasm.rs` (`WASMBackend` — honest `Unsupported` when runtime not installed/compiled)
  - `windows.rs` (`WindowsBackend` — honest `Unsupported` / unverified on Linux)
  - `macos.rs` (`MacOSBackend` — honest `Unsupported` / unverified on Linux)
- **Layer 4 — Compute Substrate** (`runtime/execution/src/adapters/ternis.rs` + `runtime/ternis-adapter/` + `compute/ternis-24/`): TERNIS-24 first-class `ComputeBackend` adapter.
- **Control Plane** (`control-plane/`): Go 1.24 HTTP API server + SQLite/file durable store + OpenAPI spec (`schemas/openapi.yaml`) + reconciliation/supervisor.
- **CLI** (`runtime-bins/nexus-exec/`): Extended `nexus` CLI with all required subcommands and JSON output.
- **Release & Docs**: `scripts/ci_gate.sh`, `scripts/package.sh`, `scripts/install.sh`, `scripts/uninstall.sh`, systemd unit template, SBOM, SHA-256 checksums, and docs under `docs/`.

## Feature Inventory & Milestones
| # | Phase / Milestone | Scope | Dependencies | Status |
|---|---|---|---|---|
| A | Phase A — Repository & Architecture Audit | 3 parallel Explorers (git, layout, CI, runtime/execution, TERNIS-24, host env) | none | DONE |
| B | Phase B — Core Contract Stabilization (G1) | Layer 1 CIU types, deterministic SHA-256 identity, ExecutionProof (6 states), ExecutionEvent, CapabilityEvidence, Layer 2 UES traits, contract tests | A | IN_PROGRESS |
| C | Phase C — Linux Runtime Completion (G2, G3, G4, G6, G7, G12) | 9-state lifecycle tracking, HELLGATE policy/evidence module, FD hygiene, resource enforcement evidence, fs/net isolation helpers | B | PLANNED |
| D | Phase D — Compute Integration (G10) | `TernisComputeBackend` implementing Layer 2 `ComputeBackend`, receipt-to-proof conversion, tests | B | PLANNED |
| E | Phase E — OCI & WASM Backends (G8, G9) | Real `OCIBackend` (runc discovery/bundle/lifecycle/conformance), `WASMBackend` (honest Unsupported when runtime missing) | B | PLANNED |
| F | Phase F — Control Plane & CLI (G11) | Go control plane (`control-plane/`), `schemas/openapi.yaml`, durable JSON/SQLite store, auth/audit/rate-limit/health/readiness, extended `nexus-exec` CLI | B | PLANNED |
| G | Phase G — Cross-platform Architecture (G13) | `WindowsBackend` and `MacOSBackend` honest platform abstraction layers + tests | B | PLANNED |
| H | Phase H — Security Validation (G5) | Threat model, security tests, failure injection, cleanup verification | C, E | PLANNED |
| I | Phase I — Performance & Benchmarking (G14) | Reproducible real benchmark harness (native baseline + TERNIS + NEXUS) with median/p95/p99/stddev | C, D | PLANNED |
| J | Phase J — Release Engineering (G15) | Release scripts, installers, systemd unit, SBOM, checksums, release manifest, docs, final CI gate & git commits | B–I | PLANNED |

## Code Layout
- Root Cargo workspace: `Cargo.toml` (7 members: `ciu-spec`, `kernel`, `resources`, `isolation`, `execution`, `ternis-adapter`, `nexus-exec`)
- Separate TERNIS-24 workspace: `compute/ternis-24/Cargo.toml` (5 members)
- Go control plane: `control-plane/`
- OpenAPI schema: `schemas/openapi.yaml`
- Documentation: `docs/`
- CI gate: `scripts/ci_gate.sh`
