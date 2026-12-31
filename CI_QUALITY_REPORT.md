# CI Quality Report — NEXUS Ω v0.4

**Date:** 2026-12-31  
**Verdict:** **ZERO-WARNING CI VERIFIED**  
*(Note: This status is strictly separate from **TERNIS-24 PHASE X1 ACCEPTED**; see `TERNIS_ACCEPTANCE_REPORT.md`.)*

## Gate Summary

| # | Workspace | Command | Exit Code | Warnings | Result |
|---:|---|---|---:|---:|---|
| 1 | Root (`nexus-omega-full`) | `cargo fmt --all -- --check` | 0 | 0 | PASS |
| 2 | Root (`nexus-omega-full`) | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 | 0 | PASS |
| 3 | Root (`nexus-omega-full`) | `cargo test --workspace` | 0 | 0 | PASS (11/11) |
| 4 | TERNIS-24 (`compute/ternis-24`) | `cargo fmt --manifest-path compute/ternis-24/Cargo.toml --all -- --check` | 0 | 0 | PASS |
| 5 | TERNIS-24 (`compute/ternis-24`) | `cargo clippy --manifest-path compute/ternis-24/Cargo.toml --workspace --all-targets --all-features -- -D warnings` | 0 | 0 | PASS |
| 6 | TERNIS-24 (`compute/ternis-24`) | `cargo test --manifest-path compute/ternis-24/Cargo.toml --workspace` | 0 | 0 | PASS (36/36) |

**Script:** `scripts/ci_gate.sh` (invoked by `.github/workflows/ci.yml`)

## Test Breakdown

| Workspace | Crate | Passed | Failed | Ignored |
|---|---|---:|---:|---:|
| Root | `ciu-spec` | 3 | 0 | 0 |
| Root | `nexus-exec` | 0 | 0 | 0 |
| Root | `ternis-adapter` (`tests/acceptance.rs`) | 8 | 0 | 0 |
| TERNIS-24 | `ternis-codec` | 5 | 0 | 0 |
| TERNIS-24 | `ternis-core` | 2 | 0 | 0 |
| TERNIS-24 | `ternis-kernels` | 4 | 0 | 0 |
| TERNIS-24 | `ternis-spec` | 3 | 0 | 0 |
| TERNIS-24 | `ternis-verify` | 22 | 0 | 0 |
| **Total** | | **47** | **0** | **0** |

## Lint Suppression Justification

No crate-wide `#[allow(warnings)]` is used anywhere in either workspace. Exactly **one** narrow suppression exists:

- `compute/ternis-24/crates/ternis-codec/src/compact.rs`: `#[allow(clippy::unusual_byte_groupings)]` on `STATE_ID_TO_NATIVE` only, to preserve visual alignment with the locked Native 8-bit layout `POS (7-5) | RSV (4-3) | S1 (2) | S2 (1) | RSV (0)`.
