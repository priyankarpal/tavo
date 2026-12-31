use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use tinyasr::{Event, Files, Models, Options, Session, Word};

use crate::check;

pub enum InferenceCommand {
    Start,
    AudioChunk(Vec<i16>),
    Finish(Sender<Result<String, String>>),
    Cancel,
}

#[derive(Clone)]
struct ModelPaths {
    asr: PathBuf,
    vad: PathBuf,
    para: Option<PathBuf>,
    threads: usize,
}

impl ModelPaths {
    fn discover(model_dir: &Path, threads: usize) -> Result<Self> {
        let asr = check::find_file_with_ext(model_dir, "tzf").ok_or_else(|| {
            anyhow!(
                "no .tzf model file found in {} (expected en-ru-uk model pack)",
                model_dir.display()
            )
        })?;
        let vad = check::find_vad_file(model_dir)
            .ok_or_else(|| anyhow!("no silero_vad.onnx file found in {}", model_dir.display()))?;
        let para = check::find_file_with_ext(model_dir, "tpar");
        Ok(Self {
            asr,
            vad,
            para,
            threads: threads.max(1),
        })
    }

    fn load(&self) -> Result<Models> {
        let asr_bytes = fs::read(&self.asr)
            .with_context(|| format!("failed to read ASR model {}", self.asr.display()))?;
        let vad_bytes = fs::read(&self.vad)
            .with_context(|| format!("failed to read VAD model {}", self.vad.display()))?;
        let para_bytes = self.para.as_ref().and_then(|p| fs::read(p).ok());

        let mut models = Models::load(Files {
            asr: &asr_bytes,
            vad: &vad_bytes,
        })
        .map_err(|e| anyhow!("failed to load tinyasr models: {e}"))?;

        if let Some(ref para) = para_bytes {
            let _ = models.set_para(Some(para));
        }
        models.set_threads(self.threads);
        Ok(models)
    }
}

#[derive(Clone)]
pub struct InferenceHandle {
    tx: Sender<InferenceCommand>,
}

impl InferenceHandle {
    /// Validates model file paths immediately and spawns the inference thread.
    /// Models are loaded lazily on the first utterance and unloaded after
    /// `idle_unload_secs` of inactivity (`0` disables unloading).
    pub fn spawn(model_dir: &Path, threads: usize, idle_unload_secs: u64) -> Result<Self> {
        let paths = ModelPaths::discover(model_dir, threads)?;
        let idle_timeout = (idle_unload_secs > 0).then(|| Duration::from_secs(idle_unload_secs));

        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("tavo-inference".to_string())
            .spawn(move || inference_loop(paths, idle_timeout, rx))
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
        let res = reply_rx.recv().context("inference thread dropped reply")?;
        res.map_err(|e| anyhow!(e))
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(InferenceCommand::Cancel);
    }
}

fn inference_loop(
    paths: ModelPaths,
    idle_timeout: Option<Duration>,
    rx: Receiver<InferenceCommand>,
) {
    let mut models: Option<Models> = None;
    let mut f32_buf: Vec<f32> = Vec::new();
    let mut pending_start = false;
    let mut load_error: Option<String> = None;

    loop {
        let cmd = match (models.is_some(), pending_start, idle_timeout) {
            (true, false, Some(timeout)) => match rx.recv_timeout(timeout) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Timeout) => {
                    models = None;
                    f32_buf.clear();
                    f32_buf.shrink_to_fit();
                    trim_heap();
                    eprintln!("tavo: unloaded models after idle timeout");
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
            _ => match rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => return,
            },
        };

        let mut next_cmd = Some(cmd);
        while let Some(current) = next_cmd.take() {
            match current {
                InferenceCommand::Start => {
                    pending_start = true;
                    load_error = None;
                    if models.is_none() {
                        match paths.load() {
                            Ok(m) => {
                                models = Some(m);
                                trim_heap();
                            }
                            Err(err) => {
                                load_error = Some(err.to_string());
                            }
                        }
                    }
                    if let Some(ref m) = models {
                        pending_start = false;
                        match stream_session(m, &mut f32_buf, &rx) {
                            SessionExit::Done => {}
                            SessionExit::Restart => next_cmd = Some(InferenceCommand::Start),
                            SessionExit::Disconnected => return,
                        }
                    }
                }
                InferenceCommand::AudioChunk(_) => {}
                InferenceCommand::Finish(reply_tx) => {
                    let result = match load_error.take() {
                        Some(err) => Err(err),
                        None => Ok(String::new()),
                    };
                    pending_start = false;
                    let _ = reply_tx.send(result);
                }
                InferenceCommand::Cancel => {
                    pending_start = false;
                    load_error = None;
                }
            }
        }
    }
}

enum SessionExit {
    Done,
    Restart,
    Disconnected,
}

fn stream_session(
    models: &Models,
    f32_buf: &mut Vec<f32>,
    rx: &Receiver<InferenceCommand>,
) -> SessionExit {
    let mut sess = Session::new(models, &["en"], Options::default());
    let mut committed: Vec<Word> = Vec::new();

    loop {
        match rx.recv() {
            Ok(InferenceCommand::AudioChunk(samples)) => {
                f32_buf.clear();
                f32_buf.reserve(samples.len());
                for &s in &samples {
                    f32_buf.push(s as f32 / 32768.0);
                }
                apply_events(&mut committed, sess.push(f32_buf));
            }
            Ok(InferenceCommand::Finish(reply_tx)) => {
                apply_events(&mut committed, sess.finish());
                let text = join_words(&committed);
                f32_buf.clear();
                f32_buf.shrink_to_fit();
                let _ = reply_tx.send(Ok(text));
                return SessionExit::Done;
            }
            Ok(InferenceCommand::Cancel) => {
                f32_buf.clear();
                f32_buf.shrink_to_fit();
                return SessionExit::Done;
            }
            Ok(InferenceCommand::Start) => {
                return SessionExit::Restart;
            }
            Err(_) => return SessionExit::Disconnected,
        }
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_heap() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    // SAFETY: `malloc_trim(0)` takes no pointers and has no preconditions in glibc;
    // it asks the allocator to release free heap pages back to the OS.
    unsafe {
        let _ = malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn trim_heap() {}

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
        let handle = InferenceHandle::spawn(&model_dir, 4, 300).expect("spawn inference");
        let spawn_ms = t0.elapsed().as_millis();
        let rss_idle = read_vm_rss_kb();
        println!("lazy spawn: {spawn_ms}ms, RSS before: {rss_before} KB, idle: {rss_idle} KB");

        handle.start();
        if let Ok(wav_path) = std::env::var("TAVO_TEST_WAV") {
            let bytes = fs::read(&wav_path).expect("read test wav");
            let samples = parse_wav_s16le(&bytes).expect("parse pcm16 wav");
            let t_inf = Instant::now();
            for chunk in samples.chunks(1600) {
                handle.push_audio(chunk.to_vec());
            }
            let text = handle.finish().expect("finish transcription");
            println!(
                "transcribed in {}ms (RSS loaded: {} KB): {:?}",
                t_inf.elapsed().as_millis(),
                read_vm_rss_kb(),
                text
            );
        } else {
            for _ in 0..10 {
                handle.push_audio(vec![0i16; 1600]);
            }
            let text = handle.finish().expect("finish silence");
            println!("silence transcription (RSS loaded: {} KB): {:?}", read_vm_rss_kb(), text);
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
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b))
                    .collect());
            }
            pos = data_start + sz + (sz % 2);
        }
        Err(anyhow!("WAV data chunk not found"))
    }
}
