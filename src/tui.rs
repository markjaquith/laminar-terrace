//! `laminar-terrace debug`: live view of pedal presses and the keystrokes they
//! would send (or do send, with `--send`).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use ratatui::crossterm::event::{self, Event as TermEvent, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

use crate::config::{AppInfo, Binding, Resolved};
use crate::daemon::timestamp;
use crate::emit::Emitter;
use crate::engine::{Output, OutputKind, Phase, Reason};
use crate::frontmost::frontmost_app;
use crate::pedal::{self, DeviceEvent, Edge, Pedal};
use crate::runtime::{self, Event, Msg, Runtime};

const MAX_LOG: usize = 500;
const IDLE_REFRESH: Duration = Duration::from_millis(250);
const ACTIVE_REFRESH: Duration = Duration::from_millis(50);

enum Ui {
    Rt(Msg),
    Term(TermEvent),
}

impl From<DeviceEvent> for Ui {
    fn from(event: DeviceEvent) -> Self {
        Ui::Rt(Msg::Device(event))
    }
}

struct App {
    rt: Runtime,
    log: VecDeque<Line<'static>>,
    front: Option<AppInfo>,
    last_disconnect: Option<String>,
    status: Option<String>,
}

pub fn run(config_path: PathBuf, send: bool) -> Result<()> {
    let emitter = send.then(|| {
        Emitter::has_permission(true);
        Emitter::new()
    });
    let (tx, rx) = mpsc::channel::<Ui>();
    let (rt, loaded) = Runtime::new(config_path, emitter);
    let mut app = App {
        rt,
        log: VecDeque::new(),
        front: frontmost_app(),
        last_disconnect: None,
        status: None,
    };
    app.record(&loaded);

    let reload = tx.clone();
    let _watcher = runtime::watch_config(&app.rt.config_path, move || {
        let _ = reload.send(Ui::Rt(Msg::ConfigChanged));
    })
    .ok();
    pedal::spawn_reader(tx.clone());
    spawn_terminal_reader(tx);

    let mut terminal = ratatui::init();
    let result = app.run(&mut terminal, &rx);
    ratatui::restore();
    // Never leave keys held down.
    app.rt.handle(Msg::Shutdown, Instant::now());
    result
}

fn spawn_terminal_reader(tx: Sender<Ui>) {
    thread::Builder::new()
        .name("terminal-input".into())
        .spawn(move || {
            while let Ok(ev) = event::read() {
                if tx.send(Ui::Term(ev)).is_err() {
                    break;
                }
            }
        })
        .expect("spawning terminal input thread");
}

