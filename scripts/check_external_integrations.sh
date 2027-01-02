#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.local/bin:/opt/antigravity/bin:$PATH"

echo "==> NEXUS Ω External Integrations Readiness Check"

# 1. GitHub CLI
if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  echo "[OK] GitHub CLI (gh): authenticated"
else
  echo "[WARN] GitHub CLI (gh): not authenticated"
fi

# 2. Supermemory API Key (presence only, never print value)
if test -n "${SUPERMEMORY_API_KEY:-}"; then
  echo "[OK] Supermemory (SUPERMEMORY_API_KEY): configured"
else
  echo "[UNSET] Supermemory (SUPERMEMORY_API_KEY): not set"
fi

# 3. HackerOne API (presence only, never print value)
if test -n "${HACKERONE_API_USERNAME:-}" && test -n "${HACKERONE_API_TOKEN:-}"; then
  echo "[OK] HackerOne API: configured"
else
  echo "[UNSET] HackerOne API: not set"
fi

# 4. WASM Runtime (wasmtime)
if command -v wasmtime >/dev/null 2>&1; then
  echo "[OK] WASM Runtime: $(wasmtime --version)"
else
  echo "[MISSING] WASM Runtime: wasmtime not found"
fi

# 5. Rust Execution Binary (nexus-exec)
if [ -x "./target/debug/nexus-exec" ]; then
  echo "[OK] Rust Runtime Binary: ./target/debug/nexus-exec"
else
  echo "[UNSET] Rust Runtime Binary: run 'cargo build -p nexus-exec'"
fi
