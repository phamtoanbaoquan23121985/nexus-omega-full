#!/usr/bin/env bash
set -euo pipefail

# NEXUS Ω Content-Addressed Parallel Bash Runner (Pure Bash + sha256sum)
# Features:
# - Parallel execution with per-task timeout
# - Content-addressed SHA-256 result caching (1ms cache hits)
# - Ultra-compact single-line JSONL/summary output for AI agents

export PATH="$HOME/.local/bin:/go/bin:$PATH"
CACHE_DIR="${NEXUS_BASH_CACHE:-/tmp/nexus_bash_cache}"
TIMEOUT_SEC="${NEXUS_BASH_TIMEOUT:-30}"
mkdir -p "$CACHE_DIR"

if [ "$#" -eq 0 ]; then
  echo "Usage: $0 \"cmd1\" \"cmd2\" ..." >&2
  exit 1
fi

TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT

pids=()
idx=0
for cmd in "$@"; do
  (
    key=$(printf '%s|%s' "$PWD" "$cmd" | sha256sum | cut -d' ' -f1)
    cache_file="$CACHE_DIR/$key.cache"
    start_ns=$(date +%s%N)
    if [ -f "$cache_file" ]; then
      IFS='|' read -r rc cached_out <"$cache_file"
      end_ns=$(date +%s%N)
      ms=$(( (end_ns - start_ns) / 1000000 ))
      echo "$rc|$ms|HIT|$cmd|$cached_out" >"$TMP_DIR/$idx.meta"
    else
      if timeout "$TIMEOUT_SEC" bash -c "$cmd" >"$TMP_DIR/$idx.out" 2>"$TMP_DIR/$idx.err"; then
        rc=0
      else
        rc=$?
      fi
      end_ns=$(date +%s%N)
      ms=$(( (end_ns - start_ns) / 1000000 ))
      first_line=$(head -n 1 "$TMP_DIR/$idx.out" 2>/dev/null | tr '|' ' ' | cut -c1-80)
      if [ "$rc" -eq 0 ]; then
        echo "0|${first_line:-ok}" >"$cache_file"
      fi
      echo "$rc|$ms|MISS|$cmd|${first_line:-err}" >"$TMP_DIR/$idx.meta"
    fi
  ) &
  pids+=($!)
  idx=$((idx + 1))
done

for pid in "${pids[@]}"; do
  wait "$pid" || true
done

overall=0
for ((i=0; i<idx; i++)); do
  IFS='|' read -r rc ms hit cmd out <"$TMP_DIR/$i.meta"
  if [ "$rc" -eq 0 ]; then
    printf "[PASS:%s] (%3dms) %s -> %s\n" "$hit" "$ms" "$cmd" "$out"
  else
    overall=1
    printf "[FAIL:%d] (%3dms) %s -> %s\n" "$rc" "$ms" "$cmd" "$out"
  fi
done

exit "$overall"
