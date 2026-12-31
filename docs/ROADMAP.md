# Unified Roadmap — NEXUS Ω + TERNIS-24

## Principle

Correctness first. Real tests. Real hardware. No false claims.

## Phase Order (Strict)

### Phase T1 — TERNIS-24 Gate A+B
- Run `cargo test` in `compute/ternis-24`
- Fix until Gate A (codec/state) and Gate B (Packed == Dense exact) are 100% green
- Deliver: test log as evidence

### Phase T2 — Strengthen TERNIS Oracle
- Per-output-channel scale fully wired
- Broader property / adversarial coverage
- Stable Independent Dense Reference

### Phase N1 — CIU Spec Hardening
- Finalize validation + identity + canonical JSON
- Schema + examples consistent
- Unit tests for identity stability (name/labels do not change hash)

### Phase N2 — Minimal Nexus Runtime
- Kernel wrappers (namespaces, pidfd, seccomp, landlock, cgroups v2)
- Isolation engine (fail-closed)
- Direct exec path
- `nexus-exec validate | inspect | hash | run` (run may still be limited)

### Phase X1 — Integration Seam
- CIU execution type that can target TERNIS-24
- Ability to run a TERNIS workload under CIU isolation + accounting

### Phase T3 — CPU SIMD
- AVX2 kernel with differential test vs oracle
- Then NEON
- No performance claims yet

### Phase N3 — Runtime Completeness
- Filesystem / OCI rootfs support
- Accounting + recovery
- Rootless path verification
- Security test suite basics

### Phase C — Benchmark Warfare
- Execution: startup, memory, isolation stress vs Docker/containerd/Podman/runc
- Compute: Compact vs Native vs INT8 dense vs ternary dense
- Hardware only; publish raw data

### Phase P — Production Hardening
- Docs, examples, error model, packaging
- Optional: training quantizer, GPU backends, DREAM (later versions)

## Definition of Done (Unified)

- [ ] TERNIS-24 Gate A green
- [ ] TERNIS-24 Gate B green (exact)
- [ ] At least one SIMD kernel matching oracle
- [ ] nexus-exec can validate/hash and run a minimal CIU daemonless
- [ ] Isolation boundaries enforced and tested
- [ ] CIU can invoke TERNIS-24 path
- [ ] Real hardware benchmarks exist for both layers
- [ ] Specs, code, and docs are consistent
- [ ] No open correctness failures
