#!/usr/bin/env python3
"""Reproducible Linux spawn+exit latency benchmark for NEXUS Omega (zero mocks)."""
import json
import os
import platform
import statistics
import subprocess
import time
from datetime import datetime, timezone

WARMUP = 5
ITERATIONS = 30


def percentile(sorted_vals, pct):
    idx = int(round((pct / 100.0) * (len(sorted_vals) - 1)))
    return sorted_vals[max(0, min(len(sorted_vals) - 1, idx))]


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

    s = sorted(samples_ms)
    return {
        "name": name,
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


def main():
    results = {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "host": {
            "system": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
            "cpus": os.cpu_count(),
        },
        "benchmarks": [
            bench("native_true", ["/bin/true"]),
            bench("unshare_urpf_n_true", ["unshare", "-Urpf", "-n", "--", "/bin/true"]),
        ],
    }
    out_path = os.path.join(os.path.dirname(__file__), "linux_results.json")
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(results, f, indent=2)
    print(json.dumps({k: v for k, v in results.items() if k != "benchmarks"}, indent=2))
    for b in results["benchmarks"]:
        print(
            f"{b['name']}: median={b['median_ms']}ms p95={b['p95_ms']}ms "
            f"p99={b['p99_ms']}ms stddev={b['stddev_ms']}ms errors={b['errors']}"
        )


if __name__ == "__main__":
    main()
