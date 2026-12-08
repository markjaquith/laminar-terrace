//! Key combo parsing (`"shift+alt+d"`) into macOS virtual key codes.

use std::fmt;
use std::str::FromStr;

/// Modifiers in the order they are pressed (and reverse-released).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Modifier {
    Control,
    Option,
    Shift,
    Command,
    Function,
}

impl Modifier {
    pub fn keycode(self) -> u16 {
        match self {
            Modifier::Control => 0x3B,
            Modifier::Option => 0x3A,
            Modifier::Shift => 0x38,
            Modifier::Command => 0x37,
            Modifier::Function => 0x3F,
        }
    }

    /// The matching `CGEventFlags` bit.
    pub fn flag(self) -> u64 {
        match self {
            Modifier::Control => 0x0004_0000,
            Modifier::Option => 0x0008_0000,
            Modifier::Shift => 0x0002_0000,
            Modifier::Command => 0x0010_0000,
            Modifier::Function => 0x0080_0000,
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Modifier::Control => "⌃",
            Modifier::Option => "⌥",
            Modifier::Shift => "⇧",
            Modifier::Command => "⌘",
            Modifier::Function => "fn ",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Modifier::Control => "ctrl",
            Modifier::Option => "alt",
            Modifier::Shift => "shift",
            Modifier::Command => "cmd",
            Modifier::Function => "fn",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "ctrl" | "control" | "ctl" => Modifier::Control,
            "alt" | "opt" | "option" => Modifier::Option,
            "shift" => Modifier::Shift,
            "cmd" | "command" | "super" | "meta" => Modifier::Command,
            "fn" | "function" | "globe" => Modifier::Function,
            _ => return None,
        })
    }
}

/// A non-modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub code: u16,
    /// Flags a physical press of this key carries (arrows, F-keys, etc).
    pub implicit_flags: u64,
    name: &'static str,
    label: &'static str,
}

const FN_FLAG: u64 = 0x0080_0000;
const NUMPAD_FLAG: u64 = 0x0020_0000;

macro_rules! keys {
    ($( $code:literal $flags:expr, $label:literal => [$($name:literal),+] ;)*) => {
        fn lookup_key(s: &str) -> Option<Key> {
            match s {
                $( $($name)|+ => Some(Key {
                    code: $code,
                    implicit_flags: $flags,
                    name: first!($($name),+),
                    label: $label,
                }), )*
                _ => None,
            }
        }
    };
}

macro_rules! first {
    ($a:literal $(, $rest:literal)*) => {
        $a
    };
}

keys! {
    0x00 0, "A" => ["a"];
    0x0B 0, "B" => ["b"];
    0x08 0, "C" => ["c"];
    0x02 0, "D" => ["d"];
    0x0E 0, "E" => ["e"];
    0x03 0, "F" => ["f"];
    0x05 0, "G" => ["g"];
    0x04 0, "H" => ["h"];
    0x22 0, "I" => ["i"];
    0x26 0, "J" => ["j"];
    0x28 0, "K" => ["k"];
    0x25 0, "L" => ["l"];
    0x2E 0, "M" => ["m"];
    0x2D 0, "N" => ["n"];
    0x1F 0, "O" => ["o"];
    0x23 0, "P" => ["p"];
    0x0C 0, "Q" => ["q"];
    0x0F 0, "R" => ["r"];
    0x01 0, "S" => ["s"];
    0x11 0, "T" => ["t"];
    0x20 0, "U" => ["u"];
    0x09 0, "V" => ["v"];
    0x0D 0, "W" => ["w"];
    0x07 0, "X" => ["x"];
    0x10 0, "Y" => ["y"];
    0x06 0, "Z" => ["z"];
    0x1D 0, "0" => ["0"];
    0x12 0, "1" => ["1"];
    0x13 0, "2" => ["2"];
    0x14 0, "3" => ["3"];
    0x15 0, "4" => ["4"];
    0x17 0, "5" => ["5"];
    0x16 0, "6" => ["6"];
    0x1A 0, "7" => ["7"];
    0x1C 0, "8" => ["8"];
    0x19 0, "9" => ["9"];
    0x18 0, "=" => ["equal", "="];
    0x1B 0, "-" => ["minus", "-"];
    0x21 0, "[" => ["left_bracket", "["];
    0x1E 0, "]" => ["right_bracket", "]"];
    0x27 0, "'" => ["quote", "'"];
    0x29 0, ";" => ["semicolon", ";"];
    0x2A 0, "\\" => ["backslash", "\\"];
    0x2B 0, "," => ["comma", ","];
    0x2C 0, "/" => ["slash", "/"];
    0x2F 0, "." => ["period", "."];
    0x32 0, "`" => ["grave", "backtick", "`"];
    0x24 0, "↩" => ["return", "enter"];
    0x30 0, "⇥" => ["tab"];
    0x31 0, "Space" => ["space"];
    0x33 0, "⌫" => ["backspace", "delete"];
    0x35 0, "⎋" => ["escape", "esc"];
    0x75 FN_FLAG, "⌦" => ["forward_delete"];
    0x73 FN_FLAG, "↖" => ["home"];
    0x77 FN_FLAG, "↘" => ["end"];
    0x74 FN_FLAG, "⇞" => ["page_up", "pageup"];
    0x79 FN_FLAG, "⇟" => ["page_down", "pagedown"];
    0x7B FN_FLAG | NUMPAD_FLAG, "←" => ["left", "left_arrow"];
    0x7C FN_FLAG | NUMPAD_FLAG, "→" => ["right", "right_arrow"];
    0x7E FN_FLAG | NUMPAD_FLAG, "↑" => ["up", "up_arrow"];
    0x7D FN_FLAG | NUMPAD_FLAG, "↓" => ["down", "down_arrow"];
    0x7A FN_FLAG, "F1" => ["f1"];
    0x78 FN_FLAG, "F2" => ["f2"];
    0x63 FN_FLAG, "F3" => ["f3"];
    0x76 FN_FLAG, "F4" => ["f4"];
    0x60 FN_FLAG, "F5" => ["f5"];
    0x61 FN_FLAG, "F6" => ["f6"];
    0x62 FN_FLAG, "F7" => ["f7"];
    0x64 FN_FLAG, "F8" => ["f8"];
    0x65 FN_FLAG, "F9" => ["f9"];
    0x6D FN_FLAG, "F10" => ["f10"];
    0x67 FN_FLAG, "F11" => ["f11"];
    0x6F FN_FLAG, "F12" => ["f12"];
    0x69 FN_FLAG, "F13" => ["f13"];
    0x6B FN_FLAG, "F14" => ["f14"];
    0x71 FN_FLAG, "F15" => ["f15"];
    0x6A FN_FLAG, "F16" => ["f16"];
    0x40 FN_FLAG, "F17" => ["f17"];
    0x4F FN_FLAG, "F18" => ["f18"];
    0x50 FN_FLAG, "F19" => ["f19"];
    0x5A FN_FLAG, "F20" => ["f20"];
}

