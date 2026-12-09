use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Instant;

use anyhow::{Context, Result};

use crate::emit::Emitter;
use crate::engine::{Output, OutputKind, Reason};
use crate::pedal::{self, Edge};
use crate::runtime::{Event, Msg, Runtime};
use crate::watch::{self, WatchEvent};

pub fn run(config_path: PathBuf) -> Result<()> {
    if !Emitter::has_permission(true) {
        log(
            "warning: no Accessibility permission; keystrokes will be dropped. \
             Grant it in System Settings → Privacy & Security → Accessibility, then restart.",
        );
    }

    let (tx, rx) = mpsc::channel();
    let (mut rt, loaded) = Runtime::new(config_path, Some(Emitter::new()));
    log(&format!("config: {}", rt.config_path.display()));
    log_event(&rt, &loaded);

    let watcher_tx = tx.clone();
    let watching = watch::spawn(&rt.config_path, true, move |event| {
        let msg = match event {
            WatchEvent::ConfigChanged => Msg::ConfigChanged,
            WatchEvent::Shutdown => Msg::Shutdown,
        };
        watcher_tx.send(msg).is_ok()
    })
    .context("starting config and signal watcher")?;
    if let Some(err) = watching.config_error {
        log(&format!("warning: not watching config for changes: {err}"));
    }
    pedal::spawn_reader(tx);

    loop {
        let msg = match rt.next_deadline() {
            Some(deadline) => {
                match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            None => match rx.recv() {
                Ok(msg) => Some(msg),
                Err(_) => break,
            },
        };
        let now = Instant::now();
        let shutting_down = matches!(msg, Some(Msg::Shutdown));
        let events = match msg {
            Some(msg) => rt.handle(msg, now),
            None => rt.tick(now),
        };
        for event in &events {
            log_event(&rt, event);
        }
        if shutting_down {
            log("shutting down");
            break;
        }
    }
    Ok(())
}

fn log_event(rt: &Runtime, event: &Event) {
    let line = match event {
        Event::Connected => "pedal connected".to_string(),
        Event::Disconnected(reason) => format!("pedal unavailable: {reason}"),
        Event::Edge { edge, app } => {
            let (pedal, dir) = match edge {
                Edge::Down(p) => (p, "down"),
                Edge::Up(p) => (p, "up"),
            };
            match app {
                Some(app) => format!("{pedal} {dir} in {app}"),
                None => format!("{pedal} {dir}"),
            }
        }
        Event::Output(output) => describe_output(output),
        Event::ConfigLoaded { missing: true } => format!(
            "config not found at {}; pedals do nothing until it exists",
            rt.config_path.display()
        ),
        Event::ConfigLoaded { missing: false } => "config loaded".to_string(),
        Event::ConfigError(err) => format!("config error (keeping previous config): {err}"),
    };
    log(&line);
}

pub fn describe_output(o: &Output) -> String {
    let verb = match o.kind {
        OutputKind::Press => "press",
        OutputKind::HoldStart => "hold start",
        OutputKind::HoldEnd => "hold end",
    };
    let why = match o.reason {
        Reason::Down => "on pedal down".to_string(),
        Reason::Tap(d) => format!("tap, released after {}ms", d.as_millis()),
        Reason::Threshold(d) => format!("held past {}ms", d.as_millis()),
        Reason::Up(d) => format!("released after {}ms", d.as_millis()),
        Reason::Released => "forced release".to_string(),
    };
    let profile = o
        .profile
        .as_ref()
        .map_or_else(String::new, |p| format!(" [profile {p}]"));
    format!("  → {} {verb} {} ({why}){profile}", o.pedal, o.action)
}

pub fn log(msg: &str) {
    eprintln!("{} {msg}", timestamp());
}

/// Local time as `YYYY-MM-DD HH:MM:SS.mmm`.
pub fn timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = libc::time_t::try_from(now.as_secs()).unwrap_or_default();
    // SAFETY: localtime_r only writes to the provided tm.
    let tm = unsafe {
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&raw const secs, &raw mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        now.subsec_millis()
    )
}
