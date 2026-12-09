//! Command-line parsing. Hand-written because the interface is tiny and clap
//! accounted for about half of the binary.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;

const NAME: &str = env!("CARGO_PKG_NAME");
const CONFIG_HELP: &str =
    "  -c, --config <CONFIG>  Config file [default: ~/.config/laminar-terrace/config.toml]\n";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cli {
    pub config: Option<PathBuf>,
    pub command: Command,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    #[default]
    Run,
    Debug {
        send: bool,
    },
    Check,
    Probe,
    Install,
    Uninstall,
}

const COMMANDS: [(&str, &str); 6] = [
    ("run", "Run the pedal driver (default)"),
    (
        "debug",
        "Live TUI showing pedal presses and the keystrokes they trigger",
    ),
    (
        "check",
        "Validate the config file and print the resolved bindings",
    ),
    ("probe", "Print raw HID reports from the pedal"),
    ("install", "Start at login (and now) as Laminar Terrace.app"),
    ("uninstall", "Stop it and remove the app and launchd agent"),
];

/// Looks up a subcommand, returning its canonical name.
fn command_named(name: &str) -> Option<(&'static str, Command)> {
    let command = match name {
        "run" => Command::Run,
        "debug" => Command::Debug { send: false },
        "check" => Command::Check,
        "probe" => Command::Probe,
        "install" => Command::Install,
        "uninstall" => Command::Uninstall,
        _ => return None,
    };
    let (name, _) = COMMANDS.iter().find(|(n, _)| *n == name)?;
    Some((name, command))
}

/// What to do instead of running a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    /// Print to stdout and exit successfully (help, version).
    Print(String),
    /// Print to stderr and exit with status 2.
    Usage(String),
}

impl Exit {
    pub fn exit(self) -> ! {
        match self {
            Exit::Print(text) => {
                print!("{text}");
                std::process::exit(0)
            }
            Exit::Usage(text) => {
                eprint!("{text}");
                std::process::exit(2)
            }
        }
    }
}

pub fn parse() -> Cli {
    parse_from(std::env::args_os().skip(1)).unwrap_or_else(|exit| exit.exit())
}

