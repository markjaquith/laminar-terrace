use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::keys::Combo;
use crate::pedal::Pedal;

pub const DEFAULT_HOLD_THRESHOLD: Duration = Duration::from_millis(250);

/// Something a pedal can do. Only keyboard combos for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Keys(Combo),
}

impl Action {
    /// Compact rendering, e.g. `⌘Z`.
    pub fn short(&self) -> String {
        match self {
            Action::Keys(combo) => combo.symbols(),
        }
    }
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Action::Keys(combo) => write!(f, "{} ({combo})", combo.symbols()),
        }
    }
}

/// What a pedal does. Both actions empty means the pedal is disabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub press: Option<Action>,
    pub hold: Option<Action>,
    pub hold_threshold: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// Lowercased bundle IDs or app names.
    pub apps: Vec<String>,
    pub pedals: [Option<Binding>; 3],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub pedals: [Option<Binding>; 3],
    pub profiles: Vec<Profile>,
}

/// The frontmost application, for profile matching.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppInfo {
    pub bundle_id: Option<String>,
    pub name: Option<String>,
}

impl std::fmt::Display for AppInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.name, &self.bundle_id) {
            (Some(name), Some(id)) => write!(f, "{name} ({id})"),
            (Some(s), None) | (None, Some(s)) => f.write_str(s),
            (None, None) => f.write_str("unknown"),
        }
    }
}

/// A binding resolved for a specific pedal press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub binding: Binding,
    /// Name of the matching profile, if any.
    pub profile: Option<String>,
}

impl Config {
    pub fn has_profiles(&self) -> bool {
        !self.profiles.is_empty()
    }

    pub fn profile_for(&self, app: Option<&AppInfo>) -> Option<&Profile> {
        let app = app?;
        let ids = [&app.bundle_id, &app.name]
            .into_iter()
            .flatten()
            .map(|s| s.to_lowercase())
            .collect::<Vec<_>>();
        self.profiles
            .iter()
            .find(|p| p.apps.iter().any(|a| ids.contains(a)))
    }

