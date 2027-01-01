#!/usr/bin/env python3
"""Reproducible Linux spawn+exit latency benchmark for NEXUS Omega (zero mocks)."""
import json
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
from datetime import datetime, timezone

WARMUP = 5
ITERATIONS = 30


def percentile(sorted_vals, pct):
    idx = int(round((pct / 100.0) * (len(sorted_vals) - 1)))
    return sorted_vals[max(0, min(len(sorted_vals) - 1, idx))]


def summarize(name, cmd, samples_ms, errors, status="PASS", error=None):
    s = sorted(samples_ms)
    entry = {
        "name": name,
        "status": status,
        "command": cmd,
        "warmup": WARMUP,
        "iterations": ITERATIONS,
        "errors": errors,
        "median_ms": round(statistics.median(s), 4),
        "p95_ms": round(percentile(s, 95), 4),
        "p99_ms": round(percentile(s, 99), 4),
        "stddev_ms": round(statistics.stdev(s), 4) if len(s) > 1 else 0.0,
        "min_ms": round(s[0], 4),
        "max_ms": round(s[-1], 4),
        "raw_ms": [round(x, 4) for x in samples_ms],
    }
    if error is not None:
        entry["error"] = error
    return entry


def blocked_entry(name, cmd, error):
    return {
        "name": name,
        "status": "BLOCKED",
        "command": cmd,
        "warmup": 0,
        "iterations": 0,
        "errors": 1,
        "median_ms": None,
        "p95_ms": None,
        "p99_ms": None,
        "stddev_ms": None,
        "min_ms": None,
        "max_ms": None,
        "raw_ms": [],
        "error": error.strip(),
    }


def bench(name, cmd):
    for _ in range(WARMUP):
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)

    samples_ms = []
    errors = 0
    for _ in range(ITERATIONS):
        t0 = time.perf_counter_ns()
        proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
        t1 = time.perf_counter_ns()
        if proc.returncode != 0:
            errors += 1
        samples_ms.append((t1 - t0) / 1_000_000.0)

    return summarize(name, cmd, samples_ms, errors, status="PASS" if errors == 0 else "ERROR")


