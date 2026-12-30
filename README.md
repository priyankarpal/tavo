# Tavo

Hold a key, speak, release. Your words land in whatever app you were typing in.

Local-only, English-only push-to-talk dictation daemon for Ubuntu 24.04+ on GNOME Wayland, powered natively by [tinyasr](https://crates.io/crates/tinyasr) and [xkb-type](https://crates.io/crates/xkb-type).

## Permissions & Privacy

Tavo needs membership in the `input` group and access to `/dev/uinput`:

- **Reading `/dev/input/event*` (keyboard events)**: GNOME on Wayland does not allow normal background apps to register a bare-modifier hold-to-talk hotkey (`Right Ctrl`). Reading input events directly lets Tavo detect `Right Ctrl` held alone for 200 ms and cancel cleanly if you press any other key.
- **Writing `/dev/uinput` (virtual keyboard)**: Stock GNOME Wayland (Mutter) does not expose the Wayland `data-control` clipboard protocols (`ext-data-control` / `wlr-data-control`), so background daemons cannot set the clipboard directly. Tavo uses `xkb-type` to type transcribed text layout-aware through a virtual keyboard (works in both GUI apps and terminals without a separate terminal mode).

Because `input` group membership grants read access to all input devices, here is what Tavo does **not** do:

- **No network access.** Everything runs locally with bundled models in `/usr/lib/tavo/models`.
- **No telemetry or accounts.**
- **No logging by default.** Optional local audio/transcript logging is off (`debug_log = false`). When you enable it, files are written only to `~/.local/share/tavo/logs/`.

## Usage

- `tavo` — runs the dictation daemon (started automatically on login via `/etc/xdg/autostart/tavo.desktop`).
- `tavo check` — verifies Wayland, `/dev/input/event*`, `/dev/uinput`, audio capture (`parec` / `pw-record`), and model files.

Hold **Right Ctrl** alone for 200 ms to start recording, speak, and release to type. Pressing any other key while holding Right Ctrl cancels the utterance so Right Ctrl stays usable as a normal modifier.

## Configuration

Config lives at `~/.config/tavo/config.toml`:

```toml
hotkey = "KEY_RIGHTCTRL"
hold_ms = 200
type_delay_ms = 2
idle_unload_secs = 300 # 0 disables unloading; lazy-loads on first dictation
# keyboard_layout = "us" # optional override; auto-detected by default
audio_cue = true
debug_log = false
model_dir = "/usr/lib/tavo/models"
threads = 2
```

## Fetching models & building the `.deb`

```bash
./scripts/fetch-models.sh
cargo build --release
./packaging/build-deb.sh ./models
```

The model directory must contain the decompressed `.tzf` recognizer file and `silero_vad.onnx` (and optionally `tinypar.tpar`).

## License

GPL-3.0-or-later (inherited from the `tinyasr` crate on crates.io).