pub fn parse_from(args: impl IntoIterator<Item = OsString>) -> Result<Cli, Exit> {
    let mut cli = Cli::default();
    let mut command: Option<(&str, Command)> = None;
    let mut help_for: Option<Option<&str>> = None;
    let mut args = args.into_iter();

    while let Some(arg) = args.next() {
        let name = command.map(|(name, _)| name);
        let Some(text) = arg.to_str() else {
            return Err(usage_error(
                &format!("invalid UTF-8 in argument '{}'", arg.display()),
                name,
            ));
        };
        let config_value = match text {
            "-c" | "--config" => Some(None),
            _ => text
                .strip_prefix("--config=")
                .or_else(|| text.strip_prefix("-c=").or_else(|| text.strip_prefix("-c")))
                .map(|v| Some(OsString::from(v))),
        };
        if let Some(value) = config_value {
            if cli.config.is_some() {
                return Err(usage_error(
                    "the argument '--config <CONFIG>' cannot be used multiple times",
                    name,
                ));
            }
            let value = value.or_else(|| args.next()).filter(|v| !v.is_empty());
            let Some(value) = value else {
                return Err(usage_error(
                    "a value is required for '--config <CONFIG>' but none was supplied",
                    None,
                ));
            };
            cli.config = Some(PathBuf::from(value));
            continue;
        }
        match (text, &mut command) {
            ("-h" | "--help", _) => {
                help_for.get_or_insert(name);
            }
            ("-V" | "--version", None) => {
                return Err(Exit::Print(format!(
                    "{NAME} {}\n",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            ("--send", Some((_, Command::Debug { send }))) => *send = true,
            ("help", None) => {
                let topic = args.next();
                let topic = topic.as_ref().and_then(|t| t.to_str());
                return match topic {
                    None => Err(Exit::Print(help(None))),
                    Some(t) if command_named(t).is_some() => {
                        Err(Exit::Print(help(command_named(t).map(|(n, _)| n))))
                    }
                    Some(t) => Err(usage_error(&format!("unrecognized subcommand '{t}'"), None)),
                };
            }
            (_, None) if !text.starts_with('-') => {
                let Some(found) = command_named(text) else {
                    return Err(usage_error(
                        &format!("unrecognized subcommand '{text}'"),
                        None,
                    ));
                };
                command = Some(found);
            }
            _ => {
                return Err(usage_error(
                    &format!("unexpected argument '{text}' found"),
                    name,
                ));
            }
        }
    }

    if let Some(topic) = help_for {
        return Err(Exit::Print(help(topic)));
    }
    if let Some((_, found)) = command {
        cli.command = found;
    }
    Ok(cli)
}

fn usage_line(command: Option<&str>) -> String {
    match command {
        Some(name) => format!("Usage: {NAME} {name} [OPTIONS]\n"),
        None => format!("Usage: {NAME} [OPTIONS] [COMMAND]\n"),
    }
}

fn usage_error(message: &str, command: Option<&str>) -> Exit {
    Exit::Usage(format!(
        "error: {message}\n\n{}\nFor more information, try '--help'.\n",
        usage_line(command)
    ))
}

pub fn help(command: Option<&str>) -> String {
    let mut out = String::new();
    let Some(name) = command else {
        let _ = write!(
            out,
            "{}\n\n{}\nCommands:\n",
            env!("CARGO_PKG_DESCRIPTION"),
            usage_line(None)
        );
        for (name, about) in COMMANDS {
            let _ = writeln!(out, "  {name:<10} {about}");
        }
        let _ = write!(
            out,
            "  {:<10} Print this message or the help of the given subcommand\n\n\
             Options:\n{CONFIG_HELP}  -h, --help             Print help\n  \
             -V, --version          Print version\n",
            "help"
        );
        return out;
    };
    let about = COMMANDS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("", |(_, about)| about);
    let _ = write!(
        out,
        "{about}\n\n{}\nOptions:\n{CONFIG_HELP}",
        usage_line(Some(name))
    );
    if name == "debug" {
        out.push_str(
            "      --send             Actually send keystrokes (default: dry run, only show them)\n",
        );
    }
    out.push_str("  -h, --help             Print help\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, Exit> {
        parse_from(args.iter().map(OsString::from))
    }

    fn ok(args: &[&str]) -> Cli {
        parse(args).unwrap_or_else(|e| panic!("{args:?} failed: {e:?}"))
    }

    fn usage(args: &[&str]) -> String {
        match parse(args) {
            Err(Exit::Usage(text)) => text,
            other => panic!("{args:?} should be a usage error, got {other:?}"),
        }
    }

    fn printed(args: &[&str]) -> String {
        match parse(args) {
            Err(Exit::Print(text)) => text,
            other => panic!("{args:?} should print, got {other:?}"),
        }
    }

    #[test]
    fn defaults_to_run() {
        assert_eq!(ok(&[]), Cli::default());
        assert_eq!(ok(&["run"]).command, Command::Run);
    }

    #[test]
    fn parses_commands() {
        assert_eq!(ok(&["check"]).command, Command::Check);
        assert_eq!(ok(&["probe"]).command, Command::Probe);
        assert_eq!(ok(&["install"]).command, Command::Install);
        assert_eq!(ok(&["uninstall"]).command, Command::Uninstall);
        assert_eq!(ok(&["debug"]).command, Command::Debug { send: false });
        assert_eq!(
            ok(&["debug", "--send"]).command,
            Command::Debug { send: true }
        );
    }

    #[test]
    fn config_in_any_position_and_form() {
        let want = Some(PathBuf::from("/a b.toml"));
        for args in [
            &["--config", "/a b.toml", "run"][..],
            &["run", "--config", "/a b.toml"],
            &["-c", "/a b.toml", "run"],
            &["run", "-c/a b.toml"],
            &["--config=/a b.toml"],
            &["-c=/a b.toml", "check"],
        ] {
            assert_eq!(ok(args).config, want, "{args:?}");
        }
    }

    #[test]
    fn rejects_bad_usage() {
        assert!(usage(&["bogus"]).contains("unrecognized subcommand 'bogus'"));
        assert!(usage(&["run", "--send"]).contains("unexpected argument '--send'"));
        assert!(usage(&["--send", "debug"]).contains("unexpected argument '--send'"));
        assert!(usage(&["run", "check"]).contains("unexpected argument 'check'"));
        assert!(usage(&["check", "-c"]).contains("a value is required"));
        assert!(usage(&["--config="]).contains("a value is required"));
        assert!(usage(&["-c", "a", "-c", "b"]).contains("cannot be used multiple times"));
        assert!(usage(&["run", "-V"]).contains("unexpected argument '-V'"));
        assert!(usage(&["--nope"]).contains("Usage: laminar-terrace [OPTIONS] [COMMAND]"));
        assert!(usage(&["debug", "--nope"]).contains("Usage: laminar-terrace debug [OPTIONS]"));
    }

    #[test]
    fn help_and_version() {
        assert!(printed(&["--help"]).contains("Commands:"));
        assert!(printed(&["-h", "debug"]).contains("Commands:"));
        assert!(printed(&["help"]).contains("Commands:"));
        assert!(printed(&["debug", "--help"]).contains("--send"));
        assert!(printed(&["help", "debug"]).contains("--send"));
        assert!(!printed(&["check", "-h"]).contains("--send"));
        assert_eq!(
            printed(&["--version"]),
            format!("laminar-terrace {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(usage(&["help", "bogus"]).contains("unrecognized subcommand"));
    }
}