impl App {
    fn run(&mut self, terminal: &mut DefaultTerminal, rx: &mpsc::Receiver<Ui>) -> Result<()> {
        let mut next_front = Instant::now() + IDLE_REFRESH;
        loop {
            terminal.draw(|f| self.draw(f))?;

            let now = Instant::now();
            let refresh = if self.any_down() {
                ACTIVE_REFRESH
            } else {
                IDLE_REFRESH
            };
            let wake = [Some(now + refresh), self.rt.next_deadline()]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(now);
            let msg = match rx.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };

            let now = Instant::now();
            let events = match msg {
                Some(Ui::Rt(msg)) => self.rt.handle(msg, now),
                Some(Ui::Term(ev)) => {
                    if self.on_term(&ev) {
                        return Ok(());
                    }
                    Vec::new()
                }
                None => self.rt.tick(now),
            };
            for event in &events {
                self.record(event);
            }
            if now >= next_front {
                self.front = frontmost_app();
                next_front = now + IDLE_REFRESH;
            }
        }
    }

    /// Returns true to quit.
    fn on_term(&mut self, ev: &TermEvent) -> bool {
        let TermEvent::Key(key) = ev else {
            return false;
        };
        if key.kind != KeyEventKind::Press {
            return false;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return true,
            KeyCode::Char('c') => self.log.clear(),
            KeyCode::Char('r') => {
                let event = self.rt.reload();
                self.record(&event);
            }
            KeyCode::Char('s') => self.toggle_send(),
            _ => {}
        }
        false
    }

    fn toggle_send(&mut self) {
        // Release anything held with the current mode before switching.
        for event in self.rt.handle(Msg::Shutdown, Instant::now()) {
            self.record(&event);
        }
        if self.rt.emitter.take().is_some() {
            self.status = Some("Dry run: keystrokes are not sent".into());
        } else if Emitter::has_permission(true) {
            self.rt.emitter = Some(Emitter::new());
            self.status = Some("Live: keystrokes are sent".into());
        } else {
            self.status =
                Some("No Accessibility permission; grant it to this terminal and retry".into());
        }
    }

    fn any_down(&self) -> bool {
        Pedal::ALL
            .iter()
            .any(|p| *self.rt.engine.phase(*p) != Phase::Idle)
    }

    fn record(&mut self, event: &Event) {
        let time = Span::styled(format!("{} ", &timestamp()[11..]), Style::new().dark_gray());
        let body: Vec<Span<'static>> = match event {
            Event::Connected => {
                self.last_disconnect = None;
                vec!["pedal connected".green()]
            }
            Event::Disconnected(reason) => {
                if self.last_disconnect.as_deref() == Some(reason) {
                    return;
                }
                self.last_disconnect = Some(reason.clone());
                vec![format!("pedal unavailable: {reason}").red()]
            }
            Event::Edge { edge, app } => {
                let (pedal, arrow) = match edge {
                    Edge::Down(p) => (p, "↓ down"),
                    Edge::Up(p) => (p, "↑ up"),
                };
                let mut spans = vec![
                    Span::styled(format!("{pedal:<6} "), Style::new().bold()),
                    arrow.into(),
                ];
                if let Some(app) = app {
                    spans.push(format!("  in {app}").dark_gray());
                }
                spans
            }
            Event::Output(o) => output_spans(o),
            Event::ConfigLoaded { missing: true } => vec![
                format!(
                    "no config at {}; pedals do nothing",
                    self.rt.config_path.display()
                )
                .yellow(),
            ],
            Event::ConfigLoaded { missing: false } => vec!["config loaded".green()],
            Event::ConfigError(err) => vec![format!("config error: {err}").red()],
        };
        let mut spans = vec![time];
        spans.extend(body);
        self.log.push_back(Line::from(spans));
        while self.log.len() > MAX_LOG {
            self.log.pop_front();
        }
    }

    fn draw(&self, f: &mut Frame) {
        let [header, pedals, log, footer] = Layout::vertical([
            Constraint::Length(6),
            Constraint::Length(8),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .areas(f.area());
        self.draw_header(f, header);
        let cols = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(pedals);
        for (pedal, area) in Pedal::ALL.into_iter().zip(cols.iter()) {
            self.draw_pedal(f, pedal, *area);
        }
        self.draw_log(f, log);
        let help = Line::from(vec![
            " q".bold(),
            " quit  ".into(),
            "s".bold(),
            " toggle sending  ".into(),
            "c".bold(),
            " clear log  ".into(),
            "r".bold(),
            " reload config".into(),
        ])
        .dark_gray();
        f.render_widget(help, footer);
    }

    fn draw_header(&self, f: &mut Frame, area: Rect) {
        let device = if self.rt.connected {
            "● connected".green()
        } else {
            let why = self.last_disconnect.as_deref().unwrap_or("waiting");
            format!("○ {why}").red()
        };
        let mode = if self.rt.emitter.is_some() && !Emitter::has_permission(false) {
            "LIVE, but no Accessibility permission: keystrokes are dropped"
                .black()
                .on_red()
        } else if self.rt.emitter.is_some() {
            "LIVE: keystrokes are sent".black().on_green()
        } else {
            "DRY RUN: keystrokes are only shown".black().on_yellow()
        };
        let config = match &self.rt.config_error {
            Some(err) => format!("✗ {err}").red(),
            None if !self.rt.config_path.exists() => "missing".yellow(),
            None => "✓".green(),
        };
        let profile = self
            .rt
            .config
            .profile_for(self.front.as_ref())
            .map_or_else(|| "base".into(), |p| format!("profile {:?}", p.name));
        let front = self
            .front
            .as_ref()
            .map_or_else(|| "unknown".into(), ToString::to_string);
        let label = |s: &'static str| Span::styled(format!("{s:<8}"), Style::new().dark_gray());
        let lines = vec![
            Line::from(vec![label("pedal"), device]),
            Line::from(vec![label("mode"), mode]),
            Line::from(vec![
                label("config"),
                format!("{} ", tilde(&self.rt.config_path)).into(),
                config,
            ]),
            Line::from(vec![
                label("app"),
                front.into(),
                format!("  → {profile}").dark_gray(),
            ]),
        ];
        let mut block = Block::bordered().title(" Laminar Terrace · debug ".bold());
        if let Some(status) = &self.status {
            block = block.title_bottom(format!(" {status} ").italic());
        }
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_pedal(&self, f: &mut Frame, pedal: Pedal, area: Rect) {
        let now = Instant::now();
        let ms = |since: Instant| now.saturating_duration_since(since).as_millis();
        let (state, color) = match self.rt.engine.phase(pedal) {
            Phase::Idle => (Line::from("○ up".dark_gray()), Color::DarkGray),
            Phase::Down { since } => (
                Line::from(format!("● down {}ms", ms(*since)).cyan()),
                Color::Cyan,
            ),
            Phase::Pending {
                since, resolved, ..
            } => (
                Line::from(
                    format!(
                        "◐ tap or hold? {}/{}ms",
                        ms(*since),
                        resolved.binding.hold_threshold.as_millis()
                    )
                    .yellow(),
                ),
                Color::Yellow,
            ),
            Phase::Holding { since, action, .. } => (
                Line::from(vec![
                    "▶ HOLDING ".green().bold(),
                    action.to_string().green(),
                    format!(" {}ms", ms(*since)).green(),
                ]),
                Color::Green,
            ),
        };

        let resolved = self.rt.config.resolve(pedal, self.front.as_ref());
        let mut lines = vec![state, Line::default()];
        lines.extend(binding_lines(resolved.as_ref()));

        let block = Block::bordered()
            .title(format!(" {} ", pedal.to_string().to_uppercase()).bold())
            .border_style(Style::new().fg(color));
        f.render_widget(
            Paragraph::new(lines)
                .block(block)
                .wrap(Wrap { trim: false }),
            area,
        );
    }

    fn draw_log(&self, f: &mut Frame, area: Rect) {
        let height = usize::from(area.height.saturating_sub(2));
        let lines: Vec<Line> = self
            .log
            .iter()
            .skip(self.log.len().saturating_sub(height))
            .cloned()
            .collect();
        let block = Block::bordered().title(" events ");
        f.render_widget(Paragraph::new(lines).block(block), area);
    }
}

fn binding_lines(resolved: Option<&Resolved>) -> Vec<Line<'static>> {
    let Some(Resolved { binding, profile }) = resolved else {
        return vec![Line::from("unbound".dark_gray())];
    };
    let Binding {
        press,
        hold,
        hold_threshold,
    } = binding;
    let t = hold_threshold.as_millis();
    let mut lines = Vec::new();
    let mut add = |verb: &'static str, action: &crate::config::Action, when: String| {
        lines.push(Line::from(vec![verb.bold(), action.to_string().into()]));
        lines.push(Line::from(format!("      {when}").dark_gray()));
    };
    match (press, hold) {
        (None, None) => lines.push(Line::from("disabled".dark_gray())),
        (Some(p), None) => add("press ", p, "once, on down".into()),
        (None, Some(h)) => add("hold  ", h, "while down".into()),
        (Some(p), Some(h)) => {
            add("press ", p, format!("tap < {t}ms"));
            add("hold  ", h, format!("after {t}ms"));
        }
    }
    if let Some(profile) = profile {
        lines.push(Line::from(format!("profile {profile:?}").dark_gray()));
    }
    lines
}

