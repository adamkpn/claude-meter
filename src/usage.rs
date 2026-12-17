//! Reads Claude Code's OAuth token from the Keychain and fetches plan usage
//! from the same endpoint Claude Code's `/usage` screen uses.
//!
//! The endpoint is undocumented, so every response field is optional, unknown
//! fields are ignored, and a field with an unexpected type or `null` reads as
//! absent: a schema change blanks a row instead of breaking the app.

use std::fmt;
use std::process::Command;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const OAUTH_BETA: &str = "oauth-2025-04-20";
/// `security` exit status for errSecItemNotFound.
const SEC_ITEM_NOT_FOUND: i32 = 44;

/// Deserializes any value into `Some(T)`, or `None` if it is null or the wrong type.
fn lenient<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(T::deserialize(v).ok())
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Usage {
    #[serde(default, deserialize_with = "lenient")]
    pub five_hour: Option<Window>,
    #[serde(default, deserialize_with = "lenient")]
    pub seven_day: Option<Window>,
    #[serde(default, deserialize_with = "lenient")]
    pub seven_day_opus: Option<Window>,
    #[serde(default, deserialize_with = "lenient")]
    pub seven_day_sonnet: Option<Window>,
    #[serde(default, deserialize_with = "lenient")]
    pub extra_usage: Option<ExtraUsage>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Window {
    /// Percent of the limit used, 0–100 (can exceed 100).
    #[serde(default, deserialize_with = "lenient")]
    pub utilization: Option<f64>,
    /// RFC 3339 timestamp; kept as a string so an odd format can't fail the whole parse.
    #[serde(default, deserialize_with = "lenient")]
    resets_at: Option<String>,
}

impl Window {
    pub fn resets_at(&self) -> Option<DateTime<Utc>> {
        let raw = self.resets_at.as_deref()?;
        DateTime::parse_from_rfc3339(raw)
            .ok()
            .map(|d| d.with_timezone(&Utc))
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ExtraUsage {
    #[serde(default, deserialize_with = "lenient")]
    pub is_enabled: Option<bool>,
    /// Monthly spend cap, in cents.
    #[serde(default, deserialize_with = "lenient")]
    pub monthly_limit: Option<f64>,
    /// Spend so far this month, in cents.
    #[serde(default, deserialize_with = "lenient")]
    pub used_credits: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub utilization: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FetchError {
    NotLoggedIn(String),
    KeychainUnavailable(String),
    TokenExpired,
    RateLimited,
    Server(u16),
    Http(u16),
    Network(String),
    Parse(String),
}

impl FetchError {
    /// Errors where hammering the endpoint makes things worse.
    pub fn wants_backoff(&self) -> bool {
        matches!(
            self,
            FetchError::RateLimited | FetchError::Server(_) | FetchError::KeychainUnavailable(_)
        )
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::NotLoggedIn(why) => write!(f, "{why}"),
            FetchError::KeychainUnavailable(why) => {
                write!(f, "Keychain locked or access denied: {why}")
            }
            FetchError::TokenExpired => write!(f, "Token expired: run any `claude` command"),
            FetchError::RateLimited => write!(f, "Rate limited by Anthropic, backing off"),
            FetchError::Server(s) => write!(f, "Anthropic server error ({s}), backing off"),
            FetchError::Http(s) => write!(f, "Unexpected HTTP status {s}"),
            FetchError::Network(e) => write!(f, "Network error: {e}"),
            FetchError::Parse(e) => write!(f, "Unexpected response: {e}"),
        }
    }
}

#[derive(Deserialize)]
struct Credentials {
    #[serde(rename = "claudeAiOauth")]
    oauth: Option<OAuth>,
}

#[derive(Deserialize)]
struct OAuth {
    #[serde(rename = "accessToken")]
    access_token: String,
    /// Unix epoch milliseconds.
    #[serde(rename = "expiresAt")]
    expires_at: Option<i64>,
}

/// Reads the access token through `/usr/bin/security`, the same tool Claude
/// Code uses, so the Keychain item's access list already allows it.
/// Re-read on every poll so tokens refreshed by Claude Code are picked up.
pub fn read_token() -> Result<String, FetchError> {
    // Claude Code stores the item under the login user's account; scope to it so
    // a stale duplicate item can't win, and fall back to service-only lookup.
    let user = std::env::var("USER").ok().filter(|u| !u.is_empty());
    let raw = match user {
        Some(u) => match keychain_lookup(Some(&u)) {
            Err(FetchError::NotLoggedIn(_)) => keychain_lookup(None),
            other => other,
        },
        None => keychain_lookup(None),
    }?;
    parse_token(&raw, Utc::now())
}

fn keychain_lookup(account: Option<&str>) -> Result<String, FetchError> {
    let mut cmd = Command::new("/usr/bin/security");
    cmd.args(["find-generic-password", "-s", KEYCHAIN_SERVICE]);
    if let Some(a) = account {
        cmd.args(["-a", a]);
    }
    let out = cmd
        .arg("-w")
        .output()
        .map_err(|e| FetchError::KeychainUnavailable(format!("cannot run `security`: {e}")))?;
    match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Some(SEC_ITEM_NOT_FOUND) => Err(FetchError::NotLoggedIn(
            "No Claude Code login in Keychain: run `claude` and /login".into(),
        )),
        code => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(FetchError::KeychainUnavailable(if stderr.is_empty() {
                format!("`security` exited with {code:?}")
            } else {
                stderr
            }))
        }
    }
}

fn parse_token(raw: &str, now: DateTime<Utc>) -> Result<String, FetchError> {
    let creds: Credentials = serde_json::from_str(raw.trim())
        .map_err(|e| FetchError::NotLoggedIn(format!("Unreadable Keychain entry: {e}")))?;
    let oauth = creds.oauth.ok_or_else(|| {
        FetchError::NotLoggedIn("Not signed in with a Claude subscription".into())
    })?;
    if oauth.expires_at.is_some_and(|ms| ms <= now.timestamp_millis()) {
        return Err(FetchError::TokenExpired);
    }
    Ok(oauth.access_token)
}

pub fn agent() -> ureq::Agent {
    // Use the macOS trust store so admin-installed (e.g. corporate proxy) CAs work.
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
}

pub fn fetch(agent: &ureq::Agent, token: &str) -> Result<Usage, FetchError> {
    let mut resp = agent
        .get(USAGE_URL)
        .header("Authorization", &format!("Bearer {token}"))
        .header("anthropic-beta", OAUTH_BETA)
        .header("User-Agent", concat!("claude-meter/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| FetchError::Network(e.to_string()))?;
    match resp.status().as_u16() {
        200..=299 => {
            let body = resp
                .body_mut()
                .read_to_string()
                .map_err(|e| FetchError::Network(e.to_string()))?;
            parse_usage(&body)
        }
        401 => Err(FetchError::TokenExpired),
        429 => Err(FetchError::RateLimited),
        s @ 500..=599 => Err(FetchError::Server(s)),
        s => Err(FetchError::Http(s)),
    }
}

pub fn parse_usage(body: &str) -> Result<Usage, FetchError> {
    serde_json::from_str(body).map_err(|e| FetchError::Parse(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_response() {
        let body = r#"{
            "five_hour": {"utilization": 42.0, "resets_at": "2026-12-17T15:00:00.123456+00:00"},
            "seven_day": {"utilization": 18, "resets_at": "2026-12-22T09:00:00+00:00"},
            "seven_day_opus": {"utilization": 3.5, "resets_at": null},
            "seven_day_sonnet": {"utilization": 10.0, "resets_at": "2026-12-22T09:00:00Z"},
            "extra_usage": {"is_enabled": true, "monthly_limit": 5000, "used_credits": 1240.0, "utilization": 24.8}
        }"#;
        let u = parse_usage(body).unwrap();
        let five = u.five_hour.unwrap();
        assert_eq!(five.utilization, Some(42.0));
        assert_eq!(
            five.resets_at().unwrap().to_rfc3339(),
            "2026-12-17T15:00:00.123456+00:00"
        );
        assert_eq!(u.seven_day.unwrap().utilization, Some(18.0));
        assert_eq!(u.seven_day_opus.unwrap().resets_at(), None);
        let extra = u.extra_usage.unwrap();
        assert_eq!(extra.is_enabled, Some(true));
        assert_eq!(extra.monthly_limit, Some(5000.0));
    }

    #[test]
    fn tolerates_nulls_unknown_fields_and_empty() {
        let u = parse_usage(
            r#"{"five_hour": {"utilization": 1.0}, "seven_day": null,
                "seven_day_opus": null, "extra_usage": null, "brand_new_field": {"x": 1}}"#,
        )
        .unwrap();
        assert_eq!(u.five_hour.unwrap().utilization, Some(1.0));
        assert!(u.seven_day.is_none() && u.seven_day_opus.is_none() && u.extra_usage.is_none());
        assert_eq!(parse_usage("{}").unwrap(), Usage::default());
    }

    #[test]
    fn bad_resets_at_does_not_fail_parse() {
        let u = parse_usage(r#"{"five_hour": {"utilization": 5, "resets_at": "soon"}}"#).unwrap();
        assert_eq!(u.five_hour.unwrap().resets_at(), None);
    }

    #[test]
    fn wrong_types_and_nulls_blank_only_that_field() {
        let u = parse_usage(
            r#"{"five_hour": {"utilization": "42", "resets_at": 1766000000},
                "seven_day": "unexpected",
                "seven_day_opus": {"utilization": 7},
                "extra_usage": {"is_enabled": null, "monthly_limit": "lots", "used_credits": 5}}"#,
        )
        .unwrap();
        assert_eq!(u.five_hour, Some(Window::default()));
        assert_eq!(u.seven_day, None);
        assert_eq!(u.seven_day_opus.unwrap().utilization, Some(7.0));
        let extra = u.extra_usage.unwrap();
        assert_eq!((extra.is_enabled, extra.monthly_limit, extra.used_credits), (None, None, Some(5.0)));
    }

    #[test]
    fn rejects_non_json() {
        assert!(matches!(parse_usage("<html>"), Err(FetchError::Parse(_))));
    }

    #[test]
    fn token_parsing() {
        let now = DateTime::parse_from_rfc3339("2026-12-17T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let future = now.timestamp_millis() + 60_000;
        let past = now.timestamp_millis() - 1;
        let ok = format!(r#"{{"claudeAiOauth":{{"accessToken":"tok","expiresAt":{future}}}}}"#);
        assert_eq!(parse_token(&ok, now).unwrap(), "tok");
        let expired = format!(r#"{{"claudeAiOauth":{{"accessToken":"tok","expiresAt":{past}}}}}"#);
        assert_eq!(parse_token(&expired, now), Err(FetchError::TokenExpired));
        assert!(matches!(parse_token("{}", now), Err(FetchError::NotLoggedIn(_))));
        assert!(matches!(parse_token("garbage", now), Err(FetchError::NotLoggedIn(_))));
    }
}
