mod config;
mod engine;
mod keys;
mod pedal;
mod probe;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print raw HID reports from the pedal
    Probe,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Probe => probe::run(),
    }
}
