//! Run-at-login via a per-user launchd agent.
//!
//! The agent runs a copy of this binary inside `~/Applications/Laminar
//! Terrace.app`. macOS names background items after the executable's file
//! name and lists Accessibility permissions by app name, so this makes both
//! read "Laminar Terrace" while the command stays `laminar-terrace`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::config::home_dir;

pub const LABEL: &str = "com.markjaquith.laminar-terrace";
pub const APP_NAME: &str = "Laminar Terrace";

pub fn app_path() -> PathBuf {
    home_dir()
        .join("Applications")
        .join(format!("{APP_NAME}.app"))
}

/// The executable inside the app bundle.
pub fn app_executable() -> PathBuf {
    app_path().join("Contents/MacOS").join(APP_NAME)
}

/// Whether this process is the app bundle's copy, opened with no arguments
/// (from Finder or Spotlight). The agent always passes `run`.
pub fn opened_as_app() -> bool {
    std::env::args_os().len() == 1
        && std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .is_ok_and(|exe| exe.ends_with(Path::new("Contents/MacOS").join(APP_NAME)))
}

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

    let app = app_path();
    let staged = stage_app(&exe, &app)?;
    // Ad-hoc signing is deterministic, so an unchanged build signs to the
    // same bytes as the installed copy.
    let changed = binary_changed(
        &staged.join("Contents/MacOS").join(APP_NAME),
        &app_executable(),
    );
    // Stop the agent before replacing the binary it runs.
    let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    remove_app(&app)?;
    std::fs::rename(&staged, &app)
        .with_context(|| format!("moving the app to {}", app.display()))?;

    let mut args = vec![app_executable().display().to_string()];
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

    if changed {
        // macOS ties the permission to the exact build, and a stale record for
        // the bundle ID blocks the new build without asking. Clearing it makes
        // macOS prompt again when the agent starts.
        for service in ["PostEvent", "Accessibility"] {
            let _ = Command::new("tccutil")
                .args(["reset", service, LABEL])
                .output();
        }
    }
    launchctl(&["bootstrap", &domain(), &path.display().to_string()])?;

    println!("Installed and started {LABEL}");
    println!("  app:   {}", app.display());
    println!("  agent: {}", path.display());
    println!("  log:   {}", log_path().display());
    if changed {
        println!("macOS will ask for Accessibility permission for {APP_NAME}. Allow it.");
    }
    Ok(())
}

/// Whether `new` differs from the installed copy at `installed`.
fn binary_changed(new: &Path, installed: &Path) -> bool {
    match (std::fs::read(new), std::fs::read(installed)) {
        (Ok(new), Ok(installed)) => new != installed,
        _ => true,
    }
}

/// Builds the app bundle around a copy of `exe` next to `app`, and returns
/// where it is.
fn stage_app(exe: &Path, app: &Path) -> Result<PathBuf> {
    let parent = app.parent().expect("app has parent");
    std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let staging = parent.join(format!(".{APP_NAME}.app.new"));
    let _ = std::fs::remove_dir_all(&staging);

    let contents = staging.join("Contents");
    let macos = contents.join("MacOS");
    std::fs::create_dir_all(&macos).with_context(|| format!("creating {}", macos.display()))?;
    std::fs::write(contents.join("Info.plist"), info_plist())
        .context("writing the app's Info.plist")?;
    std::fs::copy(exe, macos.join(APP_NAME))
        .with_context(|| format!("copying {} into the app", exe.display()))?;
    // Sign the bundle so its identity is the bundle ID rather than the bare
    // binary's. Not essential, so a failure is only a warning.
    match Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(&staging)
        .output()
    {
        Ok(out) if out.status.success() => {}
        Ok(out) => eprintln!(
            "warning: signing the app failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(e) => eprintln!("warning: signing the app failed: {e}"),
    }

    Ok(staging)
}

fn remove_app(app: &Path) -> Result<()> {
    match std::fs::remove_dir_all(app) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("removing {}", app.display()))
        }
        _ => Ok(()),
    }
}

fn info_plist() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>{LABEL}</string>
	<key>CFBundleName</key>
	<string>{APP_NAME}</string>
	<key>CFBundleDisplayName</key>
	<string>{APP_NAME}</string>
	<key>CFBundleExecutable</key>
	<string>{APP_NAME}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>LSUIElement</key>
	<true/>
</dict>
</plist>
"#
    )
}

pub fn uninstall() -> Result<()> {
    let path = plist_path();
    let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    let app = app_path();
    let had_app = app.exists();
    remove_app(&app)?;
    match std::fs::remove_file(&path) {
        Ok(()) => println!("Stopped and removed {LABEL}"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && had_app => {
            println!("Removed {}", app.display());
        }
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

    #[test]
    fn detects_changed_binaries() {
        let dir = std::env::temp_dir().join(format!("lt-binary-changed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, missing) = (dir.join("a"), dir.join("b"), dir.join("missing"));
        std::fs::write(&a, b"one").unwrap();
        std::fs::write(&b, b"one").unwrap();
        assert!(!binary_changed(&a, &b));
        std::fs::write(&b, b"two").unwrap();
        assert!(binary_changed(&a, &b));
        assert!(binary_changed(&a, &missing));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn info_plist_names_the_app() {
        let p = info_plist();
        assert!(p.contains("<key>CFBundleExecutable</key>\n\t<string>Laminar Terrace</string>"));
        assert!(p.contains("<key>CFBundleName</key>\n\t<string>Laminar Terrace</string>"));
        assert!(p.contains(&format!("<string>{LABEL}</string>")));
    }
}
