mod cli;
mod config;
mod daemon;
mod emit;
mod engine;
mod frontmost;
mod hid;
mod keys;
mod launchd;
mod pedal;
mod probe;
mod runtime;
mod tui;
mod watch;

use anyhow::Result;

use crate::cli::Command;

fn main() -> Result<()> {
    // The agent already runs in the background; opening the app does nothing.
    if launchd::opened_as_app() {
        return Ok(());
    }
    let cli = cli::parse();
    let command = cli.command;
    if let Command::Install = command {
        return launchd::install(cli.config.as_deref());
    }
    let config_path = cli.config.unwrap_or_else(config::default_path);
    match command {
        Command::Run => {
            use_space_efficient_malloc();
            daemon::run(config_path)
        }
        Command::Debug { send } => tui::run(config_path, send),
        Command::Check => check(&config_path),
        Command::Probe => probe::run(),
        Command::Install => unreachable!(),
        Command::Uninstall => launchd::uninstall(),
    }
}

/// Re-executes this process with macOS malloc's space-efficient mode, which
/// keeps about 1 MB less resident once the first keystroke has been posted.
/// malloc reads the setting at launch, so it can't be switched on later.
fn use_space_efficient_malloc() {
    use std::os::unix::process::CommandExt;

    const VAR: &str = "MallocSpaceEfficient";
    if std::env::var_os(VAR).is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // `exec` only returns on failure, in which case we carry on as we are.
    let _ = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(VAR, "1")
        .exec();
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
