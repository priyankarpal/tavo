use std::sync::mpsc;

use anyhow::Result;

use crate::audio::{AudioCapture, input};
use crate::config::Config;
use crate::debug_log;
use crate::feedback;
use crate::hotkey::{self, HotkeyEvent};
use crate::inference::InferenceHandle;
use crate::paste::Typer;

pub fn run_daemon() -> Result<()> {
    let cfg = Config::load()?;
    let trigger = hotkey::parse_key(&cfg.hotkey)?;

    let inference = match InferenceHandle::spawn(&cfg.model_dir, cfg.threads, cfg.idle_unload_secs)
    {
        Ok(h) => h,
        Err(err) => {
            feedback::notify_error("Tavo failed to initialize models", &err.to_string());
            return Err(err);
        }
    };

    let mut typer = match Typer::new(cfg.type_delay_ms, cfg.keyboard_layout.as_deref()) {
        Ok(t) => t,
        Err(err) => {
            feedback::notify_error("Tavo cannot create virtual keyboard", &err.to_string());
            return Err(err);
        }
    };

    let (hk_tx, hk_rx) = mpsc::channel();
    if let Err(err) = hotkey::spawn_hotkey_listener(trigger, cfg.hold_ms, hk_tx) {
        feedback::notify_error("Tavo cannot read keyboard input", &err.to_string());
        return Err(err);
    }

    eprintln!(
        "tavo daemon started (hotkey={}, hold_ms={}ms, type_delay_ms={}ms)",
        cfg.hotkey, cfg.hold_ms, cfg.type_delay_ms
    );

    let mut active_capture: Option<(AudioCapture, bool)> = None;

    while let Ok(event) = hk_rx.recv() {
        match event {
            HotkeyEvent::Start => {
                if input::available() == Some(false) {
                    feedback::notify_error("Microphone unavailable", input::HELP);
                    continue;
                }
                let live_cfg = Config::load().unwrap_or_else(|_| cfg.clone());
                inference.start();
                let inf_clone = inference.clone();
                match AudioCapture::start_with_callback(live_cfg.debug_log, move |chunk| {
                    inf_clone.push_audio(chunk);
                }) {
                    Ok(cap) => {
                        active_capture = Some((cap, live_cfg.debug_log));
                        if live_cfg.audio_cue {
                            feedback::play_cue(true);
                        }
                    }
                    Err(err) => {
                        inference.cancel();
                        feedback::notify_error("Tavo audio capture failed", &err.to_string());
                    }
                }
            }
            HotkeyEvent::Cancel => {
                if let Some((cap, _)) = active_capture.take() {
                    let _ = cap.stop();
                }
                inference.cancel();
            }
            HotkeyEvent::Finish => {
                let Some((cap, debug_log_enabled)) = active_capture.take() else {
                    continue;
                };
                let live_cfg = Config::load().unwrap_or_else(|_| cfg.clone());
                let samples = match cap.stop() {
                    Ok(samples) => samples,
                    Err(err) => {
                        inference.cancel();
                        feedback::notify_error("Tavo audio capture failed", &err.to_string());
                        continue;
                    }
                };
                if live_cfg.audio_cue {
                    feedback::play_cue(false);
                }

                let text = match inference.finish() {
                    Ok(t) => t,
                    Err(err) => {
                        feedback::notify_error("Tavo transcription failed", &err.to_string());
                        continue;
                    }
                };

                if text.is_empty() {
                    continue;
                }

                if debug_log_enabled
                    && let Err(err) = debug_log::write_utterance(&samples, &text)
                {
                    eprintln!("tavo warning: failed to write debug log: {err}");
                }

                if let Err(err) = typer.type_text(&text) {
                    feedback::notify_error("Tavo typing failed", &err.to_string());
                }
            }
        }
    }

    Ok(())
}
