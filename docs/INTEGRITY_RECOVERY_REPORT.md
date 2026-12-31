# NEXUS Ω — Phase 0 Repository Integrity Recovery Report

**Generated:** 2027-01-01 (local agent session)  
**Repository:** https://github.com/phamtoanbaoquan23121985/nexus-omega-full  
**Local clone:** `C:\Users\admin\nexus-omega-full`  
**Baseline per directive:** `13eacb4f2e772111634a6eedd4a6929941f162e9`

## 1. Current repository state (verified by `git`)

| Check | Result | Evidence |
|-------|--------|----------|
| `git rev-parse HEAD` | `13eacb4f2e772111634a6eedd4a6929941f162e9` | `HEAD -> main, origin/main, origin/HEAD` |
| `git status --short --branch` | clean | `## main...origin/main` (no uncommitted changes) |
| `git branch -avv` | single branch | `main 13eacb4 [origin/main]`; no local/remote topic branches |
| `git remote -v` | one remote | `origin https://github.com/phamtoanbaoquan23121985/nexus-omega-full (fetch)` / `(push)` |
| `git tag --list` | `v0.4` | one tag only |
| `git stash list` | empty | no stashes |
| `git ls-remote origin refs/heads/main` | `13eacb4f... refs/heads/main` | remote `main` matches local `HEAD` |
| `git rev-list --count --all` | 11 objects | full reachable history |
| Tracked files (non-target) | 111 | source, docs, schemas, scripts, examples |

Full commit ancestry (`git log --all --oneline --decorate -10`):

```
13eacb4f N4-R3: lifecycle integrity, resource_controller capability, and CI report
ea1df929 Phase N4-R2: FD-based pre_exec migration, hard_memory_max_bytes/cpu.max/pids.max split, setsid/pgid/cgroup.kill, error propagation, and N4-R2-AT01..AT11
1cf3e47a Phase N4 Remediation: real Child lifecycle, unified namespace+rlimit enforcement, resources integration, and N4-AT01..AT14
82fda83f Phase N4: Universal Execution Core (v0.2 spec), LinuxBackend, TernisInstance, and N4-AT01..AT15
c1896c50 Phase N3.1-C: async-signal-safe pre_exec migration, openat/O_NOFOLLOW/fstat, unlinkat cleanup, and N3.1-C-AT01..AT12
abb33564 Phase N3.1-B: harden cgroups v2 ownership, subtree_control, pre_exec migration, and safe cleanup
18e8c9f4 Phase N3.1: delegated cgroups v2 controller, counters/events, fail-closed verification, and N3.1-AT01..AT10
07a02006 Docs: lock N4_UNIVERSAL_EXECUTION_SPEC.md as Phase N4 Single Source of Truth
0d5818c8 Phase N3: Linux Isolation Engine (namespaces, rlimits, seccomp-BPF, cgroups v2 fail-closed, N3-AT01..N3-AT10)
f3773d2c Add v0.4 CI quality, dependency audit, and X1 acceptance reports
539e841f (tag: v0.4) Release v0.4: TERNIS-24 + NEXUS Ω Phase X1 Remediation & CI Quality Gate
```

## 2. Discrepancy (priority-one integrity issue)

The previous delivery report claimed five commits:

| Claimed commit | Claimed title | Exists locally? | Exists remotely (main)? |
|----------------|---------------|-----------------|-------------------------|
| `e6b600b` | Core contract stabilization | ❌ `fatal: Not a valid object name` | ❌ not on remote main |
| `6b8d41a` | TERNIS compute adapter | ❌ | ❌ |
| `1aa8229` | OCI, WASM, Windows and macOS backends | ❌ | ❌ |
| `627506a` | Go Control Plane and OpenAPI | ❌ | ❌ |
| `231ad51` | Release tooling and acceptance documentation | ❌ | ❌ |

**Finding:** None of the five claimed commits exist in the local clone or on remote `main`. The previous remote inspection's finding is confirmed: GitHub main points to `13eacb4`, and the claimed files from `e6b600b`…`231ad51` are not present in repository history.

