# NEXUS Ω — Phase N5-A Architecture Gaps

Baseline: `231ad51` (`main`). Every gap distinguishes **Implemented**, **Tested**, **Verified**, and **Blocked/Unsupported**.

| Area | Current State | Gap to Production / N5 Target | Phase |
| :--- | :--- | :--- | :--- |
| **Core Contracts (CIU / UES)** | Implemented & Tested | Complete external JSON schemas (`ciu.schema.json`, `execution-proof.schema.json`) | N5-C |
| **HELLGATE Security Layer** | Primitives implemented (`kernel`, `resources`, `isolation`) | Dedicated `runtime/security/` adversarial test suite + Landlock integration | N5-B |
| **Delegated cgroups v2** | Implemented; fail-closed verified | Env B writable delegated host required for `memory.max`, `cpu.max`, `pids.max`, `cgroup.kill` | N5-D |
| **Filesystem / Network Isolation** | Rootless `netns` verified | Mount/Landlock read-only rootfs enforcement and explicit egress policy | N5-D |
| **OCI / WASM Backends** | Adapters implemented; fail-closed | Install `runc`/`wasmtime` for real conformance tests | N5-D |
| **TERNIS-24 Compute** | 36/36 tests passing; AVX2/NEON + scalar reference | Cross-baseline benchmark (`FP32`, `INT8`, `Ternary`, `TERNIS`) | N5-E |
| **Distributed Execution** | Not implemented | Scheduler, worker lease, heartbeat, idempotency, failure recovery | N5-F |
| **Supply Chain / Provenance** | SHA-256 checksums (`dist/SHA256SUMS`) | SPDX SBOM, SLSA provenance schema, signing | N5-G |
| **Observability / Ops** | Go `nexusd` REST + health endpoints | Structured metrics/tracing + operational runbooks | N5-H |
| **Benchmarking & Conformance** | Basic release script | Statistical benchmark suite + machine-readable `conformance/` harness | N5-J/K |
