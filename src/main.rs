mod config;
mod daemon;
mod emit;
mod engine;
mod frontmost;
mod keys;
mod launchd;
mod pedal;
mod probe;
mod runtime;
mod tui;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Config file [default: ~/.config/laminar-terrace/config.toml]
    #[arg(long, short, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the pedal driver (default)
    Run,
    /// Live TUI showing pedal presses and the keystrokes they trigger
    Debug {
        /// Actually send keystrokes (default: dry run, only show them)
        #[arg(long)]
        send: bool,
    },
    /// Validate the config file and print the resolved bindings
    Check,
    /// Print raw HID reports from the pedal
    Probe,
    /// Start at login (and now) via a launchd agent
    Install,
    /// Stop and remove the launchd agent
    Uninstall,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::Run);
    if let Command::Install = command {
        return launchd::install(cli.config.as_deref());
    }
    let config_path = cli.config.unwrap_or_else(config::default_path);
    match command {
        Command::Run => daemon::run(config_path),
        Command::Debug { send } => tui::run(config_path, send),
        Command::Check => check(&config_path),
        Command::Probe => probe::run(),
        Command::Install => unreachable!(),
        Command::Uninstall => launchd::uninstall(),
    }
}

fn check(path: &std::path::Path) -> Result<()> {
    let config = config::Config::load(path)?;
    println!("{} is valid\n", path.display());
    let print = |indent: &str, pedals: &[Option<config::Binding>; 3]| {
        for pedal in pedal::Pedal::ALL {
            let Some(b) = &pedals[pedal.index()] else {
                continue;
            };
            let mut parts = Vec::new();
            if let Some(a) = &b.press {
                parts.push(format!("press {a}"));
            }
            if let Some(a) = &b.hold {
                parts.push(format!("hold {a}"));
            }
            if b.press.is_some() && b.hold.is_some() {
                parts.push(format!("threshold {}ms", b.hold_threshold.as_millis()));
            }
            if parts.is_empty() {
                parts.push("disabled".into());
            }
            println!("{indent}{pedal:<7} {}", parts.join(", "));
        }
    };
    print("", &config.pedals);
    for profile in &config.profiles {
        println!("\nprofile {:?} ({})", profile.name, profile.apps.join(", "));
        print("  ", &profile.pedals);
    }
    Ok(())
}
