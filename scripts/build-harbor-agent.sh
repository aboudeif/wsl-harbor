#!/usr/bin/env bash
# Build the static musl harbor-agent binaries and place them where the
# Tauri bundle expects them (src-tauri/resources/, see
# HARBOR_AGENT_RESOURCE_* in src-tauri/src/constants.rs).
# The binaries are gitignored build artifacts; CI/release build them fresh.
set -euo pipefail
cd "$(dirname "$0")/.."

rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl

cargo build --release --manifest-path crates/harbor-agent/Cargo.toml \
  --target x86_64-unknown-linux-musl
# aarch64 musl links self-contained with rust-lld (no cross gcc needed).
RUSTFLAGS="-C linker=rust-lld -C link-self-contained=yes" \
  cargo build --release --manifest-path crates/harbor-agent/Cargo.toml \
  --target aarch64-unknown-linux-musl

mkdir -p src-tauri/resources
cp crates/harbor-agent/target/x86_64-unknown-linux-musl/release/harbor-agent \
  src-tauri/resources/harbor-agent-x86_64-musl
cp crates/harbor-agent/target/aarch64-unknown-linux-musl/release/harbor-agent \
  src-tauri/resources/harbor-agent-aarch64-musl
chmod +x src-tauri/resources/harbor-agent-*-musl
ls -la src-tauri/resources/harbor-agent-*-musl