    /// The binding for `pedal`, preferring the matching profile's.
    pub fn resolve(&self, pedal: Pedal, app: Option<&AppInfo>) -> Option<Resolved> {
        if let Some(profile) = self.profile_for(app)
            && let Some(binding) = &profile.pedals[pedal.index()]
        {
            return Some(Resolved {
                binding: binding.clone(),
                profile: Some(profile.name.clone()),
            });
        }
        self.pedals[pedal.index()].clone().map(|binding| Resolved {
            binding,
            profile: None,
        })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let raw: RawConfig = toml::from_str(text)?;
        let threshold = raw
            .hold_threshold_ms
            .map_or(DEFAULT_HOLD_THRESHOLD, Duration::from_millis);
        let pedals = raw.pedal.resolve(threshold)?;
        let profiles = raw
            .profile
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p.name.unwrap_or_else(|| p.apps.join(", "));
                anyhow::ensure!(!p.apps.is_empty(), "profile {} has no apps", i + 1);
                let threshold = p.hold_threshold_ms.map_or(threshold, Duration::from_millis);
                Ok(Profile {
                    pedals: p
                        .pedal
                        .resolve(threshold)
                        .with_context(|| format!("in profile {name:?}"))?,
                    apps: p.apps.iter().map(|a| a.to_lowercase()).collect(),
                    name,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Config { pedals, profiles })
    }
}

pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"));
    base.join("laminar-terrace").join("config.toml")
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    hold_threshold_ms: Option<u64>,
    #[serde(default)]
    pedal: RawPedals,
    #[serde(default)]
    profile: Vec<RawProfile>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPedals {
    left: Option<RawBinding>,
    center: Option<RawBinding>,
    right: Option<RawBinding>,
}

impl RawPedals {
    fn resolve(self, threshold: Duration) -> Result<[Option<Binding>; 3]> {
        let one = |pedal: Pedal, raw: Option<RawBinding>| {
            raw.map(|r| r.resolve(threshold))
                .transpose()
                .with_context(|| format!("in pedal.{pedal}"))
        };
        Ok([
            one(Pedal::Left, self.left)?,
            one(Pedal::Center, self.center)?,
            one(Pedal::Right, self.right)?,
        ])
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBinding {
    press: Option<String>,
    hold: Option<String>,
    hold_threshold_ms: Option<u64>,
}

impl RawBinding {
    fn resolve(self, threshold: Duration) -> Result<Binding> {
        let action = |s: Option<String>| -> Result<Option<Action>> {
            Ok(s.map(|s| s.parse()).transpose()?.map(Action::Keys))
        };
        Ok(Binding {
            press: action(self.press)?,
            hold: action(self.hold)?,
            hold_threshold: self
                .hold_threshold_ms
                .map_or(threshold, Duration::from_millis),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    name: Option<String>,
    apps: Vec<String>,
    hold_threshold_ms: Option<u64>,
    #[serde(default)]
    pedal: RawPedals,
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
        hold_threshold_ms = 300

        [pedal.center]
        hold = "shift+alt+d"

        [pedal.right]
        press = "cmd+z"
        hold = "f13"
        hold_threshold_ms = 500

        [[profile]]
        name = "Slack"
        apps = ["com.tinyspeck.slackmacgap"]
        [profile.pedal.right]
        press = "cmd+k"

        [[profile]]
        apps = ["Calculator"]
        [profile.pedal.center]
    "#;

    fn keys(s: &str) -> Option<Action> {
        Some(Action::Keys(s.parse().unwrap()))
    }

    fn app(id: &str, name: &str) -> AppInfo {
        AppInfo {
            bundle_id: Some(id.into()),
            name: Some(name.into()),
        }
    }

    #[test]
    fn parses_bindings_and_thresholds() {
        let c = Config::parse(SAMPLE).unwrap();
        assert!(c.pedals[Pedal::Left.index()].is_none());
        let center = c.pedals[Pedal::Center.index()].as_ref().unwrap();
        assert_eq!(center.hold, keys("shift+alt+d"));
        assert_eq!(center.press, None);
        assert_eq!(center.hold_threshold, Duration::from_millis(300));
        let right = c.pedals[Pedal::Right.index()].as_ref().unwrap();
        assert_eq!(right.press, keys("cmd+z"));
        assert_eq!(right.hold_threshold, Duration::from_millis(500));
    }

    #[test]
    fn default_threshold() {
        let c = Config::parse("[pedal.left]\npress = \"a\"").unwrap();
        assert_eq!(
            c.pedals[0].as_ref().unwrap().hold_threshold,
            DEFAULT_HOLD_THRESHOLD
        );
    }

    #[test]
    fn profiles_override_per_pedal() {
        let c = Config::parse(SAMPLE).unwrap();
        let slack = app("com.tinyspeck.slackmacgap", "Slack");

        let r = c.resolve(Pedal::Right, Some(&slack)).unwrap();
        assert_eq!(r.profile.as_deref(), Some("Slack"));
        assert_eq!(r.binding.press, keys("cmd+k"));
        assert_eq!(r.binding.hold, None);

        // Falls back to base for pedals the profile doesn't define.
        let r = c.resolve(Pedal::Center, Some(&slack)).unwrap();
        assert_eq!(r.profile, None);
        assert_eq!(r.binding.hold, keys("shift+alt+d"));

        // Other apps use base.
        let other = app("com.apple.finder", "Finder");
        assert_eq!(
            c.resolve(Pedal::Right, Some(&other)).unwrap().binding.press,
            keys("cmd+z")
        );
    }

    #[test]
    fn profiles_match_app_name_and_can_disable() {
        let c = Config::parse(SAMPLE).unwrap();
        let calc = app("com.apple.calculator", "calculator");
        let r = c.resolve(Pedal::Center, Some(&calc)).unwrap();
        assert_eq!(r.profile.as_deref(), Some("Calculator"));
        assert_eq!(r.binding.press, None);
        assert_eq!(r.binding.hold, None);
    }

    #[test]
    fn rejects_bad_config() {
        assert!(Config::parse("[pedal.middle]\npress = \"a\"").is_err());
        assert!(Config::parse("[pedal.left]\npres = \"a\"").is_err());
        assert!(Config::parse("[pedal.left]\npress = \"nope\"").is_err());
        assert!(Config::parse("[[profile]]\napps = []").is_err());
    }

    #[test]
    fn example_config_parses() {
        Config::parse(include_str!("../config.example.toml")).unwrap();
    }
}
