# NEXUS Ω — Phase N5-A Independent Source Audit

- **Repository:** `/home/antigravity/nexus-omega-full`
- **Audited HEAD:** `231ad51` (`main`)
- **Environment A:** Linux `6.18.65`, `x86_64`, unprivileged user (`CapEff: 0`), `/sys/fs/cgroup` read-only (`cgroup2fs`)
- **Workspaces:**
  1. Root Rust workspace (`Cargo.toml`): `ciu-spec`, `kernel`, `resources`, `isolation`, `execution`, `ternis-adapter`, `nexus-exec`
  2. Compute Rust workspace (`compute/ternis-24/Cargo.toml`): `ternis-spec`, `ternis-codec`, `ternis-core`, `ternis-kernels`, `ternis-verify`
  3. Go Control Plane (`control-plane/go.mod`): stdlib-only Go 1.24 (`cmd/nexusd`, `internal/api`, `internal/store`)

## 1. Unsafe Rust & FFI Boundary Inventory
| Crate / File | Unsafe Operations | Risk Assessment |
| :--- | :--- | :--- |
| `runtime/resources/src/lib.rs` | `openat`/`O_NOFOLLOW`, `fstat`, `geteuid`, `unlinkat`, `write_pid_to_fd`, `access` | **Medium** — guarded by fd-relative ops and `O_NOFOLLOW`; requires Env B delegated cgroup verification |
| `runtime/kernel/src/lib.rs` | `access`, `prctl(PR_SET_NO_NEW_PRIVS)`, `setrlimit`, `seccomp` BPF | **Low** — minimal syscall wrappers with error checks |
| `runtime/isolation/src/lib.rs` | `CommandExt::pre_exec` | **Medium** — must remain strictly async-signal-safe |
| `runtime/execution/src/backends/linux.rs` | `pre_exec` (`setsid`, `write_pid_to_fd`, `setrlimit`, `prctl`), `libc::kill(-pgid, sig/0)` | **Low–Medium** — zero heap alloc after fork; leader/descendant tree verified |
| `compute/ternis-24/crates/ternis-kernels/src/x86.rs` | `dot_i64_avx2` | **Low** — runtime feature-gated, verified against portable oracle |
| `compute/ternis-24/crates/ternis-kernels/src/arm.rs` | `dot_i64_neon` | **Low** — target-gated (`aarch64`), not runtime-verified on `x86_64` host |

## 2. Graded Findings
- **Critical — None in current tested code paths.** (No silent security downgrade or mock execution found in production paths.)
- **High-01:** Delegated cgroups v2 enforcement (`memory.max`, `cpu.max`, `pids.max`, `cgroup.kill`) is **NOT VERIFIED** on Env A due to read-only `/sys/fs/cgroup`. Fail-closed behavior is verified.
- **High-02:** `WASMBackend` reports `Unsupported` until `wasmtime`/`wasmer` is installed; `WindowsBackend` and `MacOSBackend` report `Unsupported` on Linux.
- **High-03:** Remote GitHub Actions CI is blocked by an account billing lock (`run 52933814569`). Local `scripts/ci_gate.sh` passes independently.
- **Medium-01:** `runtime/filesystem` and Landlock filesystem isolation are not yet wired into `LinuxNativeBackend::spawn()` as a verified enforcement layer.
- **Medium-02:** Process-group signaling (`-pgid`) does not contain a descendant that explicitly calls `setsid()` to escape its process group when delegated cgroups v2 is unavailable.
- **Medium-03:** Go control plane (`control-plane/`) uses an in-memory/file store and has no OpenTelemetry exporter or distributed scheduler/worker yet.
- **Low-01:** `Cargo.lock` shows unstaged workspace resolution diff (`M Cargo.lock`).
