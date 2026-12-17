//! Start at Login: a per-user LaunchAgent in `~/Library/LaunchAgents`.
//!
//! The plist only takes effect at the next login. Turning it on doesn't start a
//! second copy now, and turning it off doesn't stop this one, even when launchd
//! started it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const LABEL: &str = "io.github.adamkpn.claude-meter";
/// What `brew services start claude-meter` writes for the Homebrew formula.
const BREW_SERVICE_PLIST: &str = "homebrew.mxcl.claude-meter.plist";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// `brew services` already starts it at login; ours would start a second copy.
    BrewService,
}

fn agents_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Library/LaunchAgents"))
}

fn plist_path() -> Option<PathBuf> {
    agents_dir().map(|d| d.join(format!("{LABEL}.plist")))
}

pub fn state() -> State {
    let Some(dir) = agents_dir() else {
        return State::Off;
    };
    if dir.join(BREW_SERVICE_PLIST).exists() {
        State::BrewService
    } else if dir.join(format!("{LABEL}.plist")).exists() {
        State::On
    } else {
        State::Off
    }
}

pub fn enable() -> Result<(), String> {
    let p = plist_path().ok_or("no home directory")?;
    let exe = std::env::current_exe().map_err(|e| format!("cannot find own binary: {e}"))?;
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::write(&p, plist_xml(&stable_exe(&exe))).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn disable() -> Result<(), String> {
    let p = plist_path().ok_or("no home directory")?;
    match fs::remove_file(&p) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("{}: {e}", p.display())),
        _ => Ok(()),
    }
}

/// A Homebrew formula runs from `<prefix>/Cellar/claude-meter/<version>/…`, which
/// `brew upgrade` deletes. Point at `<prefix>/opt/claude-meter/…` instead, which
/// always links to the installed version.
fn stable_exe(exe: &Path) -> PathBuf {
    let s = exe.to_string_lossy();
    if let Some((prefix, rest)) = s.split_once("/Cellar/claude-meter/")
        && let Some((_version, inside)) = rest.split_once('/')
    {
        return PathBuf::from(format!("{prefix}/opt/claude-meter/{inside}"));
    }
    exe.to_path_buf()
}

fn plist_xml(program: &Path) -> String {
    let program = xml_escape(&program.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{program}</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_path() {
        let cellar = Path::new(
            "/opt/homebrew/Cellar/claude-meter/0.1.0/claude-meter.app/Contents/MacOS/claude-meter",
        );
        assert_eq!(
            stable_exe(cellar),
            Path::new(
                "/opt/homebrew/opt/claude-meter/claude-meter.app/Contents/MacOS/claude-meter"
            )
        );
        let app = Path::new("/Applications/claude-meter.app/Contents/MacOS/claude-meter");
        assert_eq!(stable_exe(app), app);
    }

    #[test]
    fn plist() {
        let xml = plist_xml(Path::new("/tmp/A&B/claude-meter"));
        assert!(xml.contains("<string>/tmp/A&amp;B/claude-meter</string>"));
        assert!(xml.contains(&format!("<string>{LABEL}</string>")));
        assert!(xml.contains("<key>RunAtLoad</key><true/>"));
    }
}
