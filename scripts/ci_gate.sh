#!/usr/bin/env bash
set -euo pipefail

echo "==> [1/6] Root workspace cargo fmt check"
cargo fmt --all -- --check

echo "==> [2/6] Root workspace cargo clippy (-D warnings)"
cargo clippy --workspace --all-targets --all-features -- -D warnings

echo "==> [3/6] Root workspace cargo test"
cargo test --workspace

echo "==> [4/6] TERNIS-24 workspace cargo fmt check"
cargo fmt --manifest-path compute/ternis-24/Cargo.toml --all -- --check

echo "==> [5/6] TERNIS-24 workspace cargo clippy (-D warnings)"
cargo clippy --manifest-path compute/ternis-24/Cargo.toml --workspace --all-targets --all-features -- -D warnings

echo "==> [6/6] TERNIS-24 workspace cargo test"
cargo test --manifest-path compute/ternis-24/Cargo.toml --workspace

echo "==> CI Quality Gate PASSED"
