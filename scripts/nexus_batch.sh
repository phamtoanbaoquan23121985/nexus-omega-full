#!/usr/bin/env bash
set -euo pipefail

# NEXUS Ω Parallel Bash Dispatcher — runs multiple commands concurrently,
# tracks exact exit codes, and emits ultra-compact output (token-efficient).
# Usage: bash scripts/nexus_batch.sh "cmd1" "cmd2" ...

export PATH="$HOME/.local/bin:/go/bin:$PATH"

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
    start_ns=$(date +%s%N)
    if bash -c "$cmd" >"$TMP_DIR/$idx.out" 2>"$TMP_DIR/$idx.err"; then
      rc=0
    else
      rc=$?
    fi
    end_ns=$(date +%s%N)
    ms=$(( (end_ns - start_ns) / 1000000 ))
    echo "$rc|$ms|$cmd" >"$TMP_DIR/$idx.meta"
  ) &
  pids+=($!)
  idx=$((idx + 1))
done

overall=0
for pid in "${pids[@]}"; do
  wait "$pid" || true
done

for ((i=0; i<idx; i++)); do
  IFS='|' read -r rc ms cmd <"$TMP_DIR/$i.meta"
  if [ "$rc" -eq 0 ]; then
    first_line=$(head -n 1 "$TMP_DIR/$i.out" | cut -c1-80)
    printf "[PASS] (%4dms) %s -> %s\n" "$ms" "$cmd" "${first_line:-ok}"
  else
    overall=1
    err_tail=$(tail -n 2 "$TMP_DIR/$i.err" "$TMP_DIR/$i.out" | tr '\n' ' ' | cut -c1-120)
    printf "[FAIL:%d] (%4dms) %s -> %s\n" "$rc" "$ms" "$cmd" "$err_tail"
  fi
done

exit "$overall"