fn output_spans(o: &Output) -> Vec<Span<'static>> {
    let (verb, color, effect) = match o.kind {
        OutputKind::Press => ("PRESS  ", Color::Magenta, "sent once"),
        OutputKind::HoldStart => ("HOLD   ", Color::Green, "keys down"),
        OutputKind::HoldEnd => ("RELEASE", Color::Blue, "keys up"),
    };
    let why = match o.reason {
        Reason::Down => "on down".to_string(),
        Reason::Tap(d) => format!("tap {}ms", d.as_millis()),
        Reason::Threshold(d) => format!("after {}ms", d.as_millis()),
        Reason::Up(d) => format!("held {}ms", d.as_millis()),
        Reason::Released => "forced".to_string(),
    };
    let style = Style::new().fg(color);
    let mut spans = vec![
        Span::raw(format!("{:<6} ", o.pedal)),
        Span::styled(format!("{verb} "), style.add_modifier(Modifier::BOLD)),
        Span::styled(format!("{:<6}", o.action.short()), style),
        format!(" {effect} · {why}").dark_gray(),
    ];
    if let Some(p) = &o.profile {
        spans.push(format!(" · {p}").dark_gray());
    }
    spans
}

fn tilde(path: &std::path::Path) -> String {
    let home = crate::config::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) if home.as_os_str().len() > 1 => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}
