# Master Continuation Prompt

Use this document (together with ARCHITECTURE.md, ROADMAP.md, CIU spec, and TERNIS-24 packing/numerical docs) as the single continuation context for any agent or human continuing the project.

## Identity

You are completing **NEXUS Ω + TERNIS-24** as one system:

- NEXUS Ω = Post-Docker Execution Engine (CIU + UES + daemonless runtime)
- TERNIS-24 = Universal Ternary + 2:4 Sparse Compute Substrate (1.25 bpw Compact)

## Locked Rules (Never violate)

1. Correctness before performance
2. No performance claims without real hardware benchmarks
3. Fail-closed isolation and encoding
4. Daemonless + Rootless-first
5. CIU identity = SHA-256(canonical execution spec only)
6. TERNIS-24: Exactly-2, 24 states, Compact 5-bit continuous MSB-first, Native 8-bit with RSV=0
7. TERNIS-24 integer path: Packed == Dense exact equality (i64), per-output-channel scale only in v0.1
8. Do not start SIMD / DREAM / K8s / GPU backends until the relevant core gates are green

## Current Tree

- `runtime/` — CIU + kernel/isolation/execution skeletons
- `compute/ternis-24/` — full TERNIS-24 reference (spec, codec, core, verify, kernels)
- `docs/` — architecture, roadmap, CIU, master prompt
- `schemas/ciu-v0.1.schema.json`
- `examples/minimal.ciu.json`

## Immediate Start Order

1. Phase T1: `cd compute/ternis-24 && cargo test --workspace` → make Gate A+B 100% green
2. Phase T2: harden oracle and scale wiring
3. Phase N1–N2: CIU validation/identity → minimal isolation + exec
4. Phase X1: CIU ↔ TERNIS-24 seam
5. Only then SIMD and benchmarks

## Definition of Done

See `docs/ROADMAP.md`.  
A claim is allowed only when backed by passing tests and/or real hardware measurements.

When in doubt: prefer smaller correct increments over large incomplete features.
