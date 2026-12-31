#!/usr/bin/env bash
set -euo pipefail

MODEL_DIR="${1:-}"
VERSION="${TAVO_VERSION:-0.1.3}"
ARCH="$(dpkg --print-architecture)"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
STAGE_DIR="$ROOT_DIR/target/deb/tavo_${VERSION}_${ARCH}"
BIN_PATH="$ROOT_DIR/target/release/tavo"

if [[ ! -x "$BIN_PATH" ]]; then
    echo "Release binary not found at $BIN_PATH. Run: cargo build --release" >&2
    exit 1
fi

if [[ -z "$MODEL_DIR" || ! -d "$MODEL_DIR" ]]; then
    echo "Usage: $0 <path-to-decompressed-model-dir>" >&2
    echo "Expected directory containing *.tzf and silero_vad.onnx (optional *.tpar)." >&2
    exit 1
fi

rm -rf "$STAGE_DIR"
mkdir -p \
    "$STAGE_DIR/DEBIAN" \
    "$STAGE_DIR/usr/bin" \
    "$STAGE_DIR/usr/lib/tavo/models" \
    "$STAGE_DIR/etc/udev/rules.d" \
    "$STAGE_DIR/etc/modules-load.d" \
    "$STAGE_DIR/usr/lib/systemd/user"

install -m 0755 "$BIN_PATH" "$STAGE_DIR/usr/bin/tavo"
install -m 0644 "$ROOT_DIR/packaging/deb/70-tavo-uinput.rules" "$STAGE_DIR/etc/udev/rules.d/70-tavo-uinput.rules"
install -m 0644 "$ROOT_DIR/packaging/deb/tavo-uinput.conf" "$STAGE_DIR/etc/modules-load.d/tavo-uinput.conf"
install -m 0644 "$ROOT_DIR/packaging/deb/tavo.service" "$STAGE_DIR/usr/lib/systemd/user/tavo.service"

cp -a "$MODEL_DIR"/* "$STAGE_DIR/usr/lib/tavo/models/"
chmod 0644 "$STAGE_DIR/usr/lib/tavo/models/"*

sed "s/^Architecture: .*/Architecture: ${ARCH}/; s/^Version: .*/Version: ${VERSION}/" \
    "$ROOT_DIR/packaging/deb/control" > "$STAGE_DIR/DEBIAN/control"
install -m 0755 "$ROOT_DIR/packaging/deb/postinst" "$STAGE_DIR/DEBIAN/postinst"
install -m 0755 "$ROOT_DIR/packaging/deb/prerm" "$STAGE_DIR/DEBIAN/prerm"
install -m 0755 "$ROOT_DIR/packaging/deb/postrm" "$STAGE_DIR/DEBIAN/postrm"

OUT_DEB="$ROOT_DIR/target/deb/tavo_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$STAGE_DIR" "$OUT_DEB"
echo "Built $OUT_DEB"
