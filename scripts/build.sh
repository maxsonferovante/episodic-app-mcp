#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(dirname "$SCRIPT_DIR")"
TARGET_TRIPLE="aarch64-unknown-linux-musl"
TARGET_DIR="$ROOT_DIR/target/lambda"
ZIP_PATH="$TARGET_DIR/episodic-mcp.zip"

RUSTC_PATH="$(rustup which rustc)"
RUSTC="$RUSTC_PATH" cargo lambda build \
  --locked \
  --release \
  --target "$TARGET_TRIPLE" \
  --compiler zig \
  --output-format zip \
  --lambda-dir "$TARGET_DIR" \
  --bin bootstrap \
  --manifest-path "$ROOT_DIR/Cargo.toml"

mkdir -p "$TARGET_DIR"
test -f "$TARGET_DIR/bootstrap/bootstrap.zip"
mv "$TARGET_DIR/bootstrap/bootstrap.zip" "$ZIP_PATH"
printf 'Built %s\n' "$ZIP_PATH"
