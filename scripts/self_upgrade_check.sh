#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export PATH="$HOME/.local/bin:$PATH"

echo "==> [1/4] Toolchain & Runtime Check"
rustc --version
go version
node --version
if command -v wasmtime >/dev/null 2>&1; then
  wasmtime --version
else
  echo "WARN: wasmtime not found on PATH"
fi

echo "==> [2/4] Core Verification Gate (Rust + Go + Schemas)"
bash scripts/verify_all.sh

echo "==> [3/4] Web Command Center Build"
npm --prefix web run build

echo "==> [4/4] Self-Upgrade Gate: PASS"