/// A key combo: zero or more modifiers plus at most one key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Combo {
    /// Sorted, deduplicated.
    pub modifiers: Vec<Modifier>,
    pub key: Option<Key>,
}

impl Combo {
    /// Combined modifier flags (excluding the key's implicit flags).
    pub fn modifier_flags(&self) -> u64 {
        self.modifiers.iter().fold(0, |acc, m| acc | m.flag())
    }

    /// Human-friendly rendering, e.g. `⇧⌥D`.
    pub fn symbols(&self) -> String {
        let mut out: String = self.modifiers.iter().map(|m| m.symbol()).collect();
        if let Some(key) = self.key {
            out.push_str(key.label);
        }
        out.trim_end().to_string()
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<&str> = self
            .modifiers
            .iter()
            .map(|m| m.name())
            .chain(self.key.map(|k| k.name))
            .collect();
        f.write_str(&parts.join("+"))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseComboError(String);

impl fmt::Display for ParseComboError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseComboError {}

impl FromStr for Combo {
    type Err = ParseComboError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |msg: String| Err(ParseComboError(format!("invalid key combo {s:?}: {msg}")));
        let mut modifiers = Vec::new();
        let mut key = None;
        for raw in s.split('+') {
            let part = raw.trim().to_ascii_lowercase();
            if part.is_empty() {
                return err("empty key name".into());
            }
            if let Some(m) = Modifier::parse(&part) {
                modifiers.push(m);
            } else if let Some(k) = lookup_key(&part) {
                if key.replace(k).is_some() {
                    return err("only one non-modifier key is allowed".into());
                }
            } else {
                return err(format!("unknown key {part:?}"));
            }
        }
        modifiers.sort();
        modifiers.dedup();
        Ok(Combo { modifiers, key })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(s: &str) -> Combo {
        s.parse().unwrap()
    }

    #[test]
    fn parses_dictation_combo() {
        let c = combo("shift+option+d");
        assert_eq!(c.modifiers, vec![Modifier::Option, Modifier::Shift]);
        assert_eq!(c.key.unwrap().code, 0x02);
        assert_eq!(c.to_string(), "alt+shift+d");
        assert_eq!(c.symbols(), "⌥⇧D");
    }

    #[test]
    fn aliases_and_case_and_whitespace() {
        assert_eq!(combo(" Cmd + SHIFT + 4 "), combo("command+shift+4"));
        assert_eq!(combo("opt+a"), combo("alt+a"));
    }

    #[test]
    fn modifier_only() {
        let c = combo("cmd");
        assert_eq!(c.key, None);
        assert_eq!(c.symbols(), "⌘");
    }

    #[test]
    fn implicit_flags() {
        assert_eq!(combo("f13").key.unwrap().implicit_flags, FN_FLAG);
        assert_eq!(combo("a").key.unwrap().implicit_flags, 0);
    }

    #[test]
    fn errors() {
        assert!("cmd+a+b".parse::<Combo>().is_err());
        assert!("cmd+wat".parse::<Combo>().is_err());
        assert!("".parse::<Combo>().is_err());
        assert!("cmd++".parse::<Combo>().is_err());
    }
}
