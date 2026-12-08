use std::fmt;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use serde::Deserialize;

pub const ELGATO_VID: u16 = 0x0fd9;
pub const PEDAL_PID: u16 = 0x0086;

const RECONNECT_INTERVAL: Duration = Duration::from_secs(1);
const READ_TIMEOUT_MS: i32 = 1000;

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

/// Spawns a thread that keeps the pedal open, reconnecting as needed, and
/// forwards events until the receiver hangs up.
pub fn spawn_reader<T>(tx: Sender<T>) -> thread::JoinHandle<()>
where
    T: From<DeviceEvent> + Send + 'static,
{
    thread::Builder::new()
        .name("pedal-reader".into())
        .spawn(move || reader_loop(&tx))
        .expect("spawning pedal reader thread")
}

fn reader_loop<T: From<DeviceEvent>>(tx: &Sender<T>) {
    let send = |event: DeviceEvent| tx.send(T::from(event)).is_ok();
    let mut api: Option<HidApi> = None;
    let mut last_error = String::new();

    loop {
        let device = match open(&mut api) {
            Ok(device) => device,
            Err(err) => {
                if err != last_error {
                    if !send(DeviceEvent::Disconnected(err.clone())) {
                        return;
                    }
                    last_error = err;
                }
                thread::sleep(RECONNECT_INTERVAL);
                continue;
            }
        };
        last_error.clear();
        if !send(DeviceEvent::Connected) {
            return;
        }

        let reason = match pump(&device, &send) {
            Some(reason) => reason,
            None => return,
        };
        if !send(DeviceEvent::Disconnected(reason.clone())) {
            return;
        }
        last_error = reason;
        thread::sleep(RECONNECT_INTERVAL);
    }
}

fn open(api: &mut Option<HidApi>) -> Result<HidDevice, String> {
    let api = match api {
        Some(api) => {
            api.refresh_devices().map_err(|e| e.to_string())?;
            api
        }
        None => api.insert(HidApi::new().map_err(|e| e.to_string())?),
    };
    let info = api
        .device_list()
        .find(|d| d.vendor_id() == ELGATO_VID && d.product_id() == PEDAL_PID)
        .ok_or_else(|| "Stream Deck Pedal not found".to_string())?;
    info.open_device(api).map_err(|e| {
        let msg = e.to_string();
        if msg.contains("exclusive access") {
            "pedal is in use by another app (quit the Stream Deck app or another laminar-terrace)"
                .to_string()
        } else {
            msg
        }
    })
}

/// Reads reports until an error. Returns `None` if the receiver hung up.
fn pump(device: &HidDevice, send: &impl Fn(DeviceEvent) -> bool) -> Option<String> {
    let mut state: PedalState = [false; 3];
    let mut buf = [0u8; 64];
    loop {
        match device.read_timeout(&mut buf, READ_TIMEOUT_MS) {
            Ok(0) => {}
            Ok(n) => {
                if let Some(next) = parse_report(&buf[..n]) {
                    for edge in edges(state, next) {
                        if !send(DeviceEvent::Edge(edge)) {
                            return None;
                        }
                    }
                    state = next;
                }
            }
            Err(err) => return Some(err.to_string()),
        }
    }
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
