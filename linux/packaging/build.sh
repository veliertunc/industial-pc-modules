#!/usr/bin/env bash
# Build the daemons and .deb packages (run on Linux x86_64, or set TARGET for cross builds).
#   ./build.sh                      -> linux/target/release/ipc-* and linux/target/debian/*.deb
#   TARGET=x86_64-unknown-linux-gnu ./build.sh
set -euo pipefail
cd "$(dirname "$0")/.."
TARGET_ARGS=()
[[ -n "${TARGET:-}" ]] && TARGET_ARGS=(--target "$TARGET")

cargo test --workspace --quiet
cargo build --release --workspace "${TARGET_ARGS[@]}"

if ! command -v cargo-deb >/dev/null; then
  echo "installing cargo-deb"; cargo install cargo-deb --locked
fi
for c in ipc-sysmond ipc-iod ipc-agentd; do
  cargo deb -p "$c" --no-build "${TARGET_ARGS[@]}"
done
ls -l target/debian/ 2>/dev/null || ls -l target/*/debian/
