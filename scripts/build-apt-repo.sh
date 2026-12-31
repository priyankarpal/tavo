#!/usr/bin/env bash
set -euo pipefail

# Build/update a signed static APT repository from one or more .deb files.
#
# Usage:
#   ./scripts/build-apt-repo.sh <repo-dir> <deb-file> [deb-file...]
#
# Environment variables:
#   GPG_KEY_ID         GPG key ID or fingerprint used to sign Release / InRelease (required)
#   GPG_PASSPHRASE     Optional passphrase for GPG_KEY_ID (uses loopback pinentry)
#   APT_KEEP_VERSIONS  Max number of .deb versions to keep per architecture (default: 3)
#   APT_SUITE          Distribution suite/codename (default: stable)
#   APT_COMPONENT      Repository component (default: main)
#   APT_ORIGIN         Release Origin header (default: Tavo)
#   APT_LABEL          Release Label header (default: Tavo)
#   APT_BASE_URL       Public URL shown in index.html (default: https://priyankarpal.github.io/tavo)

REPO_DIR="${1:-}"
shift || true

if [[ -z "$REPO_DIR" || $# -eq 0 ]]; then
    echo "Usage: $0 <repo-dir> <deb-file> [deb-file...]" >&2
    exit 1
fi

if [[ -z "${GPG_KEY_ID:-}" ]]; then
    echo "Error: GPG_KEY_ID environment variable is required." >&2
    exit 1
fi

SUITE="${APT_SUITE:-stable}"
COMPONENT="${APT_COMPONENT:-main}"
ORIGIN="${APT_ORIGIN:-Tavo}"
LABEL="${APT_LABEL:-Tavo}"
KEEP_VERSIONS="${APT_KEEP_VERSIONS:-3}"
BASE_URL="${APT_BASE_URL:-https://priyankarpal.github.io/tavo}"
BASE_URL="${BASE_URL%/}"

for cmd in dpkg-deb dpkg-scanpackages apt-ftparchive gpg gzip; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "Error: required command '$cmd' not found." >&2
        exit 1
    fi
done

POOL_DIR="$REPO_DIR/pool/$COMPONENT/t/tavo"
mkdir -p "$POOL_DIR"

# Copy new .deb files into the pool.
for deb in "$@"; do
    if [[ ! -f "$deb" ]]; then
        echo "Error: .deb file not found: $deb" >&2
        exit 1
    fi
    cp -f "$deb" "$POOL_DIR/$(basename "$deb")"
done

# Collect present architectures and prune old versions per architecture.
declare -A ARCH_SEEN=()
for deb in "$POOL_DIR"/*.deb; do
    [[ -f "$deb" ]] || continue
    arch="$(dpkg-deb -f "$deb" Architecture)"
    ARCH_SEEN["$arch"]=1
done

ARCHS=()
for arch in "${!ARCH_SEEN[@]}"; do
    ARCHS+=("$arch")
done
IFS=$'\n' ARCHS=($(sort <<<"${ARCHS[*]}"))
unset IFS

if [[ "$KEEP_VERSIONS" =~ ^[0-9]+$ && "$KEEP_VERSIONS" -gt 0 ]]; then
    for arch in "${ARCHS[@]}"; do
        mapfile -t arch_debs < <(
            for deb in "$POOL_DIR"/*.deb; do
                [[ -f "$deb" ]] || continue
                if [[ "$(dpkg-deb -f "$deb" Architecture)" == "$arch" ]]; then
                    ver="$(dpkg-deb -f "$deb" Version)"
                    printf '%s\t%s\n' "$ver" "$deb"
                fi
            done | sort -t$'\t' -k1,1V -r | cut -f2-
        )
        if (( ${#arch_debs[@]} > KEEP_VERSIONS )); then
            for old_deb in "${arch_debs[@]:KEEP_VERSIONS}"; do
                echo "Pruning old package: $(basename "$old_deb")"
                rm -f "$old_deb"
            done
        fi
    done
fi

# Rebuild Packages / Packages.gz for each architecture.
rm -rf "$REPO_DIR/dists/$SUITE"
for arch in "${ARCHS[@]}"; do
    bin_dir="$REPO_DIR/dists/$SUITE/$COMPONENT/binary-$arch"
    mkdir -p "$bin_dir"
    (
        cd "$REPO_DIR"
        dpkg-scanpackages --multiversion --arch "$arch" "pool/$COMPONENT" > "dists/$SUITE/$COMPONENT/binary-$arch/Packages"
        gzip -9 -c "dists/$SUITE/$COMPONENT/binary-$arch/Packages" > "dists/$SUITE/$COMPONENT/binary-$arch/Packages.gz"
    )
done

# Generate Release file.
RELEASE_FILE="$REPO_DIR/dists/$SUITE/Release"
apt-ftparchive \
    -o "APT::FTPArchive::Release::Origin=$ORIGIN" \
    -o "APT::FTPArchive::Release::Label=$LABEL" \
    -o "APT::FTPArchive::Release::Suite=$SUITE" \
    -o "APT::FTPArchive::Release::Codename=$SUITE" \
    -o "APT::FTPArchive::Release::Architectures=${ARCHS[*]}" \
    -o "APT::FTPArchive::Release::Components=$COMPONENT" \
    -o "APT::FTPArchive::Release::Description=APT repository for Tavo" \
    release "$REPO_DIR/dists/$SUITE" > "$RELEASE_FILE"

# Sign Release -> Release.gpg (detached) and InRelease (clearsigned).
GPG_ARGS=(--batch --yes --armor -u "$GPG_KEY_ID")
if [[ -n "${GPG_PASSPHRASE:-}" ]]; then
    GPG_ARGS+=(--pinentry-mode loopback --passphrase "$GPG_PASSPHRASE")
fi

gpg "${GPG_ARGS[@]}" --detach-sign -o "$REPO_DIR/dists/$SUITE/Release.gpg" "$RELEASE_FILE"
gpg "${GPG_ARGS[@]}" --clearsign -o "$REPO_DIR/dists/$SUITE/InRelease" "$RELEASE_FILE"

# Export binary public keyring for /etc/apt/keyrings/tavo.gpg.
gpg --batch --yes --export -o "$REPO_DIR/tavo.gpg" "$GPG_KEY_ID"

# Ensure GitHub Pages serves dotfiles/raw files cleanly without Jekyll.
touch "$REPO_DIR/.nojekyll"

# Write a one-line APT installer script served at ${BASE_URL}/install.sh.
cat > "$REPO_DIR/install.sh" <<EOF
#!/bin/sh
set -eu

mkdir -p /etc/apt/keyrings
curl -fsSL "${BASE_URL}/tavo.gpg" | tee /etc/apt/keyrings/tavo.gpg > /dev/null
echo "deb [signed-by=/etc/apt/keyrings/tavo.gpg] ${BASE_URL} ${SUITE} ${COMPONENT}" > /etc/apt/sources.list.d/tavo.list
apt-get update
apt-get install -y tavo
EOF
chmod 0755 "$REPO_DIR/install.sh"

# Write a minimal landing page with install instructions.
cat > "$REPO_DIR/index.html" <<EOF
<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Tavo APT Repository</title>
  <style>
    body { font-family: system-ui, sans-serif; max-width: 720px; margin: 3rem auto; padding: 0 1rem; line-height: 1.6; }
    pre { background: #1e1e1e; color: #f5f5f5; padding: 1rem; border-radius: 6px; overflow-x: auto; }
  </style>
</head>
<body>
  <h1>Tavo APT Repository</h1>
  <p>Install Tavo on Debian/Ubuntu:</p>
  <pre><code>curl -fsSL ${BASE_URL}/install.sh | sudo sh</code></pre>
</body>
</html>
EOF

echo "APT repository updated at $REPO_DIR (suite: $SUITE, component: $COMPONENT, archs: ${ARCHS[*]})"
