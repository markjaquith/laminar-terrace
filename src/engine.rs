//! Pure press / hold / tap-or-hold state machine. Time is injected so it can
//! be tested without sleeping.

use std::time::{Duration, Instant};

use crate::config::{Action, Resolved};
use crate::pedal::Pedal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputKind {
    /// Send the action once (down + up).
    Press,
    /// Start holding the action down.
    HoldStart,
    /// Release a held action.
    HoldEnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub pedal: Pedal,
    pub kind: OutputKind,
    pub action: Action,
    pub profile: Option<String>,
    /// Why this happened, for logs and the debug UI.
    pub reason: Reason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Pedal went down; immediate press or hold.
    Down,
    /// Pedal released before the hold threshold.
    Tap(Duration),
    /// Pedal stayed down past the hold threshold.
    Threshold(Duration),
    /// Pedal went up.
    Up(Duration),
    /// Device lost or shutting down.
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// Down, nothing (more) to do until release.
    Down {
        since: Instant,
    },
    /// Down with both press and hold configured; waiting to see which.
    Pending {
        since: Instant,
        deadline: Instant,
        resolved: Box<Resolved>,
    },
    Holding {
        since: Instant,
        action: Action,
        profile: Option<String>,
    },
}

#[derive(Debug)]
pub struct Engine {
    phases: [Phase; 3],
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            phases: [Phase::Idle, Phase::Idle, Phase::Idle],
        }
    }
}

impl Engine {
    pub fn phase(&self, pedal: Pedal) -> &Phase {
        &self.phases[pedal.index()]
    }

    /// Handles a pedal going down with its binding resolved at this moment.
    pub fn down(&mut self, pedal: Pedal, resolved: Option<Resolved>, now: Instant) -> Vec<Output> {
        let slot = &mut self.phases[pedal.index()];
        if *slot != Phase::Idle {
            return Vec::new();
        }
        let Some(resolved) = resolved else {
            *slot = Phase::Down { since: now };
            return Vec::new();
        };
        let b = &resolved.binding;
        match (&b.press, &b.hold) {
            (Some(_), Some(_)) => {
                *slot = Phase::Pending {
                    since: now,
                    deadline: now + b.hold_threshold,
                    resolved: Box::new(resolved),
                };
                Vec::new()
            }
            (None, Some(hold)) => {
                let out = output(pedal, OutputKind::HoldStart, hold, &resolved, Reason::Down);
                *slot = Phase::Holding {
                    since: now,
                    action: hold.clone(),
                    profile: resolved.profile.clone(),
                };
                vec![out]
            }
            (Some(press), None) => {
                *slot = Phase::Down { since: now };
                vec![output(
                    pedal,
                    OutputKind::Press,
                    press,
                    &resolved,
                    Reason::Down,
                )]
            }
            (None, None) => {
                *slot = Phase::Down { since: now };
                Vec::new()
            }
        }
    }

    pub fn up(&mut self, pedal: Pedal, now: Instant) -> Vec<Output> {
        let mut out = self.tick_one(pedal, now);
        let slot = &mut self.phases[pedal.index()];
        match std::mem::replace(slot, Phase::Idle) {
            Phase::Idle | Phase::Down { .. } => {}
            Phase::Pending {
                since, resolved, ..
            } => {
                let press = resolved.binding.press.as_ref().expect("pending has press");
                out.push(output(
                    pedal,
                    OutputKind::Press,
                    press,
                    &resolved,
                    Reason::Tap(now - since),
                ));
            }
            Phase::Holding {
                since,
                action,
                profile,
            } => out.push(Output {
                pedal,
                kind: OutputKind::HoldEnd,
                action,
                profile,
                reason: Reason::Up(now - since),
            }),
        }
        out
    }

    /// Promotes pending pedals whose threshold has passed into holds.
    pub fn tick(&mut self, now: Instant) -> Vec<Output> {
        Pedal::ALL
            .into_iter()
            .flat_map(|p| self.tick_one(p, now))
            .collect()
    }

    fn tick_one(&mut self, pedal: Pedal, now: Instant) -> Vec<Output> {
        let slot = &mut self.phases[pedal.index()];
        let Phase::Pending {
            since,
            deadline,
            resolved,
        } = slot
        else {
            return Vec::new();
        };
        if now < *deadline {
            return Vec::new();
        }
        let hold = resolved.binding.hold.clone().expect("pending has hold");
        let out = output(
            pedal,
            OutputKind::HoldStart,
            &hold,
            resolved,
            Reason::Threshold(*deadline - *since),
        );
        *slot = Phase::Holding {
            since: *since,
            action: hold,
            profile: resolved.profile.clone(),
        };
        vec![out]
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.phases
            .iter()
            .filter_map(|p| match p {
                Phase::Pending { deadline, .. } => Some(*deadline),
                _ => None,
            })
            .min()
    }

    /// Releases all holds and forgets pending taps (device lost, shutdown).
    pub fn release_all(&mut self) -> Vec<Output> {
        let mut out = Vec::new();
        for pedal in Pedal::ALL {
            if let Phase::Holding {
                action, profile, ..
            } = std::mem::replace(&mut self.phases[pedal.index()], Phase::Idle)
            {
                out.push(Output {
                    pedal,
                    kind: OutputKind::HoldEnd,
                    action,
                    profile,
                    reason: Reason::Released,
                });
            }
        }
        out
    }
}

