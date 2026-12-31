# NEXUS Ω Unified Architecture

## 1. Vision

```
One Substrate. Multiple Execution Models. Unified Isolation. Zero Unnecessary Overhead.
```

NEXUS Ω does not try to be “a faster Docker”.  
It replaces the container lifecycle with a **Computational Isolation Unit (CIU)** and runs many execution models on one **Universal Execution Substrate (UES)**.

## 2. Layered Design

```text
                    ┌─────────────────────────┐
                    │     Control Plane (Go)  │
                    │  API / Scheduler / CLI  │
                    └───────────┬─────────────┘
                                │
                    ┌───────────▼─────────────┐
                    │  Universal Execution    │
                    │  Substrate (UES)        │
                    └───────────┬─────────────┘
                                │
              ┌─────────────────┼─────────────────┐
              │                 │                 │
     ┌────────▼──────┐  ┌───────▼──────┐  ┌───────▼────────┐
     │ Native / OCI  │  │  MicroVM /   │  │  TERNIS-24     │
     │ Process Exec  │  │  Agent       │  │  Compute       │
     └────────┬──────┘  └───────┬──────┘  └───────┬────────┘
              │                 │                 │
              └─────────────────┼─────────────────┘
                                │
                    ┌───────────▼─────────────┐
                    │   CIU Runtime (Rust)    │
                    │ Isolation · Resources   │
                    │ Filesystem · Accounting │
                    │ pidfd Supervision       │
                    └───────────┬─────────────┘
                                │
                    ┌───────────▼─────────────┐
                    │   Linux Kernel + HW     │
                    └─────────────────────────┘
```

## 3. CIU — Computational Isolation Unit

The CIU is the unit of work. It is declarative, content-addressable, and reproducible.

Identity is **SHA-256 of the Canonical Execution Specification only**.  
`name`, `labels`, and `signature` do **not** affect identity.

Execution pipeline (locked):

```
CIU → Validate → Canonicalize → Identity → Kernel Check
    → Security Preflight → Resources → Namespaces
    → Filesystem → Security Enforcement → Exec
    → pidfd Supervise → Account → Reclaim
```

Security Enforcement must succeed before any workload code runs (fail-closed).

## 4. UES — Universal Execution Substrate

UES allows multiple backends behind the same CIU contract:

| Backend        | Role                                      |
|----------------|-------------------------------------------|
| Native         | Direct Linux process                      |
| OCI            | Compatibility with existing images        |
| MicroVM        | Stronger isolation (future)               |
| Agent Sandbox  | AI agent workloads                        |
| **TERNIS-24**  | Ternary + 2:4 sparse compute              |

OCI is only one backend, not the architecture limit.

## 5. TERNIS-24 under UES

TERNIS-24 is a **Compute Substrate**, not a container runtime.

- Compact encoding: 5 bits / 4 weights = **1.25 bpw**
- Native encoding: 8 bits / 4 weights = **2 bpw**
- Exactly-2 non-zeros per group of 4
- 24 states, deterministic mapping
- IR: `TernisGroup { p1, p2, s1, s2, scale }`
- All kernels must match Independent Dense Reference with exact integer equality

A CIU can declare an execution type that routes work into TERNIS-24 kernels while still receiving NEXUS isolation, cgroups, and accounting.

## 6. Technology Split

| Layer              | Language / Tech      |
|--------------------|----------------------|
| Control Plane      | Go                   |
| Execution Core     | Rust                 |
| Kernel interface   | Rust + C             |
| eBPF               | C                    |
| TERNIS-24 kernels  | Rust (+ future asm)  |
| CLI                | Go / Rust            |

Kernel primitives: namespaces, cgroups v2, seccomp, Landlock, eBPF, pidfd, memfd, clone3, io_uring, pivot_root.

## 7. Non-negotiables

- Daemonless
- Rootless-first
- Fail-closed isolation and encoding
- No Docker / containerd / runc in the core execution path
- No performance claims without real hardware benchmarks
- TERNIS-24 integer path: exact match only (no epsilon)

## 8. Out of Scope for v0.1

- DREAM predictive engine
- Full Kubernetes integration
- GPU virtualization / MicroVM backends
- Distributed execution
- Per-group scale in TERNIS-24 (per-channel only)
- Production training pipeline