def build_static_true(out_path):
    """Compile a minimal static /bin/true binary if gcc -static is available."""
    gcc = shutil.which("gcc")
    if not gcc:
        return False
    proc = subprocess.run(
        [gcc, "-static", "-Os", "-s", "-x", "c", "-", "-o", out_path],
        input=b"int main(void) { return 0; }\n",
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    return proc.returncode == 0 and os.path.exists(out_path)


def populate_rootfs(rootfs_dir):
    """Populate rootfs with /bin/true (static preferred, else /bin/true + runtime libs)."""
    bin_dir = os.path.join(rootfs_dir, "bin")
    os.makedirs(bin_dir, exist_ok=True)
    target_true = os.path.join(bin_dir, "true")
    if build_static_true(target_true):
        os.chmod(target_true, 0o755)
        return "static"

    shutil.copy2("/bin/true", target_true)
    for lib_src in (
        "/lib/x86_64-linux-gnu/libc.so.6",
        "/lib64/ld-linux-x86-64.so.2",
    ):
        if os.path.exists(lib_src):
            lib_dst = os.path.join(rootfs_dir, lib_src.lstrip("/"))
            os.makedirs(os.path.dirname(lib_dst), exist_ok=True)
            shutil.copy2(lib_src, lib_dst)
    return "dynamic"


def bench_runc(work_dir):
    runc_bin = "/usr/bin/runc"
    bundle_dir = os.path.join(work_dir, "runc_bundle")
    state_dir = os.path.join(work_dir, "runc_state")
    rootfs_dir = os.path.join(bundle_dir, "rootfs")
    os.makedirs(rootfs_dir, exist_ok=True)
    os.makedirs(state_dir, exist_ok=True)

    probe_cmd = [runc_bin, "--root", state_dir, "run", "-b", bundle_dir, "nexus-bench-probe"]
    if not os.path.exists(runc_bin):
        return blocked_entry("runc_true", probe_cmd, f"{runc_bin} not found")

    try:
        populate_rootfs(rootfs_dir)
        spec_proc = subprocess.run(
            [runc_bin, "spec", "--rootless"],
            cwd=bundle_dir,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        if spec_proc.returncode != 0:
            return blocked_entry(
                "runc_true",
                [runc_bin, "spec", "--rootless"],
                spec_proc.stderr or spec_proc.stdout or f"exit {spec_proc.returncode}",
            )

        config_path = os.path.join(bundle_dir, "config.json")
        with open(config_path, "r", encoding="utf-8") as f:
            cfg = json.load(f)
        cfg["process"]["args"] = ["/bin/true"]
        cfg["process"]["terminal"] = False
        cfg["root"]["readonly"] = True
        with open(config_path, "w", encoding="utf-8") as f:
            json.dump(cfg, f, indent=2)

        probe = subprocess.run(
            probe_cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=15,
            check=False,
        )
        if probe.returncode != 0:
            return blocked_entry(
                "runc_true",
                probe_cmd,
                probe.stderr or probe.stdout or f"exit {probe.returncode}",
            )

        for i in range(WARMUP):
            cmd = [runc_bin, "--root", state_dir, "run", "-b", bundle_dir, f"nexus-bench-w{i}"]
            subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)

        samples_ms = []
        errors = 0
        for i in range(ITERATIONS):
            cmd = [runc_bin, "--root", state_dir, "run", "-b", bundle_dir, f"nexus-bench-{i}"]
            t0 = time.perf_counter_ns()
            proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
            t1 = time.perf_counter_ns()
            if proc.returncode != 0:
                errors += 1
            samples_ms.append((t1 - t0) / 1_000_000.0)

        display_cmd = [runc_bin, "--root", "<temp_state>", "run", "-b", "<temp_bundle>", "<id>"]
        return summarize("runc_true", display_cmd, samples_ms, errors, status="PASS" if errors == 0 else "ERROR")
    except Exception as exc:
        return blocked_entry("runc_true", probe_cmd, str(exc))


def bench_docker(work_dir):
    docker_bin = "/usr/bin/docker"
    image_tag = "nexus-bench-true:local"
    run_cmd = [docker_bin, "run", "--rm", image_tag, "/bin/true"]
    if not os.path.exists(docker_bin):
        return blocked_entry("docker_true", run_cmd, f"{docker_bin} not found")

    ctx_dir = os.path.join(work_dir, "docker_ctx")
    os.makedirs(ctx_dir, exist_ok=True)
    built_local = False

    try:
        mode = populate_rootfs(ctx_dir)
        dockerfile_path = os.path.join(ctx_dir, "Dockerfile")
        if mode == "static":
            dockerfile = "FROM scratch\nCOPY bin/true /bin/true\nENTRYPOINT [\"/bin/true\"]\n"
        else:
            dockerfile = (
                "FROM scratch\n"
                "COPY bin/true /bin/true\n"
                "COPY lib/ /lib/\n"
                "COPY lib64/ /lib64/\n"
                "ENTRYPOINT [\"/bin/true\"]\n"
            )
        with open(dockerfile_path, "w", encoding="utf-8") as f:
            f.write(dockerfile)

        build_proc = subprocess.run(
            [docker_bin, "build", "-t", image_tag, ctx_dir],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=60,
            check=False,
        )
        if build_proc.returncode == 0:
            built_local = True
            active_image = image_tag
        else:
            pull_proc = subprocess.run(
                [docker_bin, "pull", "busybox:latest"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=60,
                check=False,
            )
            if pull_proc.returncode != 0:
                err = (
                    f"build failed: {(build_proc.stderr or build_proc.stdout).strip()}; "
                    f"pull busybox failed: {(pull_proc.stderr or pull_proc.stdout).strip()}"
                )
                return blocked_entry("docker_true", run_cmd, err)
            active_image = "busybox:latest"

        run_cmd = [docker_bin, "run", "--rm", active_image, "/bin/true"]
        probe = subprocess.run(
            run_cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=30,
            check=False,
        )
        if probe.returncode != 0:
            return blocked_entry(
                "docker_true",
                run_cmd,
                probe.stderr or probe.stdout or f"exit {probe.returncode}",
            )

        for _ in range(WARMUP):
            subprocess.run(run_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)

        samples_ms = []
        errors = 0
        for _ in range(ITERATIONS):
            t0 = time.perf_counter_ns()
            proc = subprocess.run(run_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
            t1 = time.perf_counter_ns()
            if proc.returncode != 0:
                errors += 1
            samples_ms.append((t1 - t0) / 1_000_000.0)

        return summarize("docker_true", run_cmd, samples_ms, errors, status="PASS" if errors == 0 else "ERROR")
    except Exception as exc:
        return blocked_entry("docker_true", run_cmd, str(exc))
    finally:
        if built_local:
            subprocess.run(
                [docker_bin, "rmi", "-f", image_tag],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )


def main():
    work_dir = tempfile.mkdtemp(prefix="nexus_bench_")
    try:
        benchmarks = [
            bench("native_true", ["/bin/true"]),
            bench("unshare_urpf_n_true", ["unshare", "-Urpf", "-n", "--", "/bin/true"]),
            bench_runc(work_dir),
            bench_docker(work_dir),
        ]
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)

    results = {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "host": {
            "system": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
            "cpus": os.cpu_count(),
        },
        "benchmarks": benchmarks,
    }
    out_path = os.path.join(os.path.dirname(__file__), "linux_results.json")
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(results, f, indent=2)
    print(json.dumps({k: v for k, v in results.items() if k != "benchmarks"}, indent=2))
    for b in results["benchmarks"]:
        if b["status"] == "BLOCKED":
            print(f"{b['name']}: status=BLOCKED error={b['error']}")
        else:
            print(
                f"{b['name']}: status={b['status']} median={b['median_ms']}ms "
                f"p95={b['p95_ms']}ms p99={b['p99_ms']}ms stddev={b['stddev_ms']}ms "
                f"errors={b['errors']}"
            )


if __name__ == "__main__":
    main()