fn output(
    pedal: Pedal,
    kind: OutputKind,
    action: &Action,
    resolved: &Resolved,
    reason: Reason,
) -> Output {
    Output {
        pedal,
        kind,
        action: action.clone(),
        profile: resolved.profile.clone(),
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Binding;

    const T: Duration = Duration::from_millis(250);

    fn keys(s: &str) -> Action {
        Action::Keys(s.parse().unwrap())
    }

    fn binding(press: Option<&str>, hold: Option<&str>) -> Option<Resolved> {
        Some(Resolved {
            binding: Binding {
                press: press.map(keys),
                hold: hold.map(keys),
                hold_threshold: T,
            },
            profile: None,
        })
    }

    fn kinds(out: &[Output]) -> Vec<(OutputKind, String)> {
        out.iter()
            .map(|o| {
                let Action::Keys(c) = &o.action;
                (o.kind.clone(), c.to_string())
            })
            .collect()
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn press_fires_on_down_only() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        let out = e.down(Pedal::Left, binding(Some("cmd+z"), None), t0);
        assert_eq!(kinds(&out), vec![(OutputKind::Press, "cmd+z".into())]);
        assert!(e.tick(t0 + ms(5000)).is_empty());
        assert!(e.up(Pedal::Left, t0 + ms(5000)).is_empty());
        assert_eq!(*e.phase(Pedal::Left), Phase::Idle);
    }

    #[test]
    fn hold_spans_down_to_up() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        let out = e.down(Pedal::Center, binding(None, Some("shift+alt+d")), t0);
        assert_eq!(
            kinds(&out),
            vec![(OutputKind::HoldStart, "alt+shift+d".into())]
        );
        assert_eq!(e.next_deadline(), None);
        let out = e.up(Pedal::Center, t0 + ms(3000));
        assert_eq!(
            kinds(&out),
            vec![(OutputKind::HoldEnd, "alt+shift+d".into())]
        );
        assert_eq!(out[0].reason, Reason::Up(ms(3000)));
    }

    #[test]
    fn tap_or_hold_tap() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        assert!(
            e.down(Pedal::Right, binding(Some("a"), Some("b")), t0)
                .is_empty()
        );
        assert_eq!(e.next_deadline(), Some(t0 + T));
        assert!(e.tick(t0 + ms(100)).is_empty());
        let out = e.up(Pedal::Right, t0 + ms(120));
        assert_eq!(kinds(&out), vec![(OutputKind::Press, "a".into())]);
        assert_eq!(out[0].reason, Reason::Tap(ms(120)));
        assert_eq!(e.next_deadline(), None);
    }

    #[test]
    fn tap_or_hold_hold() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        e.down(Pedal::Right, binding(Some("a"), Some("b")), t0);
        let out = e.tick(t0 + T);
        assert_eq!(kinds(&out), vec![(OutputKind::HoldStart, "b".into())]);
        assert_eq!(out[0].reason, Reason::Threshold(T));
        let out = e.up(Pedal::Right, t0 + ms(900));
        assert_eq!(kinds(&out), vec![(OutputKind::HoldEnd, "b".into())]);
        assert_eq!(out[0].reason, Reason::Up(ms(900)));
    }

    #[test]
    fn late_up_without_tick_counts_as_hold() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        e.down(Pedal::Right, binding(Some("a"), Some("b")), t0);
        let out = e.up(Pedal::Right, t0 + ms(400));
        assert_eq!(
            kinds(&out),
            vec![
                (OutputKind::HoldStart, "b".into()),
                (OutputKind::HoldEnd, "b".into())
            ]
        );
    }

    #[test]
    fn unbound_pedal_is_silent() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        assert!(e.down(Pedal::Left, None, t0).is_empty());
        assert!(e.up(Pedal::Left, t0).is_empty());
    }

    #[test]
    fn release_all_ends_holds_and_drops_pending() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        e.down(Pedal::Center, binding(None, Some("b")), t0);
        e.down(Pedal::Right, binding(Some("a"), Some("c")), t0);
        let out = e.release_all();
        assert_eq!(kinds(&out), vec![(OutputKind::HoldEnd, "b".into())]);
        assert_eq!(out[0].reason, Reason::Released);
        assert_eq!(e.next_deadline(), None);
        assert!(e.up(Pedal::Center, t0).is_empty());
    }

    #[test]
    fn pedals_are_independent() {
        let mut e = Engine::default();
        let t0 = Instant::now();
        e.down(Pedal::Center, binding(None, Some("b")), t0);
        let out = e.down(Pedal::Left, binding(Some("a"), None), t0 + ms(10));
        assert_eq!(kinds(&out), vec![(OutputKind::Press, "a".into())]);
        let out = e.up(Pedal::Center, t0 + ms(20));
        assert_eq!(kinds(&out), vec![(OutputKind::HoldEnd, "b".into())]);
    }
}
