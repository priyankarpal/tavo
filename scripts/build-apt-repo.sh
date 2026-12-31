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

# Build HTML rows for currently published packages in the pool.
PACKAGE_ROWS=""
for deb in $(ls -1r "$POOL_DIR"/*.deb 2>/dev/null || true); do
    [[ -f "$deb" ]] || continue
    fname="$(basename "$deb")"
    pver="$(dpkg-deb -f "$deb" Version)"
    parch="$(dpkg-deb -f "$deb" Architecture)"
    psize="$(du -h "$deb" | cut -f1)"
    PACKAGE_ROWS="${PACKAGE_ROWS}        <tr><td><code>${pver}</code></td><td><code>${parch}</code></td><td>${psize}</td><td><a href=\"pool/${COMPONENT}/t/tavo/${fname}\">${fname}</a></td></tr>
"
done

# Write a landing page with install instructions and published package list.
cat > "$REPO_DIR/index.html" <<EOF
<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Tavo — Offline Voice Dictation for Linux</title>
  <meta name="description" content="Hold Right Ctrl, speak, release. Local-only push-to-talk dictation for Linux Wayland, installable via APT.">
  <style>
    :root {
      --bg: #0f1115;
      --card: #171a21;
      --border: #2a2f3a;
      --text: #e8ecf1;
      --muted: #9aa4b2;
      --accent: #6ea8fe;
      --code-bg: #0b0d11;
    }
    @media (prefers-color-scheme: light) {
      :root {
        --bg: #f6f8fa;
        --card: #ffffff;
        --border: #d8dee4;
        --text: #1f2328;
        --muted: #59636e;
        --accent: #0969da;
        --code-bg: #1f2328;
      }
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
      background: var(--bg);
      color: var(--text);
      line-height: 1.6;
    }
    .wrap { max-width: 760px; margin: 0 auto; padding: 3rem 1.25rem 4rem; }
    h1 { font-size: 2.25rem; margin: 0 0 0.4rem; letter-spacing: -0.02em; }
    .tagline { color: var(--muted); font-size: 1.08rem; margin: 0 0 2rem; }
    .card {
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 10px;
      padding: 1.25rem 1.4rem;
      margin: 1.25rem 0;
    }
    h2 { font-size: 1.15rem; margin: 0 0 0.75rem; }
    .cmd-box { position: relative; }
    pre {
      margin: 0;
      background: var(--code-bg);
      color: #f0f3f6;
      padding: 0.95rem 4.25rem 0.95rem 1rem;
      border-radius: 8px;
      overflow-x: auto;
      font-size: 0.9rem;
    }
    pre.plain { padding-right: 1rem; }
    .copy-btn {
      position: absolute;
      top: 0.55rem;
      right: 0.55rem;
      background: #2b313c;
      color: #f0f3f6;
      border: 1px solid #3d4452;
      border-radius: 6px;
      padding: 0.28rem 0.65rem;
      font-size: 0.78rem;
      cursor: pointer;
    }
    .copy-btn:hover { background: #3a4250; }
    details { margin-top: 0.85rem; }
    summary { cursor: pointer; color: var(--accent); font-size: 0.92rem; }
    details pre { margin-top: 0.6rem; }
    ol { margin: 0; padding-left: 1.25rem; }
    li { margin: 0.35rem 0; }
    table { width: 100%; border-collapse: collapse; font-size: 0.92rem; }
    th, td { text-align: left; padding: 0.55rem 0.4rem; border-bottom: 1px solid var(--border); }
    th { color: var(--muted); font-weight: 600; }
    tr:last-child td { border-bottom: none; }
    a { color: var(--accent); text-decoration: none; }
    a:hover { text-decoration: underline; }
    .note { color: var(--muted); font-size: 0.88rem; margin: 0.65rem 0 0; }
    footer {
      margin-top: 2.5rem;
      padding-top: 1.25rem;
      border-top: 1px solid var(--border);
      color: var(--muted);
      font-size: 0.88rem;
      display: flex;
      flex-wrap: wrap;
      gap: 1rem;
    }
  </style>
</head>
<body>
  <main class="wrap">
    <header>
      <h1>Tavo</h1>
      <p class="tagline">Hold <strong>Right Ctrl</strong>, speak, release. Offline push-to-talk voice dictation for Linux — no account, no cloud, no tracking.</p>
    </header>

    <section class="card">
      <h2>Install via APT (recommended)</h2>
      <div class="cmd-box">
        <pre><code id="apt-cmd">curl -fsSL ${BASE_URL}/install.sh | sudo sh</code></pre>
        <button class="copy-btn" type="button" onclick="copyText('apt-cmd', this)">Copy</button>
      </div>
      <p class="note">Afterwards, updates arrive automatically with <code>sudo apt update &amp;&amp; sudo apt upgrade</code>. No logout required.</p>

      <details>
        <summary>Manual APT setup (inspect commands directly)</summary>
        <pre class="plain"><code>sudo mkdir -p /etc/apt/keyrings
curl -fsSL ${BASE_URL}/tavo.gpg | sudo tee /etc/apt/keyrings/tavo.gpg &gt; /dev/null
echo "deb [signed-by=/etc/apt/keyrings/tavo.gpg] ${BASE_URL} ${SUITE} ${COMPONENT}" | sudo tee /etc/apt/sources.list.d/tavo.list &gt; /dev/null
sudo apt update &amp;&amp; sudo apt install tavo</code></pre>
      </details>
    </section>

    <section class="card">
      <h2>How to use</h2>
      <ol>
        <li>Click into any app.</li>
        <li>Hold <strong>Right Ctrl</strong> and speak.</li>
        <li>Release <strong>Right Ctrl</strong> — your words appear where your cursor is.</li>
      </ol>
      <p class="note">Pressing any other key while holding Right Ctrl cancels dictation so it still works as a normal modifier.</p>
    </section>

    <section class="card">
      <h2>Published packages</h2>
      <table>
        <thead>
          <tr><th>Version</th><th>Arch</th><th>Size</th><th>Package</th></tr>
        </thead>
        <tbody>
${PACKAGE_ROWS}        </tbody>
      </table>
      <p class="note">You can also grab the latest release directly from <a href="https://github.com/priyankarpal/tavo/releases/latest">GitHub Releases</a>.</p>
    </section>

    <footer>
      <a href="https://github.com/priyankarpal/tavo">GitHub</a>
      <a href="https://youtu.be/l9lXAf8-vkM">Demo video</a>
      <a href="install.sh">install.sh</a>
      <a href="tavo.gpg">GPG key</a>
      <a href="dists/${SUITE}/InRelease">InRelease</a>
      <span>Powered by TinyASR &middot; Apache-2.0</span>
    </footer>
  </main>

  <script>
    function copyText(id, btn) {
      const text = document.getElementById(id).textContent;
      navigator.clipboard.writeText(text).then(() => {
        const prev = btn.textContent;
        btn.textContent = "Copied";
        setTimeout(() => { btn.textContent = prev; }, 1500);
      });
    }
  </script>
</body>
</html>
EOF

echo "APT repository updated at $REPO_DIR (suite: $SUITE, component: $COMPONENT, archs: ${ARCHS[*]})"
