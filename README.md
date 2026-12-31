# Tavo

Hold **Right Ctrl**, speak, release. Your words appear wherever you are typing.

Tavo is a simple, offline voice dictation app for Linux, powered by TinyASR (`en-ru-uk`).

## Demo

[![Watch the Tavo demo video on YouTube](./docs/images/demo-thumbnail.jpg)](https://youtu.be/l9lXAf8-vkM)

[Watch the demo on YouTube](https://youtu.be/l9lXAf8-vkM)

## Why we built Tavo

Typing is slower than talking, and most dictation tools either send your voice to the cloud or don't work cleanly on Linux Wayland. Tavo runs completely on your computer — no account, no internet, no tracking.

## Install

Install the latest release directly:

```bash
curl -fLO https://github.com/priyankarpal/tavo/releases/latest/download/tavo_amd64.deb && sudo apt install ./tavo_amd64.deb && rm -f ./tavo_amd64.deb
```

No logout required — Tavo starts automatically right after install and every time you sign in.

## Use

1. Click into any app.
2. Hold **Right Ctrl** and speak.
3. Release **Right Ctrl** — your text appears where your cursor is.

*(Pressing any other key while holding Right Ctrl cancels dictation so it still works as a normal modifier.)*

## License

[LICENSE.md](./LICENSE)
