use std::env;
use std::fs;
#[cfg(test)]
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "KEY_RIGHTCTRL";
pub const DEFAULT_HOLD_MS: u64 = 200;
pub const DEFAULT_TYPE_DELAY_MS: u64 = 2;
pub const DEFAULT_IDLE_UNLOAD_SECS: u64 = 300;
pub const DEFAULT_MODEL_DIR: &str = "/usr/lib/tavo/models";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub hotkey: String,
    pub hold_ms: u64,
    pub type_delay_ms: u64,
    pub idle_unload_secs: u64,
    pub keyboard_layout: Option<String>,
    pub audio_cue: bool,
    pub debug_log: bool,
    pub model_dir: PathBuf,
    pub threads: usize,
}

impl Default for Config {
    fn default() -> Self {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);
        Self {
            hotkey: DEFAULT_HOTKEY.to_string(),
            hold_ms: DEFAULT_HOLD_MS,
            type_delay_ms: DEFAULT_TYPE_DELAY_MS,
            idle_unload_secs: DEFAULT_IDLE_UNLOAD_SECS,
            keyboard_layout: None,
            audio_cue: true,
            debug_log: false,
            model_dir: PathBuf::from(DEFAULT_MODEL_DIR),
            threads,
        }
    }
}

pub fn config_path() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir).join("tavo").join("config.toml"));
    }
    let home = env::var_os("HOME").context("HOME environment variable is not set")?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("tavo")
        .join("config.toml"))
}

pub fn log_dir() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir).join("tavo").join("logs"));
    }
    let home = env::var_os("HOME").context("HOME environment variable is not set")?;
    Ok(PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("tavo")
        .join("logs"))
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = config_path()?;
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config at {}", path.display()))?;
        let cfg: Self = toml::from_str(&raw)
            .with_context(|| format!("failed to parse config at {}", path.display()))?;
        Ok(cfg)
    }

    #[cfg(test)]
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config dir {}", parent.display()))?;
        }
        let encoded = toml::to_string_pretty(self).context("failed to serialize config")?;
        let tmp_path = path.with_extension("toml.tmp");
        {
            let mut f = fs::File::create(&tmp_path)
                .with_context(|| format!("failed to create temp config {}", tmp_path.display()))?;
            f.write_all(encoded.as_bytes())
                .with_context(|| format!("failed to write temp config {}", tmp_path.display()))?;
            f.sync_all()
                .with_context(|| format!("failed to sync temp config {}", tmp_path.display()))?;
        }
        fs::rename(&tmp_path, path)
            .with_context(|| format!("failed to replace config at {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let tmp = std::env::temp_dir().join(format!("tavo-cfg-test-{}.toml", std::process::id()));
        let cfg = Config::default();
        assert_eq!(cfg.hotkey, "KEY_RIGHTCTRL");
        assert_eq!(cfg.hold_ms, 200);
        assert_eq!(cfg.type_delay_ms, 2);
        assert!(!cfg.debug_log);

        cfg.save_to(&tmp).unwrap();
        let loaded = Config::load_from(&tmp).unwrap();
        assert_eq!(loaded, cfg);

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let tmp =
            std::env::temp_dir().join(format!("tavo-cfg-partial-{}.toml", std::process::id()));
        fs::write(&tmp, "type_delay_ms = 5\n").unwrap();
        let loaded = Config::load_from(&tmp).unwrap();
        assert_eq!(loaded.type_delay_ms, 5);
        assert_eq!(loaded.hotkey, DEFAULT_HOTKEY);
        assert_eq!(loaded.hold_ms, DEFAULT_HOLD_MS);
        let _ = fs::remove_file(&tmp);
    }
}
