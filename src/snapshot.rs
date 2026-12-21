//! Shares the latest numbers with the desktop widget (`widget/`).
//!
//! The widget is sandboxed, so it can't read the Keychain or call the API. After
//! every successful fetch this writes `usage.json` next to `config.json`, and the
//! widget reads it. It holds only percentages and reset times, no credentials.

use std::fs;

use jiff::Timestamp;
use serde::Serialize;

use crate::config;
use crate::usage::{Usage, Window};

#[derive(Serialize)]
struct Row {
    utilization: Option<f64>,
    /// RFC 3339, UTC.
    resets_at: Option<String>,
}

#[derive(Serialize)]
struct Snapshot {
    fetched_at: String,
    session: Option<Row>,
    weekly: Option<Row>,
    opus: Option<Row>,
    sonnet: Option<Row>,
}

fn row(w: &Option<Window>) -> Option<Row> {
    w.as_ref().map(|w| Row {
        utilization: w.utilization,
        resets_at: w.resets_at().map(|t| t.to_string()),
    })
}

fn to_json(u: &Usage, now: Timestamp) -> Result<String, String> {
    serde_json::to_string(&Snapshot {
        fetched_at: now.to_string(),
        session: row(&u.five_hour),
        weekly: row(&u.seven_day),
        opus: row(&u.seven_day_opus),
        sonnet: row(&u.seven_day_sonnet),
    })
    .map_err(|e| e.to_string())
}

/// Writes `usage.json` atomically, so the widget never reads a half-written file.
pub fn write(u: &Usage) -> Result<(), String> {
    let dir = config::dir().ok_or("no config directory")?;
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let json = to_json(u, Timestamp::now())?;
    let tmp = dir.join("usage.json.tmp");
    let dest = dir.join("usage.json");
    fs::write(&tmp, json + "\n").map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, &dest).map_err(|e| format!("{}: {e}", dest.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::parse_usage;

    #[test]
    fn json_shape() {
        let u = parse_usage(
            r#"{"five_hour":{"utilization":41.5,"resets_at":"2026-12-21T09:00:00.123+00:00"},
                "seven_day":{"utilization":70,"resets_at":null},"seven_day_opus":null}"#,
        )
        .unwrap();
        let now: Timestamp = "2026-12-21T07:00:00Z".parse().unwrap();
        let v: serde_json::Value = serde_json::from_str(&to_json(&u, now).unwrap()).unwrap();
        assert_eq!(v["fetched_at"], "2026-12-21T07:00:00Z");
        assert_eq!(v["session"]["utilization"], 41.5);
        assert_eq!(v["session"]["resets_at"], "2026-12-21T09:00:00.123Z");
        assert_eq!(v["weekly"]["utilization"], 70.0);
        assert!(v["weekly"]["resets_at"].is_null());
        assert!(v["opus"].is_null() && v["sonnet"].is_null());
    }
}
