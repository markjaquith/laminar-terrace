use std::fmt;
use std::sync::mpsc::Sender;
use std::thread;

use serde::Deserialize;

use crate::hid::{self, HidEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pedal {
    Left,
    Center,
    Right,
}

impl Pedal {
    pub const ALL: [Pedal; 3] = [Pedal::Left, Pedal::Center, Pedal::Right];

    pub fn index(self) -> usize {
        self as usize
    }
}

impl fmt::Display for Pedal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Pedal::Left => "left",
            Pedal::Center => "center",
            Pedal::Right => "right",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Down(Pedal),
    Up(Pedal),
}

#[derive(Debug)]
pub enum DeviceEvent {
    Connected,
    Disconnected(String),
    Edge(Edge),
}

/// Pressed state of each pedal, indexed by [`Pedal::index`].
pub type PedalState = [bool; 3];

/// Parses an input report: `[0x01, 0x00, count, 0x00, left, center, right, ..]`.
pub fn parse_report(report: &[u8]) -> Option<PedalState> {
    match report {
        [0x01, _, _, _, left, center, right, ..] => Some([*left != 0, *center != 0, *right != 0]),
        _ => None,
    }
}

/// Returns the down/up edges between two states, in pedal order.
pub fn edges(prev: PedalState, next: PedalState) -> impl Iterator<Item = Edge> {
    Pedal::ALL
        .into_iter()
        .filter_map(move |p| match (prev[p.index()], next[p.index()]) {
            (false, true) => Some(Edge::Down(p)),
            (true, false) => Some(Edge::Up(p)),
            _ => None,
        })
}

/// Spawns a thread that watches for the pedal and forwards events until the
/// receiver hangs up. The thread sleeps until the pedal does something.
pub fn spawn_reader<T>(tx: Sender<T>) -> thread::JoinHandle<()>
where
    T: From<DeviceEvent> + Send + 'static,
{
    thread::Builder::new()
        .name("pedal-reader".into())
        .spawn(move || {
            let send = |event: DeviceEvent| tx.send(T::from(event)).is_ok();
            let mut state: PedalState = [false; 3];
            hid::run(|event| match event {
                HidEvent::Opened => {
                    state = [false; 3];
                    send(DeviceEvent::Connected)
                }
                HidEvent::Unavailable(reason) => send(DeviceEvent::Disconnected(reason)),
                HidEvent::Report(report) => {
                    let Some(next) = parse_report(report) else {
                        return true;
                    };
                    let prev = std::mem::replace(&mut state, next);
                    edges(prev, next).all(|edge| send(DeviceEvent::Edge(edge)))
                }
            });
        })
        .expect("spawning pedal reader thread")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_captured_reports() {
        assert_eq!(
            parse_report(&[1, 0, 3, 0, 1, 0, 0, 0]),
            Some([true, false, false])
        );
        assert_eq!(
            parse_report(&[1, 0, 3, 0, 0, 1, 0, 0]),
            Some([false, true, false])
        );
        assert_eq!(
            parse_report(&[1, 0, 3, 0, 0, 0, 1, 0]),
            Some([false, false, true])
        );
        assert_eq!(
            parse_report(&[1, 0, 3, 0, 0, 0, 0, 0]),
            Some([false, false, false])
        );
    }

    #[test]
    fn rejects_short_or_foreign_reports() {
        assert_eq!(parse_report(&[1, 0, 3]), None);
        assert_eq!(parse_report(&[2, 0, 3, 0, 1, 0, 0, 0]), None);
    }

    #[test]
    fn computes_edges() {
        let got: Vec<_> = edges([true, false, false], [false, true, true]).collect();
        assert_eq!(
            got,
            vec![
                Edge::Up(Pedal::Left),
                Edge::Down(Pedal::Center),
                Edge::Down(Pedal::Right)
            ]
        );
        assert_eq!(edges([true; 3], [true; 3]).count(), 0);
    }
}
