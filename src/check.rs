use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::Result;

use crate::audio::input;
use crate::config::Config;

pub fn run_check() -> Result<()> {
    let cfg = Config::load()?;
    let mut ok_all = true;

    println!("Tavo system check");
    println!("-----------------");

    let wayland = env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let session = env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland_ok = !wayland.is_empty();
    ok_all &= wayland_ok;
    report(
        wayland_ok,
        "Wayland display",
        if wayland_ok {
            format!("{wayland} (session={session})")
        } else {
            "WAYLAND_DISPLAY is unset".to_string()
        },
    );

    let readable_events = count_readable_event_devices();
    let input_ok = readable_events > 0;
    ok_all &= input_ok;
    report(
        input_ok,
        "/dev/input/event*",
        if input_ok {
            format!("{readable_events} readable event device(s)")
        } else {
            "none readable (check udev rule 70-tavo-uinput.rules and run `sudo udevadm trigger --subsystem-match=input`)".to_string()
        },
    );

    let uinput_path = Path::new("/dev/uinput");
    let uinput_ok = fs::OpenOptions::new().write(true).open(uinput_path).is_ok();
    ok_all &= uinput_ok;
    report(
        uinput_ok,
        "/dev/uinput",
        if uinput_ok {
            "writable".to_string()
        } else {
            "not writable (check udev rule 70-tavo-uinput.rules and run `sudo udevadm trigger --subsystem-match=misc --sysname-match=uinput`)".to_string()
        },
    );

    let has_parec = command_exists("parec");
    let has_pw_record = command_exists("pw-record");
    let audio_ok = has_parec || has_pw_record;
    ok_all &= audio_ok;
    report(
        audio_ok,
        "Audio capture",
        format!("parec={has_parec}, pw-record={has_pw_record}"),
    );
    if audio_ok {
        match input::available() {
            Some(true) => report(true, "Microphone", "input available".into()),
            Some(false) => {
                ok_all = false;
                report(false, "Microphone", input::HELP.into());
            }
            None => println!("[WARN] Microphone: could not query PulseAudio or PipeWire"),
        }
    }

    let model_dir = &cfg.model_dir;
    let asr_file = find_file_with_ext(model_dir, "tzf");
    let vad_file = find_vad_file(model_dir);
    let model_ok = asr_file.is_some() && vad_file.is_some();
    ok_all &= model_ok;
    report(
        model_ok,
        "Models",
        format!(
            "dir={}, asr={}, vad={}",
            model_dir.display(),
            asr_file
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into()),
            vad_file
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into()),
        ),
    );

    println!();
    println!(
        "Config: hotkey={}, hold_ms={}ms, type_delay_ms={}ms, idle_unload_secs={}s, keyboard_layout={}, audio_cue={}, debug_log={}, threads={}",
        cfg.hotkey,
        cfg.hold_ms,
        cfg.type_delay_ms,
        cfg.idle_unload_secs,
        cfg.keyboard_layout.as_deref().unwrap_or("auto"),
        cfg.audio_cue,
        cfg.debug_log,
        cfg.threads
    );

    if ok_all {
        println!("\nAll checks passed.");
        Ok(())
    } else {
        anyhow::bail!("Some checks failed. See messages above.");
    }
}

fn report(ok: bool, label: &str, detail: String) {
    let tag = if ok { "OK  " } else { "FAIL" };
    println!("[{tag}] {label}: {detail}");
}

fn count_readable_event_devices() -> usize {
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return 0;
    };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("event"))
        })
        .filter(|e| fs::File::open(e.path()).is_ok())
        .count()
}

fn command_exists(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn find_file_with_ext(dir: &Path, ext: &str) -> Option<std::path::PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some(ext) {
            return Some(path);
        }
    }
    None
}

pub fn find_vad_file(dir: &Path) -> Option<std::path::PathBuf> {
    let preferred = dir.join("silero_vad.onnx");
    if preferred.is_file() {
        return Some(preferred);
    }
    find_file_with_ext(dir, "onnx")
}
