use std::time::Duration;

use anyhow::{Context, Result};
use xkb_type::Keyboard;

pub struct Typer {
    kb: Keyboard,
}

impl Typer {
    pub fn new(type_delay_ms: u64, layout: Option<&str>) -> Result<Self> {
        let delay = Duration::from_millis(type_delay_ms);
        let kb = match layout.filter(|s| !s.trim().is_empty()) {
            Some(l) => Keyboard::with_layout(l, None, delay)
                .with_context(|| format!("failed to initialize xkb-type keyboard for layout '{l}'"))?,
            None => Keyboard::new(delay)
                .context("failed to initialize xkb-type uinput keyboard (check /dev/uinput permissions)")?,
        };
        Ok(Self { kb })
    }

    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.kb
            .type_text(text)
            .context("failed to type text via uinput/xkb-type")
    }
}
