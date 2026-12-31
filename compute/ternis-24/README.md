# TERNIS-24

**Universal Ternary + 2:4 Structured Sparse Compute**  
Specification v0.1 — Reference Implementation

TERNIS-24 combines BitNet-style ternary weights (`{-1, 0, +1}`) with exactly-2-nonzero structured sparsity per group of 4, achieving **1.25 bits per weight** in Compact mode while remaining portable across CPU, GPU, NPU and DSP without relying on NVIDIA Sparse Tensor Cores.

## Design Goals

- **1.25 bpw** (Compact) / **2 bpw** (Native)
- Bit-exact encode / decode
- Fail-closed on invalid encodings
- Portable kernels (no vendor lock-in)
- Exact numerical match against an independent dense reference (Gate B)

## Crate Structure

```text
ternis-24/
├── crates/
│   ├── ternis-spec/       # Formal types, 24-state table, IR, errors
│   ├── ternis-codec/      # Compact (5-bit) + Native (8-bit) encode/decode
│   ├── ternis-core/       # Scalar reference kernel + quantizer
│   ├── ternis-verify/     # Gate A + Gate B + adversarial tests
│   └── ternis-kernels/    # Hardware backends (skeleton only in v0.1)
├── docs/
│   ├── PACKING_SPEC_V0.1.md
│   └── NUMERICAL_CONTRACT.md
└── README.md
```

## Quick Start

```bash
# Clone / copy the tree, then:
cd ternis-24
cargo test --workspace -- --nocapture
```

### Run only verification suite

```bash
cargo test -p ternis-verify -- --nocapture
```

### Run individual gates

```bash
cargo test -p ternis-verify gate_a -- --nocapture
cargo test -p ternis-verify gate_b -- --nocapture
cargo test -p ternis-verify adversarial -- --nocapture
```

## Encoding Summary

| Mode     | Bits / 4 weights | bpw  | Purpose                  |
|----------|------------------|------|--------------------------|
| Compact  | 5                | 1.25 | Bandwidth / storage      |
| Native   | 8                | 2.00 | Decode-friendly SIMD     |

- Exactly 2 non-zeros per group of 4
- 6 position pairs × 4 sign combinations = **24 states**
- Compact: continuous MSB-first bitstream, cross-byte reads required
- Native: fixed 8-bit layout with reserved-bit validation

## Numerical Contract (v0.1)

- **Per-output-channel scale** only
- Integer accumulation first (`i64` in reference), then multiply by scale
- Packed kernel must equal Independent Dense Reference with **exact equality** (no epsilon)
- See `docs/NUMERICAL_CONTRACT.md`

## Verification Gates

| Gate | Meaning                              | Status in source |
|------|--------------------------------------|------------------|
| A    | Information correctness (codec)      | Tests present    |
| B    | Numerical correctness vs dense oracle| Tests present    |
| C    | Performance (Compact vs Native)      | Not started      |

**Important**: Gate A/B are considered *passed* only after `cargo test` succeeds on real hardware. The presence of tests is necessary but not sufficient.

## Kernels (v0.1)

`ternis-kernels` currently contains only:

- `portable::PortableKernel` — scalar fallback (correct)
- Empty skeletons for AVX2 / AVX-512 / NEON / SVE / RVV

No SIMD implementation will be added until Gate A + Gate B are green.

## Relationship to NEXUS Ω

TERNIS-24 is designed as a **Compute Substrate** that can sit under the Universal Execution Substrate (UES) of NEXUS Ω, providing a portable ternary-sparse execution path for AI workloads.

## License

Apache-2.0
