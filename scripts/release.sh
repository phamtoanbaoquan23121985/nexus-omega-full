#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"

mkdir -p "${DIST_DIR}"

echo "[release] Building Rust release binary nexus-exec..."
(cd "${ROOT_DIR}" && cargo build --release -p nexus-exec)
cp "${ROOT_DIR}/target/release/nexus-exec" "${DIST_DIR}/nexus-exec"

echo "[release] Building Go release binary nexusd..."
(cd "${ROOT_DIR}/control-plane" && go build -o "${DIST_DIR}/nexusd" ./cmd/nexusd)

echo "[release] Generating SHA256SUMS..."
(cd "${DIST_DIR}" && sha256sum nexus-exec nexusd > SHA256SUMS)

echo "[release] Generating RELEASE_MANIFEST.json..."
GIT_HEAD="$(git -C "${ROOT_DIR}" rev-parse HEAD)"
GIT_SHORT="$(git -C "${ROOT_DIR}" rev-parse --short HEAD)"
TIMESTAMP="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
RUSTC_VER="$(rustc --version)"
CARGO_VER="$(cargo --version)"
GO_VER="$(go version)"

cat > "${DIST_DIR}/RELEASE_MANIFEST.json" <<EOF
{
  "project": "nexus-omega",
  "git_head": "${GIT_HEAD}",
  "git_short": "${GIT_SHORT}",
  "built_at": "${TIMESTAMP}",
  "toolchains": {
    "rustc": "${RUSTC_VER}",
    "cargo": "${CARGO_VER}",
    "go": "${GO_VER}"
  },
  "artifacts": [
    "nexus-exec",
    "nexusd"
  ]
}
EOF

echo "[release] Done. Artifacts in ${DIST_DIR}:"
ls -lh "${DIST_DIR}"
cat "${DIST_DIR}/SHA256SUMS"