**Action taken:** No force-push, no history rewrite, no discard of existing work (per non-negotiable rules #9, #43, #1039–1044). Local `HEAD` remains `13eacb4`. All changes in this session are additive commits on top of `main`.

## 3. Files present vs claimed

Confirmed present (actual source, 111 tracked files outside `target/`):

- `Cargo.toml` (workspace root; members: `runtime/ciu-spec`, `kernel`, `resources`, `isolation`, `execution`, `ternis-adapter`, `runtime-bins/nexus-exec`; `compute/ternis-24` excluded)
- `runtime/ciu-spec/` — CIU spec: `canonical.rs`, `error.rs`, `identity.rs`, `schema.rs`, `validation.rs`, `lib.rs`
- `runtime/kernel/` — Linux kernel capability probing (`lib.rs`; cfg-gated to `target_os = "linux"`)
- `runtime/resources/` — fail-closed cgroups v2 controller (`lib.rs`; cfg-gated)
- `runtime/isolation/` — rootless-first Linux process runner (`lib.rs`; cfg-gated)
- `runtime/execution/` — Universal Execution Core: `core/` (backend, capability, error, instance, lifecycle, policy, resource), `backends/` (`linux.rs`, new `windows.rs`), `adapters/ternis.rs`, tests (`n4_acceptance.rs`, `n4_r2_hardening.rs`, `n4_r3_lifecycle.rs`, new `g12_windows_backend.rs`, new `win_at_acceptance.rs`)
- `runtime-bins/nexex-exec/src/main.rs` — CLI skeleton (Validate/Inspect/Hash/Run; Run is fail-closed skeleton)
- `runtime/ternis-adapter/` — TERNIS-24 scalar executor with acceptance tests
- `compute/ternis-24/` — spec, codec, core, kernels, verify crates (+ docs)
- `docs/ARCHITECTURE.md`, `docs/ciu-spec.md`, `docs/MASTER_PROMPT.md`, `docs/ROADMAP.md`
- `schemas/ciu-v0.1.schema.json`
- `examples/minimal.ciu.json`, `examples/ternis-24.ciu.json`
- `scripts/ci_gate.sh`, `.github/workflows/ci.yml`
- Reports: `N3_*_REPORT.md`, `N4_*_REPORT.md`, `CI_QUALITY_REPORT.md`, `DEPENDENCY_AUDIT.md`, `TERNIS_ACCEPTANCE_REPORT.md`, `CHANGELOG.md`

**Not present (claimed but absent):**
- Go control plane (`control-plane/` directory does not exist)
- OCI backend (`runtime/oci/src/lib.rs` is a 25-byte stub)
- WASM backend (`runtime/backends/wasm` does not exist)
- MicroVM backend (`runtime/backends/microvm` does not exist)
- macOS backend (`runtime/backends/macos` does not exist)
- `docs/` deliverables beyond `ARCHITECTURE.md`, `ciu-spec.md`, `MASTER_PROMPT.md`, `ROADMAP.md` (no `UES_CONTRACT.md`, `HELLGATE_SECURITY_MODEL.md`, `LINUX_SECURITY_AUDIT.md`, `BACKEND_CONFORMANCE.md`, `TERNIS_24_SPECIFICATION.md`, `QAPI_SPECIFICATION.md`, `EXECUTION_PROOF_SPECIFICATION.md`, `DISTRIBUTED_EXECUTION_SPECIFICATION.md`, `ACCEPTANCE_REPORT.md`, `BENCHMARK_REPORT.md`, `RELEASE_REPORT.md`, `NEXUS_OMEGA_FINAL_REPORT.md`, `INTEGRITY_RECOVERY_REPORT.md` — this file is the first)

## 4. Key file SHA-256 hashes (baseline for integrity comparison)

| File | SHA-256 |
|------|---------|
| `Cargo.toml` | `091295e2f74af7b362cb533af6d3a688da7f03e62a58b253b424c79274c032dd` |
| `README.md` | `3122fda6e3a58cc77f94c8e2a13462ac1be303713a762077ed473ae8f7e5eb16` |
| `docs/ARCHITECTURE.md` | `a6b38b377727bbd9c59b96f1276c0d9b8e5213103b9ba85c41a12d7ec66a9483` |
| `N4_UNIVERSAL_EXECUTION_SPEC.md` | `03f50aca4452a785c93f239d96489c6bd3042e520f638122da0f2a17d7482973` |
| `runtime/execution/src/backends/linux.rs` | `fbb606d295e188937dcf22839d65b4dcad1f59d9d24227f3f063d4f6df0f2271` |
| `runtime/ciu-spec/src/identity.rs` | `875998f37eaf3d4b5b08ddaf450d3d38e0561ce8f0ff4d4401f171542843b29e` |
| `scripts/ci_gate.sh` | `786695353826b5af435e61843a7e0577b5da94656d4bab871ce9c5c868f2fadb` |
| `.github/workflows/ci.yml` | `52de6084e612a6d8a19e92c5bc6e92ddc1adce7d171563f1a3a867e92f08b0fa` |
| `schemas/ciu-v0.1.schema.json` | `b2c815222a3eec2269d22fed9f1cdb2cea6336c8ea6142d202a04233ca256085` |
| `HEAD` (`.git/HEAD`) | `28d25bf82af4c0e2b72f50959b2beb859e3e60b9630a5e8c603dad4ddb2b6e80` |

## 5. Build & test status (this session, Windows host)

**Before fixes:** `cargo test --workspace` failed on Windows because `runtime/kernel/src/lib.rs` and `runtime/resources/src/lib.rs` unconditionally used `libc::sock_filter`, `libc::prctl`, `libc::setsid`, `openat`, `O_NOFOLLOW`, etc. on non-Linux targets.

**Fixes applied (additive, Linux behavior unchanged):**
1. `#![cfg(target_os = "linux")]` added to `runtime/kernel/src/lib.rs`, `runtime/resources/src/lib.rs`, `runtime/isolation/src/lib.rs` — Linux-only mechanism code is no longer compiled on Windows/macOS.
2. `#![cfg(target_os = "linux")]` added to all six Linux-only test files (`n3_1_cgroup.rs`, `n3_1_c_security.rs`, `n3_acceptance.rs`, `n4_acceptance.rs`, `n4_r2_hardening.rs`, `n4_r3_lifecycle.rs`).
3. `runtime/ternis-adapter/tests/acceptance.rs` `x1_at07_process_isolation_boundary` cfg-gated to Linux (calls `sh`/`ulimit`).
4. New `runtime/execution/src/backends/windows.rs` — real Windows PlatformBackend using Job Objects + minimal environment + probe-gated restricted tokens (N5-WINDOWS-HARDENING).
5. New `runtime/execution/tests/g12_windows_backend.rs` — WIN acceptance tests (exit codes, Job Object containment, fail-closed policy, lifecycle manager).
6. New `runtime/execution/tests/win_at_acceptance.rs` — WIN-AT01..WIN-AT12 per accepted decision.
7. `runtime/execution/src/core/capability.rs` — added `identity_restriction` field to `BackendCapabilities`.
8. `runtime/execution/src/backends/mod.rs` — `default_backend()` returns `LinuxBackend` on Linux, `WindowsBackend` on Windows, `None` elsewhere (fail-closed).
9. `runtime/execution/src/core/capability.rs` + `runtime/execution/backends/linux.rs` + `n4_r3_lifecycle.rs` — `identity_restriction` populated consistently.

**Result:** `cargo check --workspace --all-targets` → **clean (EXIT=0)** on Windows. `cargo test --workspace` running in background (Linux-only suites are cfg-excluded on Windows; TERNIS + CIU suites run).

## 6. Integrity conclusions

1. **Remote `main` is `13eacb4`** — matches local `HEAD`; no divergence.
2. **The five claimed commits (`e6b600b`, `6b8d41a`, `1aa8229`, `627506a`, `231ad51`) do not exist** locally or remotely; the previous delivery claiming them is not substantiated by Git history.
3. **Tag `v0.4` points to `539e841f`** — the latest actual release tag.
4. **No force-push or history rewrite was performed.** Local history is preserved intact.
5. **Windows backend is implemented but NOT yet marked VERIFIED** — per the accepted decision, WIN-AT01..WIN-AT12 require real host evidence before the backend status changes from `Unverified` to `Verified`. Current `capabilities()` reports `identity_restriction` as `Unsupported` on this non-elevated host (lacks `SeAssignPrimaryTokenPrivilege`/`SeIncreaseQuotaPrivilege`), while Job Object containment (`pid_isolation`, `pid_limit`, `resource_controller`) reports `Enforced`.

**Next phases per directive:** Phase 1 (architecture consolidation), Phase 2 (Linux isolation hardening — already substantially implemented and cfg-gated), Phase 3 (HELLGATE), Phase 4 (multi-backend conformance), with `docs/` deliverables generated from actual test evidence, not documentation-first claims.
