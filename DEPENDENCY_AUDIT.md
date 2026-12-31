# Dependency Audit — NEXUS Ω v0.4

**Date:** 2026-12-31

## 1. Unused Direct Dependencies

- **Root workspace (`nexus-omega-full`):** None. (`anyhow` and `tracing` were removed from `Cargo.toml` and `runtime-bins/nexus-exec/Cargo.toml`.)
- **TERNiS-24 workspace (`compute/ternis-24`):** None. (`anyhow` removed from root manifest; `ternis-codec` removed from `ternis-core` and moved to `[dev-dependencies]` in `ternis-verify`; `ternis-core` removed from `ternis-kernels` and `ternis-verify`.)

## 2. Duplicate Dependency Versions (`cargo tree --duplicates`)

### Root workspace (`nexus-omega-full`)
Only one compile-time (proc-macro) duplicate exists:
- `syn v2.0.119` — pulled by `thiserror-impl v1.0.69` (`thiserror v1.0.69`)
- `syn v3.0.14` — pulled by `clap_derive v4.6.9` and `serde_derive v1.0.230`

**Impact:** Compile-time proc-macro only. Zero runtime binary bloat and zero runtime attack surface. Upgrading `thiserror` from `1.0` to `2.0` would unify `syn`, which is optional and left for a future major bump to stay minimal.

### TERNIS-24 workspace (`compute/ternis-24`)
- **0 duplicates** (`cargo tree --manifest-path compute/ternis-24/Cargo.toml --workspace --duplicates` returned `nothing to print`).

## 3. TERNIS-24 Dependency Tree Summary

- `ternis-spec`: `thiserror v1.0.69` (only external dep)
- `ternis-codec`: `ternis-spec`, `thiserror v1.0.69`
- `ternis-core`: `ternis-spec`, `thiserror v1.0.69`
- `ternis-kernels`: `ternis-spec` (dev: `ternis-codec`)
- `ternis-verify`: `ternis-spec` (dev: `ternis-codec`)

No networking, filesystem, or unsafe third-party runtime crates exist in `compute/ternis-24`.
