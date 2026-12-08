//! Glue shared by the daemon and the debug TUI: device events in, actions out.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};

use crate::config::{AppInfo, Config};
use crate::emit::Emitter;
use crate::engine::{Engine, Output};
use crate::frontmost::frontmost_app;
use crate::pedal::{DeviceEvent, Edge};

const RELOAD_DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Debug)]
pub enum Msg {
    Device(DeviceEvent),
    ConfigChanged,
    Shutdown,
}

impl From<DeviceEvent> for Msg {
    fn from(event: DeviceEvent) -> Self {
        Msg::Device(event)
    }
}

/// Something worth logging or displaying.
#[derive(Debug, Clone)]
pub enum Event {
    Connected,
    Disconnected(String),
    Edge { edge: Edge, app: Option<AppInfo> },
    Output(Output),
    ConfigLoaded { missing: bool },
    ConfigError(String),
}

pub struct Runtime {
    pub config_path: PathBuf,
    pub config: Config,
    pub config_error: Option<String>,
    pub connected: bool,
    pub engine: Engine,
    /// `None` means dry run: outputs are reported but not sent.
    pub emitter: Option<Emitter>,
    reload_at: Option<Instant>,
}

impl Runtime {
    /// Loads the config. Returns the runtime and the load result event.
    pub fn new(config_path: PathBuf, emitter: Option<Emitter>) -> (Self, Event) {
        let mut rt = Self {
            config_path,
            config: Config::default(),
            config_error: None,
            connected: false,
            engine: Engine::default(),
            emitter,
            reload_at: None,
        };
        let event = rt.reload();
        (rt, event)
    }

    pub fn reload(&mut self) -> Event {
        if !self.config_path.exists() {
            self.config = Config::default();
            self.config_error = None;
            return Event::ConfigLoaded { missing: true };
        }
        match Config::load(&self.config_path) {
            Ok(config) => {
                self.config = config;
                self.config_error = None;
                Event::ConfigLoaded { missing: false }
            }
            Err(err) => {
                // Keep the last good config.
                let msg = format!("{err:#}");
                self.config_error = Some(msg.clone());
                Event::ConfigError(msg)
            }
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        [self.engine.next_deadline(), self.reload_at]
            .into_iter()
            .flatten()
            .min()
    }

    pub fn handle(&mut self, msg: Msg, now: Instant) -> Vec<Event> {
        let mut events = self.tick(now);
        match msg {
            Msg::Device(DeviceEvent::Connected) => {
                self.connected = true;
                events.push(Event::Connected);
            }
            Msg::Device(DeviceEvent::Disconnected(reason)) => {
                self.connected = false;
                dispatch(
                    self.emitter.as_ref(),
                    self.engine.release_all(),
                    &mut events,
                );
                events.push(Event::Disconnected(reason));
            }
            Msg::Device(DeviceEvent::Edge(edge)) => self.edge(edge, now, &mut events),
            Msg::ConfigChanged => self.reload_at = Some(now + RELOAD_DEBOUNCE),
            Msg::Shutdown => dispatch(
                self.emitter.as_ref(),
                self.engine.release_all(),
                &mut events,
            ),
        }
        events
    }

    /// Handles timers: tap/hold thresholds and debounced config reloads.
    pub fn tick(&mut self, now: Instant) -> Vec<Event> {
        let mut events = Vec::new();
        if self.reload_at.is_some_and(|at| now >= at) {
            self.reload_at = None;
            events.push(self.reload());
        }
        dispatch(self.emitter.as_ref(), self.engine.tick(now), &mut events);
        events
    }

    fn edge(&mut self, edge: Edge, now: Instant, events: &mut Vec<Event>) {
        match edge {
            Edge::Down(pedal) => {
                let app = self.config.has_profiles().then(frontmost_app).flatten();
                let resolved = self.config.resolve(pedal, app.as_ref());
                events.push(Event::Edge { edge, app });
                dispatch(
                    self.emitter.as_ref(),
                    self.engine.down(pedal, resolved, now),
                    events,
                );
            }
            Edge::Up(pedal) => {
                events.push(Event::Edge { edge, app: None });
                dispatch(self.emitter.as_ref(), self.engine.up(pedal, now), events);
            }
        }
    }
}

fn dispatch(emitter: Option<&Emitter>, outputs: Vec<Output>, events: &mut Vec<Event>) {
    for output in outputs {
        if let Some(emitter) = emitter {
            emitter.emit(&output);
        }
        events.push(Event::Output(output));
    }
}

/// Watches the config file's directory and sends [`Msg::ConfigChanged`] on
/// changes to the file. Keep the returned watcher alive.
pub fn watch_config(path: &Path, tx: Sender<Msg>) -> notify::Result<notify::RecommendedWatcher> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let _ = std::fs::create_dir_all(&dir);
    let name = path.file_name().map(ToOwned::to_owned);
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res
            && event.paths.iter().any(|p| p.file_name() == name.as_deref())
        {
            let _ = tx.send(Msg::ConfigChanged);
        }
    })?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}
