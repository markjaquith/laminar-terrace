//! Run-at-login via a per-user launchd agent.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::config::home_dir;

pub const LABEL: &str = "com.markjaquith.laminar-terrace";

fn plist_path() -> PathBuf {
    home_dir()
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

pub fn log_path() -> PathBuf {
    home_dir().join("Library/Logs/laminar-terrace.log")
}

fn domain() -> String {
    // SAFETY: getuid has no preconditions.
    format!("gui/{}", unsafe { libc::getuid() })
}

pub fn install(config: Option<&Path>) -> Result<()> {
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .context("locating this executable")?;
    if exe.components().any(|c| c.as_os_str() == "target") {
        eprintln!(
            "note: installing a binary from a cargo target directory. Rebuilds change its \
             signature, so macOS may ask for Accessibility permission again. Consider \
             `cargo install --path .` and installing from ~/.cargo/bin."
        );
    }

    let mut args = vec![exe.display().to_string()];
    if let Some(config) = config {
        let config = std::path::absolute(config).context("resolving config path")?;
        args.push("--config".into());
        args.push(config.display().to_string());
    }
    args.push("run".into());

    let plist = plist(&args, &log_path());
    let path = plist_path();
    std::fs::create_dir_all(path.parent().expect("plist has parent"))?;
    std::fs::write(&path, plist).with_context(|| format!("writing {}", path.display()))?;

    // Replace any running instance.
    let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    launchctl(&["bootstrap", &domain(), &path.display().to_string()])?;

    println!("Installed and started {LABEL}");
    println!("  agent: {}", path.display());
    println!("  log:   {}", log_path().display());
    println!(
        "Grant Accessibility permission to {} if prompted.",
        exe.display()
    );
    Ok(())
}

pub fn uninstall() -> Result<()> {
    let path = plist_path();
    let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    match std::fs::remove_file(&path) {
        Ok(()) => println!("Stopped and removed {LABEL}"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("{LABEL} is not installed"),
        Err(e) => return Err(e).with_context(|| format!("removing {}", path.display())),
    }
    Ok(())
}

fn launchctl(args: &[&str]) -> Result<()> {
    let out = Command::new("launchctl")
        .args(args)
        .output()
        .context("running launchctl")?;
    if !out.status.success() {
        bail!(
            "launchctl {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

fn plist(args: &[String], log: &Path) -> String {
    let args: String = args.iter().fold(String::new(), |mut out, a| {
        let _ = writeln!(out, "\t\t<string>{}</string>", xml_escape(a));
        out
    });
    let log = xml_escape(&log.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
{args}	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ThrottleInterval</key>
	<integer>5</integer>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardOutPath</key>
	<string>{log}</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_contains_args_and_escapes() {
        let p = plist(
            &["/bin/lt".into(), "--config".into(), "/a&b.toml".into()],
            Path::new("/tmp/x.log"),
        );
        assert!(p.contains("<string>/bin/lt</string>"));
        assert!(p.contains("<string>/a&amp;b.toml</string>"));
        assert!(p.contains("<string>Interactive</string>"));
    }
}
