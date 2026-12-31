# NEXUS Ω — Unified System

**Post-Docker Execution Engine + Universal Ternary Sparse Compute**

Version: 0.1.0-unified  
Status: Architecture Freeze + Reference Implementations in progress

## What This Is

NEXUS Ω is a next-generation execution infrastructure that replaces the container-centric model with a **Computational Isolation Unit (CIU)** and a **Universal Execution Substrate (UES)**.

TERNIS-24 is the first specialized **Compute Substrate** under UES, providing portable ternary + 2:4 sparse execution at 1.25 bits/weight without depending on vendor sparse hardware.

```text
NEXUS Ω
├── Universal Execution Substrate (UES)
│   ├── Native / OCI / MicroVM / Agent
│   └── TERNIS-24 Execution Backend
├── CIU Runtime (Isolation, Resources, Exec, Accounting)
└── TERNIS-24 Compute Substrate
    ├── Compact 1.25 bpw / Native 2 bpw
    ├── IR + Kernels
    └── Verification (Gate A/B)
```

## Repository Layout

```text
nexus-omega-full/
├── README.md                          ← this file
├── LICENSE
├── docs/
│   ├── ARCHITECTURE.md                ← system-wide architecture
│   ├── ROADMAP.md                     ← unified development order
│   ├── ciu-spec.md                    ← CIU specification
│   └── MASTER_PROMPT.md               ← continuation prompt
├── schemas/
│   └── ciu-v0.1.schema.json
├── runtime/                           ← NEXUS Ω Execution Core (Rust)
│   ├── ciu-spec/
│   ├── kernel/
│   ├── isolation/
│   ├── resources/
│   ├── filesystem/
│   ├── execution/
│   ├── accounting/
│   ├── oci/
│   └── dream/                         ← future
├── runtime-bins/
│   └── nexus-exec/                    ← CLI skeleton
├── compute/
│   └── ternis-24/                     ← full TERNIS-24 tree
│       ├── crates/ (spec, codec, core, verify, kernels)
│       └── docs/ (PACKING_SPEC, NUMERICAL_CONTRACT)
├── control-plane/                     ← Go (future)
├── examples/
│   └── minimal.ciu.json
└── tests/
```

## Quick Start

### TERNIS-24 (Compute) — ready to test

```bash
cd compute/ternis-24
cargo test --workspace -- --nocapture
```

### NEXUS Ω Runtime — skeleton

```bash
# Runtime crates are present; full isolation/exec not yet implemented.
# Focus first on TERNIS-24 Gate A+B, then CIU → Isolation → Exec.
```

## Core Principles (Non-negotiable)

1. Correctness before performance
2. No performance claims without real hardware benchmarks
3. Fail-closed isolation and encoding
4. Daemonless + Rootless-first execution
5. Exact integer equality for TERNIS-24 (Packed == Dense)
6. CIU identity = SHA-256 of canonical execution spec only
7. Do not start SIMD / DREAM / K8s until relevant core gates are green

## Documentation Map

| Document | Purpose |
|----------|---------|
| `docs/ARCHITECTURE.md` | End-to-end system design |
| `docs/ROADMAP.md` | Phased work order |
| `docs/ciu-spec.md` | CIU v0.1 rules |
| `docs/MASTER_PROMPT.md` | Full continuation prompt |
| `compute/ternis-24/docs/PACKING_SPEC_V0.1.md` | 5-bit / 8-bit encoding |
| `compute/ternis-24/docs/NUMERICAL_CONTRACT.md` | Scale + accumulator rules |

## License

Apache-2.0
