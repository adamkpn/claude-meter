//! Persistent settings: `~/Library/Application Support/claude-meter/config.json`.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};

pub const DEFAULT_REFRESH_SECS: u64 = 120;
pub const MIN_REFRESH_SECS: u64 = 10;
pub const MAX_REFRESH_SECS: u64 = 24 * 3600;

/// Colour palette for the menu bar text and dropdown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Follow the menu bar's own light/dark appearance.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_refresh")]
    pub refresh_secs: u64,
    #[serde(default, deserialize_with = "lenient_appearance")]
    pub appearance: Appearance,
}

/// An unknown appearance value falls back to Auto instead of discarding the whole file.
fn lenient_appearance<'de, D: Deserializer<'de>>(d: D) -> Result<Appearance, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(Appearance::deserialize(v).unwrap_or_default())
}

fn default_refresh() -> u64 {
    DEFAULT_REFRESH_SECS
}

impl Default for Config {
    fn default() -> Self {
        Config {
            refresh_secs: DEFAULT_REFRESH_SECS,
            appearance: Appearance::Auto,
        }
    }
}

/// `~/Library/Application Support/claude-meter`, shared with the widget's data file.
pub fn dir() -> Option<PathBuf> {
    // On macOS `config_dir` is ~/Library/Application Support.
    dirs::config_dir().map(|d| d.join("claude-meter"))
}

fn path() -> Option<PathBuf> {
    dir().map(|d| d.join("config.json"))
}

impl Config {
    /// Missing or corrupt file → defaults. Never fails.
    pub fn load() -> Config {
        let Some(p) = path() else {
            return Config::default();
        };
        match fs::read_to_string(&p) {
            Ok(s) => Config::from_json(&s).unwrap_or_else(|e| {
                eprintln!("claude-meter: ignoring invalid {}: {e}", p.display());
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    fn from_json(s: &str) -> Result<Config, serde_json::Error> {
        let mut c: Config = serde_json::from_str(s)?;
        c.refresh_secs = clamp_refresh(c.refresh_secs);
        Ok(c)
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path().ok_or("no config directory")?;
        if let Some(dir) = p.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&p, json + "\n").map_err(|e| format!("{}: {e}", p.display()))
    }
}

pub fn clamp_refresh(secs: u64) -> u64 {
    secs.clamp(MIN_REFRESH_SECS, MAX_REFRESH_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_clamps() {
        assert_eq!(
            Config::from_json(r#"{"refresh_secs": 45}"#)
                .unwrap()
                .refresh_secs,
            45
        );
        assert_eq!(
            Config::from_json(r#"{"refresh_secs": 3}"#)
                .unwrap()
                .refresh_secs,
            10
        );
        assert_eq!(Config::from_json("{}").unwrap().refresh_secs, 120);
        let huge = r#"{"refresh_secs": 18000000000000000000}"#;
        assert_eq!(
            Config::from_json(huge).unwrap().refresh_secs,
            MAX_REFRESH_SECS
        );
        assert!(Config::from_json("garbage").is_err());
        assert!(Config::from_json(r#"{"refresh_secs": -5}"#).is_err());
    }

    #[test]
    fn appearance() {
        assert_eq!(
            Config::from_json("{}").unwrap().appearance,
            Appearance::Auto
        );
        let dark = Config::from_json(r#"{"refresh_secs": 45, "appearance": "dark"}"#).unwrap();
        assert_eq!((dark.refresh_secs, dark.appearance), (45, Appearance::Dark));
        let odd = Config::from_json(r#"{"refresh_secs": 45, "appearance": "purple"}"#).unwrap();
        assert_eq!((odd.refresh_secs, odd.appearance), (45, Appearance::Auto));
        let json = serde_json::to_string(&dark).unwrap();
        assert_eq!(json, r#"{"refresh_secs":45,"appearance":"dark"}"#);
    }
}
