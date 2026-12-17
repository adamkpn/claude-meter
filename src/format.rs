//! Pure formatting for the menu bar title and dropdown rows.
//!
//! Text is produced as [`Span`]s tagged with a [`Role`]; `style.rs` turns them
//! into coloured AppKit strings. Keeping the layout here makes it testable.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::usage::{ExtraUsage, Usage, Window};

const BAR_WIDTH: usize = 10;

/// Usage band, which decides the colour: green / yellow / orange / red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    High,
    Critical,
}

pub fn level(pct: f64) -> Level {
    match pct {
        p if p >= 90.0 => Level::Critical,
        p if p >= 75.0 => Level::High,
        p if p >= 50.0 => Level::Warn,
        _ => Level::Ok, // includes NaN
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Default text colour.
    Normal,
    /// Secondary text: the stale ⚠, unknown values.
    Dim,
    /// The ✳ mark, in Claude's brand colour.
    Brand,
    /// A usage value, drawn bold in its level's colour.
    Value(Level),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub role: Role,
}

fn span(text: impl Into<String>, role: Role) -> Span {
    Span {
        text: text.into(),
        role,
    }
}

/// Concatenated text, for tests.
#[cfg(test)]
pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

pub fn pct(u: Option<f64>) -> String {
    match u {
        Some(v) => format!("{}%", v.round() as i64),
        None => "—".into(),
    }
}

/// Filled and empty halves of a 10-cell bar.
pub fn bar_parts(utilization: f64) -> (String, String) {
    let filled = ((utilization.clamp(0.0, 100.0) / 100.0) * BAR_WIDTH as f64).round() as usize;
    ("▓".repeat(filled), "░".repeat(BAR_WIDTH - filled))
}

/// A coloured percentage, or a dim dash when unknown.
fn value_span(u: Option<f64>) -> Span {
    match u {
        Some(p) => span(pct(Some(p)), Role::Value(level(p))),
        None => span("—", Role::Dim),
    }
}

/// Time left as `2h13m`, `47m`, `1m` (rounded up), or `now`.
pub fn short_left(at: Timestamp, now: Timestamp) -> String {
    let secs = at.duration_since(now).as_secs();
    if secs <= 0 {
        return "now".into();
    }
    let mins = (secs + 59) / 60;
    match mins {
        0..60 => format!("{mins}m"),
        60..1440 => format!("{}h{:02}m", mins / 60, mins % 60),
        _ => format!("{}d{}h", mins / 1440, (mins % 1440) / 60),
    }
}

/// Weekly reset as `Sun 09:00`; adds the day of month (`Thu 24 09:00`) when the
/// reset is 6+ days out and the weekday alone would read as today.
fn weekly_when(at: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let secs = at.duration_since(now).as_secs();
    if secs <= 0 {
        return "now".into();
    }
    let fmt = if secs >= 6 * 86_400 {
        "%a %-d %H:%M"
    } else {
        "%a %H:%M"
    };
    at.to_zoned_datetime(tz.clone()).strftime(fmt).to_string()
}

/// Menu bar: `✳ 35% (2h13m)  72% (week · Sun 09:00)`, plus ` ⚠` when stale.
pub fn title_spans(usage: Option<&Usage>, stale: bool, now: Timestamp) -> Vec<Span> {
    title_spans_in_tz(usage, stale, now, &TimeZone::system())
}

fn title_spans_in_tz(
    usage: Option<&Usage>,
    stale: bool,
    now: Timestamp,
    tz: &TimeZone,
) -> Vec<Span> {
    let mut out = vec![span("✳", Role::Brand), span(" ", Role::Normal)];
    match usage {
        None => out.push(span("—", Role::Dim)),
        Some(u) => {
            let five = u.five_hour.as_ref();
            out.push(value_span(five.and_then(|w| w.utilization)));
            let left = five
                .and_then(Window::resets_at)
                .map_or_else(|| "5h".to_string(), |at| short_left(at, now));
            out.push(span(format!(" ({left})"), Role::Normal));
            out.push(span("  ", Role::Normal));
            let week = u.seven_day.as_ref();
            out.push(value_span(week.and_then(|w| w.utilization)));
            let note = match week.and_then(Window::resets_at) {
                Some(at) => format!(" (week · {})", weekly_when(at, now, tz)),
                None => " (week)".to_string(),
            };
            out.push(span(note, Role::Normal));
        }
    }
    if stale {
        out.push(span(" ⚠", Role::Dim));
    }
    out
}

/// Plain-language tooltip for the menu bar item.
pub fn tooltip(usage: Option<&Usage>, now: Timestamp) -> String {
    let Some(u) = usage else {
        return "Claude Code usage".into();
    };
    let part = |name: &str, w: Option<&Window>| {
        let mut s = format!("{name} {}", pct(w.and_then(|w| w.utilization)));
        if let Some(at) = w.and_then(Window::resets_at) {
            s += &format!(", {}", resets(at, now));
        }
        s
    };
    format!(
        "{}\n{}",
        part("Session", u.five_hour.as_ref()),
        part("Weekly", u.seven_day.as_ref())
    )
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

/// Bar + percentage columns: `\t▓▓▓▓░░░░░░\t42%`.
fn meter_spans(out: &mut Vec<Span>, u: f64) {
    let (filled, empty) = bar_parts(u);
    let role = Role::Value(level(u));
    out.push(span("\t", Role::Normal));
    out.push(span(filled, role));
    out.push(span(empty, Role::Dim));
    out.push(span("\t", Role::Normal));
    out.push(span(pct(Some(u)), role));
}

/// Dropdown row, tab-separated into columns:
/// `Session (5h) ⇥ ▓▓▓▓░░░░░░ ⇥ 42% ⇥ resets in 2h 13m`.
pub fn row_spans(label: &str, w: Option<&Window>, now: Timestamp) -> Vec<Span> {
    let mut out = vec![span(label, Role::Normal)];
    match w.and_then(|w| w.utilization) {
        Some(u) => meter_spans(&mut out, u),
        None => {
            out.push(span("\t", Role::Normal));
            out.push(span("—", Role::Dim));
        }
    }
    if let Some(at) = w.and_then(Window::resets_at) {
        out.push(span("\t", Role::Normal));
        out.push(span(resets(at, now), Role::Normal));
    }
    out
}

/// `Extra usage ⇥ ▓▓░░░░░░░░ ⇥ 25% ⇥ $12.40 / $50.00`. None when disabled, or
/// when enabled with nothing to show (no utilization, $0 limit, $0 spent).
pub fn extra_row_spans(e: &ExtraUsage) -> Option<Vec<Span>> {
    let zero = |v: Option<f64>| v.unwrap_or(0.0) == 0.0;
    if e.is_enabled != Some(true)
        || (e.utilization.is_none() && zero(e.used_credits) && zero(e.monthly_limit))
    {
        return None;
    }
    let mut out = vec![span("Extra usage", Role::Normal)];
    if let Some(u) = e.utilization {
        meter_spans(&mut out, u);
    }
    let money = match (e.used_credits, e.monthly_limit) {
        (Some(used), Some(limit)) => Some(format!("${:.2} / ${:.2}", used / 100.0, limit / 100.0)),
        (Some(used), None) => Some(format!("${:.2} spent", used / 100.0)),
        _ => None,
    };
    if let Some(m) = money {
        out.push(span("\t", Role::Normal));
        out.push(span(m, Role::Normal));
    }
    Some(out)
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

    fn roles(spans: &[Span]) -> Vec<Role> {
        spans
            .iter()
            .filter(|s| s.role != Role::Normal)
            .map(|s| s.role)
            .collect()
    }

    #[test]
    fn levels() {
        assert_eq!(level(0.0), Level::Ok);
        assert_eq!(level(49.9), Level::Ok);
        assert_eq!(level(50.0), Level::Warn);
        assert_eq!(level(74.9), Level::Warn);
        assert_eq!(level(75.0), Level::High);
        assert_eq!(level(89.9), Level::High);
        assert_eq!(level(90.0), Level::Critical);
        assert_eq!(level(130.0), Level::Critical);
        assert_eq!(level(f64::NAN), Level::Ok);
    }

    #[test]
    fn bars() {
        assert_eq!(bar_parts(0.0), (String::new(), "░".repeat(10)));
        assert_eq!(bar_parts(42.0), ("▓".repeat(4), "░".repeat(6)));
        assert_eq!(bar_parts(150.0), ("▓".repeat(10), String::new()));
        assert_eq!(bar_parts(-3.0), (String::new(), "░".repeat(10)));
    }

    #[test]
    fn time_left() {
        let now = t("2026-12-17T12:00:00Z");
        assert_eq!(short_left(t("2026-12-17T14:13:00Z"), now), "2h13m");
        assert_eq!(short_left(t("2026-12-17T13:05:00Z"), now), "1h05m");
        assert_eq!(short_left(t("2026-12-17T12:47:00Z"), now), "47m");
        assert_eq!(short_left(t("2026-12-17T12:00:20Z"), now), "1m");
        assert_eq!(short_left(t("2026-12-17T12:59:30Z"), now), "1h00m");
        assert_eq!(short_left(t("2026-12-17T11:00:00Z"), now), "now");
        assert_eq!(short_left(t("2026-12-23T19:00:00Z"), now), "6d7h");
    }

    #[test]
    fn titles() {
        let now = t("2026-12-17T12:00:00Z");
        let utc = TimeZone::UTC;
        let title = |u: Option<&Usage>, stale| title_spans_in_tz(u, stale, now, &utc);
        let u = parse_usage(
            r#"{"five_hour":{"utilization":81.2,"resets_at":"2026-12-17T14:13:00Z"},
                "seven_day":{"utilization":62,"resets_at":"2026-12-20T09:00:00Z"}}"#,
        )
        .unwrap();
        let s = title(Some(&u), false);
        assert_eq!(plain(&s), "✳ 81% (2h13m)  62% (week · Sun 09:00)");
        assert_eq!(
            roles(&s),
            vec![
                Role::Brand,
                Role::Value(Level::High),
                Role::Value(Level::Warn)
            ]
        );
        assert_eq!(
            plain(&title(Some(&u), true)),
            "✳ 81% (2h13m)  62% (week · Sun 09:00) ⚠"
        );
        // No reset times known: fall back to naming the windows.
        assert_eq!(
            plain(&title(Some(&Usage::default()), false)),
            "✳ — (5h)  — (week)"
        );
        assert_eq!(plain(&title(None, false)), "✳ —");
        assert_eq!(plain(&title(None, true)), "✳ — ⚠");
    }

    #[test]
    fn weekly_reset_text() {
        let now = t("2026-12-17T12:00:00Z"); // a Thursday
        let utc = TimeZone::UTC;
        assert_eq!(
            weekly_when(t("2026-12-20T09:00:00Z"), now, &utc),
            "Sun 09:00"
        );
        assert_eq!(
            weekly_when(t("2026-12-17T18:00:00Z"), now, &utc),
            "Thu 18:00"
        );
        // 6+ days out lands on today's weekday: add the date.
        assert_eq!(
            weekly_when(t("2026-12-24T09:00:00Z"), now, &utc),
            "Thu 24 09:00"
        );
        assert_eq!(weekly_when(t("2026-12-17T11:00:00Z"), now, &utc), "now");
        let plus2 = TimeZone::fixed(Offset::constant(2));
        assert_eq!(
            weekly_when(t("2026-12-20T09:00:00Z"), now, &plus2),
            "Sun 11:00"
        );
    }

    #[test]
    fn tooltips() {
        let now = t("2026-12-17T12:00:00Z");
        let u = parse_usage(r#"{"five_hour":{"utilization":35},"seven_day":{"utilization":72}}"#)
            .unwrap();
        assert_eq!(tooltip(Some(&u), now), "Session 35%\nWeekly 72%");
        assert_eq!(tooltip(None, now), "Claude Code usage");
    }

    #[test]
    fn reset_times() {
        let now = t("2026-12-17T12:00:00Z");
        let utc = TimeZone::UTC;
        let r = |at: &str| resets_in_tz(t(at), now, &utc);
        assert_eq!(r("2026-12-17T12:13:00Z"), "resets in 13m");
        assert_eq!(r("2026-12-17T12:00:01Z"), "resets in 1m");
        assert_eq!(r("2026-12-17T14:13:00Z"), "resets in 2h 13m");
        assert_eq!(r("2026-12-21T09:00:00Z"), "resets Mon Dec 21 09:00");
        assert_eq!(r("2026-12-24T09:00:00Z"), "resets Thu Dec 24 09:00");
        assert_eq!(r("2026-12-18T12:00:00Z"), "resets Fri Dec 18 12:00");
        assert_eq!(r("2026-12-18T11:59:30Z"), "resets in 24h 0m");
        assert_eq!(r("2026-12-17T11:00:00Z"), "resetting…");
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
            r#"{"five_hour":{"utilization":81,"resets_at":"2026-12-17T14:13:00Z"},
                "seven_day":{"utilization":null},
                "extra_usage":{"is_enabled":true,"monthly_limit":5000,"used_credits":1240,"utilization":24.8}}"#,
        )
        .unwrap();
        let s = row_spans("Session (5h)", u.five_hour.as_ref(), now);
        assert_eq!(plain(&s), "Session (5h)\t▓▓▓▓▓▓▓▓░░\t81%\tresets in 2h 13m");
        assert_eq!(
            roles(&s),
            vec![
                Role::Value(Level::High),
                Role::Dim,
                Role::Value(Level::High)
            ]
        );
        assert_eq!(
            plain(&row_spans("Weekly (all models)", u.seven_day.as_ref(), now)),
            "Weekly (all models)\t—"
        );
        assert_eq!(plain(&row_spans("Weekly", None, now)), "Weekly\t—");
        let extra = extra_row_spans(u.extra_usage.as_ref().unwrap()).unwrap();
        assert_eq!(
            plain(&extra),
            "Extra usage\t▓▓░░░░░░░░\t25%\t$12.40 / $50.00"
        );
        assert_eq!(extra_row_spans(&ExtraUsage::default()), None);
        let empty = parse_usage(
            r#"{"extra_usage":{"is_enabled":true,"monthly_limit":0,"used_credits":0,"utilization":null}}"#,
        )
        .unwrap();
        assert_eq!(extra_row_spans(empty.extra_usage.as_ref().unwrap()), None);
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
