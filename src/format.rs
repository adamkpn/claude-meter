//! Pure text formatting for the menu bar title and dropdown rows.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::usage::{ExtraUsage, Usage, Window};

const BAR_WIDTH: usize = 10;

pub fn pct(u: Option<f64>) -> String {
    match u {
        Some(v) => format!("{}%", v.round() as i64),
        None => "—".into(),
    }
}

pub fn bar(utilization: f64) -> String {
    let filled = ((utilization.clamp(0.0, 100.0) / 100.0) * BAR_WIDTH as f64).round() as usize;
    "▓".repeat(filled) + &"░".repeat(BAR_WIDTH - filled)
}

/// Menu bar text: `✳ 42% · 18%`, with ⚠ appended when the data is stale.
pub fn title(usage: Option<&Usage>, stale: bool) -> String {
    let warn = if stale { " ⚠" } else { "" };
    match usage {
        None if stale => "✳ ⚠".into(),
        None => "✳ —".into(),
        Some(u) => {
            let five = pct(u.five_hour.as_ref().and_then(|w| w.utilization));
            let week = pct(u.seven_day.as_ref().and_then(|w| w.utilization));
            format!("✳ {five} · {week}{warn}")
        }
    }
}

pub fn resets(at: Timestamp, now: Timestamp) -> String {
    resets_in_tz(at, now, &TimeZone::system())
}

fn resets_in_tz(at: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let secs = at.duration_since(now).as_secs();
    if secs <= 0 {
        return "resetting…".into();
    }
    let mins = (secs + 59) / 60; // round up so "0m" never shows
    if mins < 60 {
        format!("resets in {mins}m")
    } else if secs < 24 * 3600 {
        format!("resets in {}h {}m", mins / 60, mins % 60)
    } else {
        // Include the date: a weekly reset 6–7 days out falls on today's weekday.
        format!(
            "resets {}",
            at.to_zoned_datetime(tz.clone()).strftime("%a %b %-d %H:%M")
        )
    }
}

pub fn ago(then: Timestamp, now: Timestamp) -> String {
    let s = now.duration_since(then).as_secs().max(0);
    match s {
        0..5 => "just now".into(),
        5..60 => format!("{s}s ago"),
        60..3600 => format!("{}m ago", s / 60),
        _ => format!("{}h ago", s / 3600),
    }
}

/// `Session (5h)  ▓▓▓▓░░░░░░  42%  ·  resets in 2h 13m`
pub fn window_row(label: &str, w: Option<&Window>, now: Timestamp) -> String {
    let Some(w) = w else {
        return format!("{label}  —");
    };
    let mut s = match w.utilization {
        Some(u) => format!("{label}  {}  {}", bar(u), pct(Some(u))),
        None => format!("{label}  —"),
    };
    if let Some(at) = w.resets_at() {
        s += &format!("  ·  {}", resets(at, now));
    }
    s
}

/// `Extra usage  ▓▓░░░░░░░░  25%  ·  $12.40 / $50.00`. None when disabled.
pub fn extra_row(e: &ExtraUsage) -> Option<String> {
    if e.is_enabled != Some(true) {
        return None;
    }
    let mut s = "Extra usage".to_string();
    if let Some(u) = e.utilization {
        s += &format!("  {}  {}", bar(u), pct(Some(u)));
    }
    match (e.used_credits, e.monthly_limit) {
        (Some(used), Some(limit)) => {
            s += &format!("  ·  ${:.2} / ${:.2}", used / 100.0, limit / 100.0)
        }
        (Some(used), None) => s += &format!("  ·  ${:.2} spent", used / 100.0),
        _ => {}
    }
    Some(s)
}

