#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.local/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> NEXUS Ω Real-Time Bottleneck & Latency Profiler"

measure_ms() {
  local label="$1"
  shift
  local start_ns end_ns elapsed_ms
  start_ns=$(date +%s%N)
  "$@" >/dev/null 2>&1
  end_ns=$(date +%s%N)
  elapsed_ms=$(( (end_ns - start_ns) / 1000000 ))
  printf "  %-32s %6d ms\n" "$label" "$elapsed_ms"
}

measure_ms "1. Local nexusd (/v1/health)" curl -fsS http://127.0.0.1:8080/v1/health
measure_ms "2. Rust nexus-exec (capabilities)" ./target/release/nexus-exec capabilities
measure_ms "3. WASM (wasmtime ok.wat)" wasmtime run -W max-memory-size=65536 schemas/examples/wasm-ok.wat
measure_ms "4. CF Tunnel (/v1/health)" curl -fsS https://closer-poker-elvis-bin.trycloudflare.com/v1/health

echo "==> Bottleneck profiling complete (real measurements, zero mocks)."
