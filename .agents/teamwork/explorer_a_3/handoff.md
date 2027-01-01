# Explorer A3 Handoff Report — TERNIS-24, Higher-Level Subsystems & Host Environment Audit

**Core Finding**: `compute/ternis-24/` is a self-contained 5-crate Rust workspace with no integration into the root workspace or `ComputeBackend`. Outside of `runtime-bins/nexus-exec` (a 4-command CLI skeleton) and an empty `runtime/oci` stub, none of the higher-level subsystems requested in `ORIGINAL_REQUEST.md` §§8–20 (Go control plane, OpenAPI, DB, supervisor, OBSIDIAN, WASM, Windows/macOS, full `nexus` CLI, benchmarks, packaging) exist. On the host, `rustc 1.100.0`, `cargo 1.100.0`, `go 1.24.3`, `runc`, `docker`, and rootless `unshare -Ur` are available, while `wasmtime`, `wasmer`, `crun`, `podman`, and writable delegated cgroups v2 are unavailable.

## 1. Observation

### 1.1 `compute/ternis-24/` Workspace
- Manifest: `compute/ternis-24/Cargo.toml` (lines 1–22), independent Cargo workspace (`resolver = "2"`, `edition = "2021"`, `license = "Apache-2.0"`, `[workspace.dependencies] thiserror = "1.0"`, `[profile.release] lto = true, codegen-units = 1`).
- Members (5 crates, no binaries, 2 examples in `ternis-kernels`):
  1. `crates/ternis-spec` — `src/{lib,ir,state,errors}.rs`
  2. `crates/ternis-codec` — `src/{lib,bitstream,compact,native}.rs`
  3. `crates/ternis-core` — `src/{lib,quantizer,scalar}.rs`
  4. `crates/ternis-verify` — `src/lib.rs` (depends on `ternis-spec`; dev-dep `ternis-codec`)
  5. `crates/ternis-kernels` — `src/{lib,portable,fused,x86,arm,riscv}.rs`, `examples/{bench_compact_vs_native,end_to_end}.rs`. `Cargo.toml:6` description states: `"TERNIS-24 hardware kernels (AVX2/NEON/SVE/RVV) — skeleton only in v0.1"`.