pub fn interval_label(secs: u64) -> String {
    if secs >= 60 && secs.is_multiple_of(60) {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

/// Keeps menu rows a sane width when an error message is long.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max - 1).collect::<String>() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::parse_usage;
    use jiff::tz::Offset;

    fn t(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn bars() {
        assert_eq!(bar(0.0), "░░░░░░░░░░");
        assert_eq!(bar(42.0), "▓▓▓▓░░░░░░");
        assert_eq!(bar(100.0), "▓▓▓▓▓▓▓▓▓▓");
        assert_eq!(bar(150.0), "▓▓▓▓▓▓▓▓▓▓");
        assert_eq!(bar(-3.0), "░░░░░░░░░░");
    }

    #[test]
    fn titles() {
        let u =
            parse_usage(r#"{"five_hour":{"utilization":42.4},"seven_day":{"utilization":17.6}}"#)
                .unwrap();
        assert_eq!(title(Some(&u), false), "✳ 42% · 18%");
        assert_eq!(title(Some(&u), true), "✳ 42% · 18% ⚠");
        assert_eq!(title(Some(&Usage::default()), false), "✳ — · —");
        assert_eq!(title(None, false), "✳ —");
        assert_eq!(title(None, true), "✳ ⚠");
    }

    #[test]
    fn reset_times() {
        let now = t("2026-12-17T12:00:00Z");
        let utc = TimeZone::UTC;
        assert_eq!(
            resets_in_tz(t("2026-12-17T12:13:00Z"), now, &utc),
            "resets in 13m"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-17T12:00:01Z"), now, &utc),
            "resets in 1m"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-17T14:13:00Z"), now, &utc),
            "resets in 2h 13m"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-21T09:00:00Z"), now, &utc),
            "resets Mon Dec 21 09:00"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-24T09:00:00Z"), now, &utc),
            "resets Thu Dec 24 09:00"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-18T12:00:00Z"), now, &utc),
            "resets Fri Dec 18 12:00"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-18T11:59:30Z"), now, &utc),
            "resets in 24h 0m"
        );
        assert_eq!(
            resets_in_tz(t("2026-12-17T11:00:00Z"), now, &utc),
            "resetting…"
        );
        let plus2 = TimeZone::fixed(Offset::constant(2));
        assert_eq!(
            resets_in_tz(t("2026-12-21T09:00:00Z"), now, &plus2),
            "resets Mon Dec 21 11:00"
        );
    }

    #[test]
    fn ago_text() {
        let now = t("2026-12-17T12:00:00Z");
        assert_eq!(ago(t("2026-12-17T11:59:58Z"), now), "just now");
        assert_eq!(ago(t("2026-12-17T11:59:48Z"), now), "12s ago");
        assert_eq!(ago(t("2026-12-17T11:57:00Z"), now), "3m ago");
        assert_eq!(ago(t("2026-12-17T09:00:00Z"), now), "3h ago");
        assert_eq!(ago(t("2026-12-17T12:00:30Z"), now), "just now");
    }

    #[test]
    fn rows() {
        let now = t("2026-12-17T12:00:00Z");
        let u = parse_usage(
            r#"{"five_hour":{"utilization":42,"resets_at":"2026-12-17T14:13:00Z"},
                "seven_day":{"utilization":null},
                "extra_usage":{"is_enabled":true,"monthly_limit":5000,"used_credits":1240,"utilization":24.8}}"#,
        )
        .unwrap();
        assert_eq!(
            window_row("Session (5h)", u.five_hour.as_ref(), now),
            "Session (5h)  ▓▓▓▓░░░░░░  42%  ·  resets in 2h 13m"
        );
        assert_eq!(
            window_row("Weekly (all)", u.seven_day.as_ref(), now),
            "Weekly (all)  —"
        );
        assert_eq!(window_row("Weekly (all)", None, now), "Weekly (all)  —");
        assert_eq!(
            extra_row(u.extra_usage.as_ref().unwrap()).unwrap(),
            "Extra usage  ▓▓░░░░░░░░  25%  ·  $12.40 / $50.00"
        );
        assert_eq!(extra_row(&ExtraUsage::default()), None);
    }

    #[test]
    fn labels_and_truncate() {
        assert_eq!(interval_label(15), "15s");
        assert_eq!(interval_label(60), "1m");
        assert_eq!(interval_label(90), "90s");
        assert_eq!(interval_label(300), "5m");
        assert_eq!(truncate("abc", 5), "abc");
        assert_eq!(truncate("abcdefgh", 5), "abcd…");
    }
}
