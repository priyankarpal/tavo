mod audio;
mod check;
mod config;
mod daemon;
mod debug_log;
mod feedback;
mod hotkey;
mod inference;
mod paste;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "tavo", about = "Local-only push-to-talk dictation for GNOME Wayland")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Check system prerequisites (Wayland, input devices, uinput, audio, models)
    Check,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        None => daemon::run_daemon(),
        Some(Commands::Check) => check::run_check(),
    }
}
