#!/usr/bin/env bash
set -euo pipefail

# NEXUS Ω Distributed-Centralized Agent Team Dispatcher
# Usage: bash scripts/nexus_team_dispatch.sh "role1:cmd1" "role2:cmd2" ...

export PATH="$HOME/.local/bin:/go/bin:$PATH"
BOARD_FILE="${NEXUS_TEAM_BOARD:-/tmp/nexus_team_board.jsonl}"
TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT

if [ "$#" -eq 0 ]; then
  echo "Usage: $0 \"role:cmd\" ..." >&2
  exit 1
fi

pids=()
idx=0
for spec in "$@"; do
  role="${spec%%:*}"
  cmd="${spec#*:}"
  (
    start_ns=$(date +%s%N)
    if timeout "${NEXUS_BASH_TIMEOUT:-30}" bash -c "$cmd" >"$TMP_DIR/$idx.out" 2>"$TMP_DIR/$idx.err"; then
      rc=0
    else
      rc=$?
    fi
    end_ns=$(date +%s%N)
    ms=$(( (end_ns - start_ns) / 1000000 ))
    out_line=$(head -n 1 "$TMP_DIR/$idx.out" 2>/dev/null | tr -d '"' | cut -c1-80)
    printf '{"ts":"%s","role":"%s","rc":%d,"ms":%d,"out":"%s"}\n' \
      "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$role" "$rc" "$ms" "${out_line:-ok}" >"$TMP_DIR/$idx.json"
  ) &
  pids+=($!)
  idx=$((idx + 1))
done

for pid in "${pids[@]}"; do
  wait "$pid" || true
done

overall=0
for ((i=0; i<idx; i++)); do
  cat "$TMP_DIR/$i.json" >>"$BOARD_FILE"
  cat "$TMP_DIR/$i.json"
  if grep -q '"rc":0' "$TMP_DIR/$i.json"; then
    :
  else
    overall=1
  fi
done

exit "$overall"
