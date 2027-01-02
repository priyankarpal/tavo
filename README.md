# Tavo

Hold **Right Ctrl**, speak, release. Your words appear wherever you are typing.

Tavo is a simple, offline voice dictation app for Linux, powered by TinyASR (`en-ru-uk`).

## Demo

[![Watch the Tavo demo video on YouTube](./docs/images/demo-thumbnail.jpg)](https://youtu.be/l9lXAf8-vkM)

[Watch the demo on YouTube](https://youtu.be/l9lXAf8-vkM)

## Why we built Tavo

Typing is slower than talking, and most dictation tools either send your voice to the cloud or don't work cleanly on Linux Wayland. Tavo runs completely on your computer — no account, no internet, no tracking.

## Install

### Debian and Ubuntu

#### Via APT (recommended)

```bash
curl -fsSL https://priyankarpal.github.io/tavo/install.sh | sudo sh
```

<details>
<summary>Manual APT setup</summary>

```bash
sudo mkdir -p /etc/apt/keyrings
curl -fsSL https://priyankarpal.github.io/tavo/tavo.gpg | sudo tee /etc/apt/keyrings/tavo.gpg > /dev/null
echo "deb [signed-by=/etc/apt/keyrings/tavo.gpg] https://priyankarpal.github.io/tavo stable main" | sudo tee /etc/apt/sources.list.d/tavo.list > /dev/null
sudo apt update && sudo apt install tavo
```

</details>

Afterwards, updates arrive with `sudo apt update && sudo apt upgrade`.

#### Direct `.deb` download

```bash
curl -fLO https://github.com/priyankarpal/tavo/releases/latest/download/tavo_amd64.deb && sudo apt install ./tavo_amd64.deb && rm -f ./tavo_amd64.deb
```

No logout required — Tavo starts automatically right after install and every time you sign in.

### Arch Linux and CachyOS (x86_64)

Build the [PKGBUILD](./packaging/arch/PKGBUILD) as your regular user. It downloads
a tagged Tavo release and the speech models, verifies them, and runs the tests.
The installed models live in `/usr/lib/tavo/models`.

```bash
sudo pacman -S --needed base-devel git
git clone https://github.com/priyankarpal/tavo.git
cd tavo/packaging/arch
makepkg -si
tavo check
```

On Arch, keyboard access and startup are opt-in. Run the check in your
Wayland session. If it reports an input error or Tavo can't read the keyboard,
follow the steps below.

<details>
<summary>Set up keyboard and virtual input access</summary>

Tavo reads your keyboard to detect Right Ctrl and writes to `/dev/uinput` to
type text. **Other programs running as your user can use the same permissions
to read keystrokes or inject input.** Never run Tavo as root.

If `/dev/uinput` is missing, run `sudo modprobe uinput`. In Bash, identify
your physical keyboard and replace the example path below. Some mice also
appear in this list.

```bash
ls -l /dev/input/by-{id,path}/*-event-kbd
keyboard=/dev/input/by-id/REPLACE-ME-event-kbd
getfacl "$keyboard" /dev/uinput
```

For a temporary test, run only the commands for permissions you lack.
Skip devices that already have a named entry for your user in `getfacl`.

```bash
sudo setfacl -m "u:$(id -un):r--" "$keyboard"
sudo setfacl -m "u:$(id -un):rw-" /dev/uinput
```

These grants expire when the device is recreated or the system reboots.
For persistent access, review the example in
`/usr/share/doc/tavo/70-tavo-uinput.rules` and the
[ArchWiki udev guidance](https://wiki.archlinux.org/title/Udev#Allowing_regular_users_to_use_devices).
The example matches **all keyboards**. Restrict it to your device before
installing a local rule. The package leaves the example inactive.

</details>

```bash
tavo check && systemctl --user start tavo.service
```

Try dictation in a blank editor. For diagnostics, run
`journalctl --user -u tavo.service -b`. Once device access survives a reboot,
you can start Tavo at login with `systemctl --user enable tavo.service`.

<details>
<summary>Revoke temporary access or uninstall</summary>

Stop Tavo before revoking access. In the same Bash session, run only the
`setfacl` commands corresponding to grants you added above.

```bash
systemctl --user stop tavo.service
sudo setfacl -x "u:$(id -un)" "$keyboard"
sudo setfacl -x "u:$(id -un)" /dev/uinput
```

To uninstall, run `systemctl --user disable --now tavo.service` followed by
`sudo pacman -R tavo`. Include `tavo-debug` in the removal command if
`makepkg` installed it. Remove any local udev rule you created for Tavo.

</details>

## Use

1. Click into any app.
2. Hold **Right Ctrl** and speak.
3. Release **Right Ctrl** — your text appears where your cursor is.

*(Pressing any other key while holding Right Ctrl cancels dictation so it still works as a normal modifier.)*

## Permissions and privacy

- **Input devices.** Tavo reads your keyboard through evdev (to see the Right Ctrl hold) and types the result through uinput. The package ships udev rules (`70-tavo-uinput.rules`) that grant your logged-in user access with `uaccess`, so you do not need to join the `input` group.
- **Audio.** Microphone audio is captured while you hold the key and passed to the local model. It is not written to disk unless `debug_log` is turned on.
- **Debug log.** `debug_log` is `false` by default. If you set `debug_log = true` in `~/.config/tavo/config.toml` (or `$XDG_CONFIG_HOME/tavo/config.toml`), each utterance is saved as `utterance-<timestamp>.wav` plus a line in `transcripts.jsonl` under `~/.local/share/tavo/logs/` (or `$XDG_DATA_HOME/tavo/logs/`). Delete that folder to remove them.
- **Offline.** `Cargo.toml` lists no networking crates (`anyhow`, `clap`, `evdev`, `notify-rust`, `serde`, `serde_json`, `tinyasr`, `toml`, `xkb-type`). To check for yourself, run `cargo tree` and look for HTTP/TLS crates, or dictate with networking disabled.
- **Models.** `scripts/fetch-models.sh` downloads from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR) at the pinned revision `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239` and verifies the SHA-256 of each unpacked file:

  | File | SHA-256 |
  | --- | --- |
  | `en-ru-uk.tzf` | `78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69` |
  | `silero_vad.onnx` | `f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31` |
  | `tinypar.tpar` (optional) | `0a1d94dd4580a67ba3a38946ff66681e2640bf02e411604410a12b6103896ac9` |

## License

[LICENSE.md](./LICENSE)
