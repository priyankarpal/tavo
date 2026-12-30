use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

use notify_rust::Notification;

/// Sends a desktop notification for error conditions. Never panics.
pub fn notify_error(summary: &str, body: &str) {
    eprintln!("tavo error: {summary}: {body}");
    let _ = Notification::new()
        .summary(summary)
        .body(body)
        .appname("Tavo")
        .show();
}

/// Plays a very short, subtle sine chime asynchronously via `paplay` or `pw-cat`.
/// Silently ignored if no player is available.
pub fn play_cue(start: bool) {
    let freq_hz = if start { 587.33 } else { 440.0 }; // D5 on start, A4 on stop
    let duration_ms = 55;
    thread::spawn(move || {
        let pcm = generate_tone_s16le(16_000, freq_hz, duration_ms, 0.14);
        let tried_pw = run_player(
            "pw-cat",
            &[
                "--playback",
                "--raw",
                "--format",
                "s16",
                "--rate",
                "16000",
                "--channels",
                "1",
                "-",
            ],
            &pcm,
        );
        if !tried_pw {
            let _ = run_player(
                "paplay",
                &[
                    "--raw",
                    "--format=s16le",
                    "--rate=16000",
                    "--channels=1",
                ],
                &pcm,
            );
        }
    });
}

fn run_player(bin: &str, args: &[&str], pcm: &[u8]) -> bool {
    let mut child = match Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(pcm);
    }
    let _ = child.wait();
    true
}

fn generate_tone_s16le(sample_rate: u32, freq_hz: f32, duration_ms: u32, amplitude: f32) -> Vec<u8> {
    let total = (sample_rate * duration_ms / 1000) as usize;
    let fade = (total / 4).max(1);
    let mut out = Vec::with_capacity(total * 2);
    for i in 0..total {
        let t = i as f32 / sample_rate as f32;
        let env = if i < fade {
            i as f32 / fade as f32
        } else if i + fade > total {
            (total - i) as f32 / fade as f32
        } else {
            1.0
        };
        let sample = (2.0 * std::f32::consts::PI * freq_hz * t).sin() * amplitude * env;
        let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        out.extend_from_slice(&pcm.to_le_bytes());
    }
    out
}
