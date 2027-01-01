# Linux Spawn+Exit Latency Benchmark Report

**Date (UTC):** `2027-01-01T04:37:37.131749+00:00`  
**Harness:** `benchmarks/measure_linux.py`  
**Raw Data:** `benchmarks/linux_results.json`

## Host Metadata

| Field | Value |
|-------|-------|
| System | `Linux` |
| Kernel Release | `6.18.65` |
| Architecture | `x86_64` |
| CPUs | `4` |
| `runc` | `/usr/bin/runc` 1.5.3 (spec 1.3.0) |
| `docker` | `/usr/bin/docker` 29.10.0 (overlayfs, systemd cgroup v2) |

## Methodology

- **Workload:** `/bin/true` (spawn + exit).
- **Warmup:** `5` iterations per benchmark (discarded).
- **Measured Iterations:** `30` iterations per benchmark using `time.perf_counter_ns()`.
- **Rootless `runc` Bundle:** Generated via `/usr/bin/runc spec --rootless` with `process.args = ["/bin/true"]`, `process.terminal = false`, `root.readonly = true`, and a temp `--root` state directory.
- **Docker Image:** Minimal local `FROM scratch` image (`nexus-bench-true:local`) containing `/bin/true` (statically compiled via `gcc -static -Os -s` if available, else `/bin/true` + `libc.so.6` + `ld-linux-x86-64.so.2`). Temp image is removed after measurement.
- **No Mocks:** Every number is a direct wall-clock measurement of the real binary/runtime. Any failure is recorded honestly as `BLOCKED`.

## Results

| Benchmark | Command | Status | Median (ms) | p95 (ms) | p99 (ms) | Stddev (ms) | Min (ms) | Max (ms) | Errors |
|-----------|---------|--------|-------------|----------|----------|-------------|----------|----------|--------|
| `native_true` | `/bin/true` | `PASS` | `2.1868` | `2.3193` | `2.4362` | `0.0984` | `2.0024` | `2.4362` | `0` |
| `unshare_urpf_n_true` | `unshare -Urpf -n -- /bin/true` | `PASS` | `6.138` | `9.7773` | `10.3835` | `1.2094` | `5.494` | `10.3835` | `0` |
| `runc_true` | `/usr/bin/runc --root <temp_state> run -b <temp_bundle> <id>` | `PASS` | `41.7339` | `48.6538` | `54.4057` | `3.3808` | `38.6998` | `54.4057` | `0` |
| `docker_true` | `/usr/bin/docker run --rm nexus-bench-true:local /bin/true` | `PASS` | `617.103` | `746.752` | `1002.7846` | `80.5395` | `561.0926` | `1002.7846` | `0` |

## Blocked Items

None. All four benchmarks executed cleanly with `0` errors.

## Caveats

- These figures measure **spawn+exit latency** of a trivial `/bin/true` workload on this specific devbox host (`Linux 6.18.65 x86_64`, 4 CPUs).
- `unshare_urpf_n_true` creates user/pid/mount/net namespaces only; it does **not** perform full OCI rootfs lifecycle, image layering, seccomp profiles, cgroup accounting, or daemon IPC like `dockerd` / `containerd`.
- Therefore, these numbers are **baselines**, not a claim of superiority over Docker for full container workloads.

## Reproduce

```bash
python3 benchmarks/measure_linux.py
```
