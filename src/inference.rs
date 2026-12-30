use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use anyhow::{Context, Result, anyhow};
use tinyasr::{Event, Files, Models, Options, Session, Word};

use crate::check;

pub enum InferenceCommand {
    Start,
    AudioChunk(Vec<i16>),
    Finish(Sender<String>),
    Cancel,
}

#[derive(Clone)]
pub struct InferenceHandle {
    tx: Sender<InferenceCommand>,
}

impl InferenceHandle {
    pub fn spawn(model_dir: &Path, threads: usize) -> Result<Self> {
        let asr_path = check::find_file_with_ext(model_dir, "tzf").ok_or_else(|| {
            anyhow!(
                "no .tzf model file found in {} (expected en-ru-uk model pack)",
                model_dir.display()
            )
        })?;
        let vad_path = check::find_vad_file(model_dir).ok_or_else(|| {
            anyhow!(
                "no silero_vad.onnx file found in {}",
                model_dir.display()
            )
        })?;
        let para_path = check::find_file_with_ext(model_dir, "tpar");

        let asr_bytes = fs::read(&asr_path)
            .with_context(|| format!("failed to read ASR model {}", asr_path.display()))?;
        let vad_bytes = fs::read(&vad_path)
            .with_context(|| format!("failed to read VAD model {}", vad_path.display()))?;
        let para_bytes = para_path.as_ref().and_then(|p| fs::read(p).ok());

        let mut models = Models::load(Files {
            asr: &asr_bytes,
            vad: &vad_bytes,
        })
        .map_err(|e| anyhow!("failed to load tinyasr models: {e}"))?;

        if let Some(ref para) = para_bytes {
            let _ = models.set_para(Some(para));
        }
        models.set_threads(threads.max(1));

        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("tavo-inference".to_string())
            .spawn(move || inference_loop(models, rx))
            .context("failed to spawn inference thread")?;

        Ok(Self { tx })
    }

    pub fn start(&self) {
        let _ = self.tx.send(InferenceCommand::Start);
    }

    pub fn push_audio(&self, chunk: Vec<i16>) {
        let _ = self.tx.send(InferenceCommand::AudioChunk(chunk));
    }

    pub fn finish(&self) -> Result<String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(InferenceCommand::Finish(reply_tx))
            .context("inference thread stopped")?;
        reply_rx.recv().context("inference thread dropped reply")
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(InferenceCommand::Cancel);
    }
}

fn inference_loop(models: Models, rx: Receiver<InferenceCommand>) {
    let mut session: Option<Session<'_>> = None;
    let mut committed: Vec<Word> = Vec::new();
    let mut f32_buf: Vec<f32> = Vec::with_capacity(4096);

    while let Ok(cmd) = rx.recv() {
        match cmd {
            InferenceCommand::Start => {
                committed.clear();
                session = Some(Session::new(&models, &["en"], Options::default()));
            }
            InferenceCommand::AudioChunk(samples) => {
                let Some(sess) = session.as_mut() else {
                    continue;
                };
                f32_buf.clear();
                f32_buf.reserve(samples.len());
                for s in samples {
                    f32_buf.push(s as f32 / 32768.0);
                }
                let events = sess.push(&f32_buf);
                apply_events(&mut committed, events);
            }
            InferenceCommand::Finish(reply_tx) => {
                let text = if let Some(mut sess) = session.take() {
                    let events = sess.finish();
                    apply_events(&mut committed, events);
                    join_words(&committed)
                } else {
                    String::new()
                };
                committed.clear();
                let _ = reply_tx.send(text);
            }
            InferenceCommand::Cancel => {
                session = None;
                committed.clear();
            }
        }
    }
}

fn apply_events(committed: &mut Vec<Word>, events: Vec<Event>) {
    for ev in events {
        match ev {
            Event::Commit(words) => committed.extend(words),
            Event::Replace(words) => *committed = words,
            Event::Partial { .. } | Event::Language(_) | Event::Eou { .. } => {}
        }
    }
}

pub fn join_words(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        if w.text.is_empty() {
            continue;
        }
        if !w.join && !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_words_respecting_join_flag() {
        let words = vec![
            Word {
                text: "Hello".into(),
                start: 0.0,
                end: 0.3,
                join: false,
            },
            Word {
                text: "world".into(),
                start: 0.3,
                end: 0.6,
                join: false,
            },
            Word {
                text: ".".into(),
                start: 0.6,
                end: 0.7,
                join: true,
            },
        ];
        assert_eq!(join_words(&words), "Hello world.");
    }

    #[test]
    #[ignore = "requires downloaded models in ./models (run with --ignored --nocapture)"]
    fn loads_real_models_and_transcribes() {
        use std::time::Instant;

        let model_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("models");
        let rss_before = read_vm_rss_kb();
        let t0 = Instant::now();
        let handle = InferenceHandle::spawn(&model_dir, 4).expect("spawn inference");
        let load_ms = t0.elapsed().as_millis();
        let rss_after = read_vm_rss_kb();
        println!("model load: {load_ms}ms, RSS before: {rss_before} KB, after: {rss_after} KB (delta: {} KB)", rss_after.saturating_sub(rss_before));

        handle.start();
        if let Ok(wav_path) = std::env::var("TAVO_TEST_WAV") {
            let bytes = fs::read(&wav_path).expect("read test wav");
            let samples = parse_wav_s16le(&bytes).expect("parse pcm16 wav");
            let t_inf = Instant::now();
            for chunk in samples.chunks(1600) {
                handle.push_audio(chunk.to_vec());
            }
            let text = handle.finish().expect("finish transcription");
            println!("transcribed in {}ms: {:?}", t_inf.elapsed().as_millis(), text);
        } else {
            // Feed 1s of silence as a smoke test
            for _ in 0..10 {
                handle.push_audio(vec![0i16; 1600]);
            }
            let text = handle.finish().expect("finish silence");
            println!("silence transcription: {:?}", text);
        }
    }

    fn read_vm_rss_kb() -> u64 {
        fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmRSS:"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|n| n.parse().ok())
            })
            .unwrap_or(0)
    }

    fn parse_wav_s16le(bytes: &[u8]) -> Result<Vec<i16>> {
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(anyhow!("not a RIFF WAVE file"));
        }
        let mut pos = 12usize;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let sz = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let data_start = pos + 8;
            let data_end = data_start.saturating_add(sz).min(bytes.len());
            if id == b"data" {
                return Ok(bytes[data_start..data_end]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect());
            }
            pos = data_start + sz + (sz % 2);
        }
        Err(anyhow!("WAV data chunk not found"))
    }
}
