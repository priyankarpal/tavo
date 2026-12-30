use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::config;

pub const SAMPLE_RATE: u32 = 16_000;

#[derive(Serialize)]
struct LogEntry<'a> {
    timestamp_ms: u128,
    wav_file: &'a str,
    duration_ms: u64,
    text: &'a str,
}

pub fn write_utterance(samples: &[i16], text: &str) -> Result<()> {
    let dir = config::log_dir()?;
    write_utterance_to(&dir, samples, text)
}

pub fn write_utterance_to(dir: &Path, samples: &[i16], text: &str) -> Result<()> {
    fs::create_dir_all(dir)
        .with_context(|| format!("failed to create log dir {}", dir.display()))?;

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let wav_name = format!("utterance-{now_ms}.wav");
    let wav_path = dir.join(&wav_name);
    write_wav_i16_mono(&wav_path, SAMPLE_RATE, samples)?;

    let duration_ms = ((samples.len() as u64) * 1000) / u64::from(SAMPLE_RATE);
    let entry = LogEntry {
        timestamp_ms: now_ms,
        wav_file: &wav_name,
        duration_ms,
        text,
    };

    let jsonl_path = dir.join("transcripts.jsonl");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&jsonl_path)
        .with_context(|| format!("failed to open {}", jsonl_path.display()))?;
    serde_json::to_writer(&mut file, &entry)?;
    file.write_all(b"\n")?;
    Ok(())
}

fn write_wav_i16_mono(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<()> {
    let num_channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate: u32 = sample_rate * u32::from(num_channels) * u32::from(bits_per_sample) / 8;
    let block_align: u16 = num_channels * bits_per_sample / 8;
    let data_len: u32 = (samples.len() * 2) as u32;
    let riff_len: u32 = 36 + data_len;

    let mut f = fs::File::create(path)
        .with_context(|| format!("failed to create wav {}", path.display()))?;
    f.write_all(b"RIFF")?;
    f.write_all(&riff_len.to_le_bytes())?;
    f.write_all(b"WAVE")?;
    f.write_all(b"fmt ")?;
    f.write_all(&16u32.to_le_bytes())?; // PCM chunk size
    f.write_all(&1u16.to_le_bytes())?; // PCM format
    f.write_all(&num_channels.to_le_bytes())?;
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&block_align.to_le_bytes())?;
    f.write_all(&bits_per_sample.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for s in samples {
        f.write_all(&s.to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_wav_and_jsonl() {
        let dir = std::env::temp_dir().join(format!("tavo-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let samples = vec![0i16; 1600]; // 100ms
        write_utterance_to(&dir, &samples, "hello world").unwrap();

        let jsonl = fs::read_to_string(dir.join("transcripts.jsonl")).unwrap();
        assert!(jsonl.contains("\"text\":\"hello world\""));
        assert!(jsonl.contains("\"duration_ms\":100"));

        let wav_entry = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .find(|e| e.path().extension().and_then(|s| s.to_str()) == Some("wav"))
            .unwrap();
        let bytes = fs::read(wav_entry.path()).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + samples.len() * 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
