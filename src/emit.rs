//! Posts synthetic keyboard events via Core Graphics.

use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGPreflightPostEventAccess, CGRequestPostEventAccess,
};

use crate::config::Action;
use crate::engine::{Output, OutputKind};
use crate::keys::Combo;

pub struct Emitter {
    source: Option<CFRetained<CGEventSource>>,
}

impl Emitter {
    pub fn new() -> Self {
        Self {
            source: CGEventSource::new(CGEventSourceStateID::HIDSystemState),
        }
    }

    /// Whether this process may post events (Accessibility permission).
    /// When `prompt` is set, macOS shows its permission dialog if needed.
    pub fn has_permission(prompt: bool) -> bool {
        CGPreflightPostEventAccess() || (prompt && CGRequestPostEventAccess())
    }

    pub fn emit(&self, output: &Output) {
        let Action::Keys(combo) = &output.action;
        match output.kind {
            OutputKind::Press => {
                self.down(combo);
                self.up(combo);
            }
            OutputKind::HoldStart => self.down(combo),
            OutputKind::HoldEnd => self.up(combo),
        }
    }

    fn down(&self, combo: &Combo) {
        let mut flags = 0;
        for m in &combo.modifiers {
            flags |= m.flag();
            self.post(m.keycode(), true, flags);
        }
        if let Some(key) = combo.key {
            self.post(key.code, true, flags | key.implicit_flags);
        }
    }

    fn up(&self, combo: &Combo) {
        let mut flags = combo.modifier_flags();
        if let Some(key) = combo.key {
            self.post(key.code, false, flags | key.implicit_flags);
        }
        for m in combo.modifiers.iter().rev() {
            flags &= !m.flag();
            self.post(m.keycode(), false, flags);
        }
    }

    fn post(&self, code: u16, down: bool, flags: u64) {
        let Some(event) = CGEvent::new_keyboard_event(self.source.as_deref(), code, down) else {
            eprintln!("failed to create key event for keycode {code:#x}");
            return;
        };
        CGEvent::set_flags(Some(&event), CGEventFlags(flags));
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
}
