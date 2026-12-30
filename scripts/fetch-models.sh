#!/usr/bin/env bash
set -euo pipefail

DEST_DIR="${1:-$(cd "$(dirname "$0")/.." && pwd)/models}"
BASE_URL="https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models"

mkdir -p "$DEST_DIR"

fetch_and_unzip() {
    local gz_name="$1"
    local out_name="${gz_name%.gz}"
    local out_path="$DEST_DIR/$out_name"
    local required="$2"

    if [[ -s "$out_path" ]]; then
        echo "Already present: $out_path"
        return 0
    fi

    echo "Downloading $gz_name..."
    local tmp_gz="$DEST_DIR/.${gz_name}.tmp"
    if curl -fL --progress-bar "$BASE_URL/$gz_name" -o "$tmp_gz"; then
        gzip -dc "$tmp_gz" > "$out_path"
        rm -f "$tmp_gz"
        echo "Extracted: $out_path ($(du -h "$out_path" | cut -f1))"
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

fetch_and_unzip "en-ru-uk.tzf.gz" required
fetch_and_unzip "silero_vad.onnx.gz" required
fetch_and_unzip "tinypar.tpar.gz" optional

echo "Done. Models in $DEST_DIR:"
ls -lh "$DEST_DIR"
