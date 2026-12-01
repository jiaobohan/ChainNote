#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

echo "==> cargo fmt --all -- --check"
cargo fmt --all -- --check

echo "==> cargo clippy --all-targets --all-features -- -D warnings"
cargo clippy --all-targets --all-features -- -D warnings

echo "==> cargo test --all-targets"
cargo test --all-targets

echo "==> cargo build --release"
cargo build --release

echo "==> cargo test --release --test large_file"
cargo test --release --test large_file

echo "==> bash -n (packaging and helper scripts)"
while IFS= read -r script; do
    bash -n "$script"
done < <(find scripts packaging/linux -type f -name '*.sh' | sort)

echo "All quality gates passed."
