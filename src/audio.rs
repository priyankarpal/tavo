use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, anyhow};

/// 100 ms of 16 kHz mono 16-bit PCM = 1600 samples = 3200 bytes.
const CHUNK_SAMPLES: usize = 1600;
const CHUNK_BYTES: usize = CHUNK_SAMPLES * 2;

pub struct AudioCapture {
    stop_flag: Arc<AtomicBool>,
    child: Child,
    reader: Option<JoinHandle<Vec<i16>>>,
}

impl AudioCapture {
    pub fn start_with_callback<F>(keep_samples: bool, mut on_chunk: F) -> Result<Self>
    where
        F: FnMut(Vec<i16>) + Send + 'static,
    {
        let mut child = spawn_recorder()?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("audio recorder stdout pipe unavailable"))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_reader = Arc::clone(&stop_flag);

        let reader = thread::Builder::new()
            .name("tavo-audio".to_string())
            .spawn(move || {
                let mut all_samples: Vec<i16> = Vec::new();
                let mut buf = vec![0u8; CHUNK_BYTES];
                let mut leftover = Vec::new();

                while !stop_reader.load(Ordering::Relaxed) {
                    match stdout.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            leftover.extend_from_slice(&buf[..n]);
                            while leftover.len() >= CHUNK_BYTES {
                                let chunk_bytes: Vec<u8> = leftover.drain(..CHUNK_BYTES).collect();
                                let samples = bytes_to_i16_le(&chunk_bytes);
                                if keep_samples {
                                    all_samples.extend_from_slice(&samples);
                                }
                                on_chunk(samples);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }

                // Flush any remaining complete samples
                let usable = leftover.len() - (leftover.len() % 2);
                if usable > 0 {
                    let samples = bytes_to_i16_le(&leftover[..usable]);
                    if keep_samples {
                        all_samples.extend_from_slice(&samples);
                    }
                    on_chunk(samples);
                }

                all_samples
            })
            .context("failed to spawn audio reader thread")?;

        Ok(Self {
            stop_flag,
            child,
            reader: Some(reader),
        })
    }

    pub fn stop(mut self) -> Vec<i16> {
        self.stop_flag.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.reader.take() {
            handle.join().unwrap_or_default()
        } else {
            Vec::new()
        }
    }
}

fn spawn_recorder() -> Result<Child> {
    let parec = Command::new("parec")
        .args([
            "--raw",
            "--format=s16le",
            "--rate=16000",
            "--channels=1",
            "--latency-msec=100",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();

    if let Ok(child) = parec {
        return Ok(child);
    }

    Command::new("pw-record")
        .args([
            "--raw",
            "--format",
            "s16",
            "--rate",
            "16000",
            "--channels",
            "1",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to spawn `parec` or `pw-record` for audio capture")
}

fn bytes_to_i16_le(bytes: &[u8]) -> Vec<i16> {
    bytes
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect()
}
