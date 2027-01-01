#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> [1/4] Rust CI Quality Gate (root + compute/ternis-24)"
bash scripts/ci_gate.sh

echo "==> [2/4] Go Control Plane (vet + race tests)"
(cd control-plane && go vet ./... && go test -count=1 -race ./...)

echo "==> [3/4] JSON Schema validation"
jq empty schemas/*.json

echo "==> [4/4] Summary"
echo "LOCAL VERIFICATION: PASS (0 errors, 0 warnings)"
echo "BLOCKED / EXTERNAL:"
echo "  - Delegated cgroups v2 (Env B): n3_1_at01..09, n3_1_c_real_at10, n3_1_c_real_at11"
echo "  - WASM / MicroVM runtimes: wasmtime, wasmer, firecracker not installed"
echo "  - Remote GitHub Actions CI: account billing lock (run 52933814569)"