- Tests exist inside `ternis-codec/src/compact.rs` and `ternis-verify/src/lib.rs` (verified via `rg`), and `scripts/ci_gate.sh:13-20` runs `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and `cargo test --workspace` on `compute/ternis-24/Cargo.toml`.

### 1.2 Existing Higher-Level Directories & Files
- `control-plane/`: empty directory.
- `bins/`: empty directory.
- `tests/`: empty directory.
- `runtime-bins/nexus-exec/`: `Cargo.toml` (depends on `ciu-spec`, `clap`, `serde_json`, `tracing-subscriber`) and `src/main.rs` (95 lines). Exposes 4 subcommands: `validate`, `inspect`, `hash`, `run`. `run` (`src/main.rs:79-87`) prints `"Remaining stages (Namespace, FS, Seccomp, Exec) not yet implemented in M1"` and exits with code `2`.
- `runtime/oci/`: contains only `Cargo.toml` and `src/lib.rs` (stub).
- `schemas/`: contains only `ciu-v0.1.schema.json` (7691 bytes). No OpenAPI specification.
- `scripts/`: contains only `ci_gate.sh` (767 bytes). No packaging, install, uninstall, or service scripts.
- `docs/`: contains `ARCHITECTURE.md`, `MASTER_PROMPT.md`, `ROADMAP.md`, `ciu-spec.md`.
- `examples/`: contains `minimal.ciu.json`, `ternis-24.ciu.json`.
- `rg -in 'obsidian|openapi|wasmtime|wasmer|oci|runc|windows|macos|sqlite|postgres'` across `runtime/`, `runtime-bins/`, `compute/ternis-24/`, `scripts/` returned zero implementations for OBSIDIAN, OpenAPI, WASM, Windows, macOS, SQLite, or Postgres.

### 1.3 Host Environment Probe (Read-Only)
Command output (exit code 0):
- Kernel/OS: `Linux devbox 6.18.65 #1-DevBox SMP PREEMPT_DYNAMIC @1795419406 x86_64 x86_64 x86_64 GNU/Linux`
- User: `uid=1001(antigravity) gid=1001(antigravity) groups=1001(antigravity),27(sudo),990(docker)`
- Toolchains: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0 (3acc79c0c 2026-11-05)`, `go version go1.24.3 linux/amd64`
- External runtimes: `runc: /usr/bin/runc`, `docker: /usr/bin/docker`, `crun: missing`, `podman: missing`, `wasmtime: missing`, `wasmer: missing`
- Cgroups v2: `dr-xr-xr-x 10 root root 0 Dec 31 06:11 /sys/fs/cgroup`, `none on /sys/fs/cgroup type cgroup2 (rw,relatime)`, controllers: `cpuset cpu io memory hugetlb pids`
- Rootless user namespace: `unshare -Ur true` → `unshare -Ur: OK`
- Resources: `overlay 98G 9.5G 84G 11% /`, `4` CPU cores, `15Gi` RAM (`14Gi` available), `8.0Gi` swap

## 2. Logic Chain
1. Because `compute/ternis-24/Cargo.toml` is a separate workspace and `runtime-bins/nexus-exec` only depends on `ciu-spec`, TERNIS-24 is not yet wired into a `ComputeBackend` adapter.
2. Because `control-plane/`, `bins/`, and `tests/` are empty, and `rg` found no matches for `obsidian`, `openapi`, `wasmtime`, `wasmer`, `sqlite`, or `postgres`, sections 8–20 are almost entirely unimplemented.
3. Because `runc` and `docker` are installed and `go 1.24.3` + `rustc 1.100.0` are installed, OCI adapter development, Go control plane development, and Rust runtime/TERNIS integration are all unblocked locally.
4. Because `wasmtime`/`wasmer` are missing and `/sys/fs/cgroup` is owned by `root:root` with mode `0555` (`dr-xr-xr-x`), WASM runtime execution and unprivileged delegated cgroup v2 tests cannot run on this host without additional setup/delegation.

## 3. Caveats
- Did not inspect `runtime/execution/` or `runtime/resources/` in detail (covered by Explorers A1/A2).
- Did not execute `runc --version` or `docker info` or verify whether `sudo` works non-interactively for cgroup delegation.
- Did not run `scripts/ci_gate.sh` (assumed to match `ORIGINAL_REQUEST.md` context line 1165).

## 4. Conclusion — Gap Summary vs `ORIGINAL_REQUEST.md` §§8–20

| Section | Area | Status | Key Gap |
|---|---|---|---|
| §8 | OCI Backend | Stub only | `runtime/oci` is an empty stub; `runc` is available on host to build a real adapter |
| §9 | WASM Backend | Not implemented | No crate/adapter; `wasmtime`/`wasmer` not installed on host |
| §10 | Windows & macOS Backends | Not implemented | Only mentioned in a comment in `runtime/execution/src/core/backend.rs:32` |
| §11 | Go Control Plane & OpenAPI | Not implemented | `control-plane/` is empty; no OpenAPI spec (`go 1.24.3` is installed) |
| §12 | Control Plane Database | Not implemented | No SQLite/Postgres schema, migrations, or store |
| §13 | Supervisor & Recovery | Not implemented | No supervisor daemon or reconciliation loop |
| §14 | OBSIDIAN Artifact Protection | Not implemented | No crate or implementation found |
| §15 | Execution Proof & Auditability | Partial/Not integrated | No unified JSON proof record distinguishing all 6 states |
| §16 | Independent Acceptance Suite | Partial | `tests/` is empty; existing tests live inside crate `tests/` and `src/` |
| §17 | Benchmark Suite | Minimal | Only `ternis-kernels/examples/bench_compact_vs_native.rs` exists |
| §18 | Build, Packaging & Install | Not implemented | Only `scripts/ci_gate.sh` exists; no installers, service units, SBOM, or release manifest |
| §19 | `nexus` CLI | Skeleton | `runtime-bins/nexus-exec` only has `validate`, `inspect`, `hash`, and stub `run` (missing 12+ required commands) |
| §20 | Documentation | Partial | Only 4 docs exist (`ARCHITECTURE.md`, `MASTER_PROMPT.md`, `ROADMAP.md`, `ciu-spec.md`); 10+ required docs missing |

## 5. Verification Method
- Re-list directories: `ls -la control-plane bins tests runtime/oci schemas scripts docs`
- Re-check TERNIS-24 workspace: `cat compute/ternis-24/Cargo.toml` and `find compute/ternis-24/crates -type f`
- Re-run host probe: `uname -a; id; rustc --version; cargo --version; go version; which runc crun docker podman wasmtime wasmer; ls -ld /sys/fs/cgroup; cat /sys/fs/cgroup/cgroup.controllers; unshare -Ur true`
- Invalidation condition: any new commit adding crates under `control-plane/`, `runtime/`, or `bins/`, or installing `wasmtime`/`wasmer` or delegating a writable cgroup v2 subtree to UID 1001.
