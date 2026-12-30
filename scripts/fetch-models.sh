#!/usr/bin/env bash
set -euo pipefail

DEST_DIR="${1:-$(cd "$(dirname "$0")/.." && pwd)/models}"
HF_REV="0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239"
BASE_URL="https://huggingface.co/TelegramMessenger/TinyASR/resolve/${HF_REV}/models"

mkdir -p "$DEST_DIR"

verify_sha256() {
    local file_path="$1"
    local expected="$2"
    local actual
    actual="$(sha256sum "$file_path" | awk '{print $1}')"
    if [[ "$actual" != "$expected" ]]; then
        echo "ERROR: SHA-256 mismatch for $file_path" >&2
        echo "  expected: $expected" >&2
        echo "  actual:   $actual" >&2
        return 1
    fi
}

fetch_and_unzip() {
    local gz_name="$1"
    local expected_sha="$2"
    local out_name="${gz_name%.gz}"
    local out_path="$DEST_DIR/$out_name"
    local required="$3"

    if [[ -s "$out_path" ]]; then
        verify_sha256 "$out_path" "$expected_sha"
        echo "Verified (already present): $out_path"
        return 0
    fi

    echo "Downloading $gz_name (rev ${HF_REV:0:8})..."
    local tmp_gz="$DEST_DIR/.${gz_name}.tmp"
    if curl -fL --progress-bar "$BASE_URL/$gz_name" -o "$tmp_gz"; then
        gzip -dc "$tmp_gz" > "$out_path"
        rm -f "$tmp_gz"
        verify_sha256 "$out_path" "$expected_sha"
        echo "Extracted & verified: $out_path ($(du -h "$out_path" | cut -f1))"
    else
        rm -f "$tmp_gz"
        if [[ "$required" == "required" ]]; then
            echo "ERROR: failed to download required model $gz_name" >&2
            return 1
        else
            echo "Warning: optional model $gz_name unavailable; skipping."
        fi
    fi
}

fetch_and_unzip "en-ru-uk.tzf.gz" "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69" required
fetch_and_unzip "silero_vad.onnx.gz" "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31" required
fetch_and_unzip "tinypar.tpar.gz" "0a1d94dd4580a67ba3a38946ff66681e2640bf02e411604410a12b6103896ac9" optional

echo "Done. Models in $DEST_DIR:"
ls -lh "$DEST_DIR"
