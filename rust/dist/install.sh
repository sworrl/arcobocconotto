#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_ROOT="$(dirname "$SCRIPT_DIR")"
TARGET_DIR="${CARGO_TARGET_DIR:-$RUST_ROOT/target}/release"
ASSETS_DIR="$RUST_ROOT/crates/arco-setup/assets"

cd "$RUST_ROOT"
echo "=== Pass 1: Building release core binaries ==="
cargo build --release --workspace --exclude arco-setup

mkdir -p "$ASSETS_DIR"
for bin in arcobocconotto rgb-tray rgbctl redragon-bridge; do
    cp -f "$TARGET_DIR/$bin" "$ASSETS_DIR/$bin"
    chmod 0755 "$ASSETS_DIR/$bin"
done

echo "=== Pass 2: Building bundled installer arcobocconotto-setup ==="
cargo build --release -p arco-setup
cp -f "$TARGET_DIR/arcobocconotto-setup" "$SCRIPT_DIR/arcobocconotto-setup"
chmod 0755 "$SCRIPT_DIR/arcobocconotto-setup"

STAGE="$SCRIPT_DIR/_linux_stage"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp -f "$ASSETS_DIR"/* "$STAGE"/
cp -f "$RUST_ROOT/../pkg/tray/icon.ico" "$STAGE/arcobocconotto.ico"
tar -czf "$SCRIPT_DIR/arcobocconotto-linux-x86_64.tar.gz" -C "$STAGE" .
rm -rf "$STAGE"

if [[ "${1:-}" == "--install" ]]; then
    shift
    "$SCRIPT_DIR/arcobocconotto-setup" install --quiet "$@"
else
    echo "Built: $SCRIPT_DIR/arcobocconotto-setup"
    echo "Run:   $SCRIPT_DIR/arcobocconotto-setup install"
fi
