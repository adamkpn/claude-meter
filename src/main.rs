//! claude-meter: Claude Code plan usage in the macOS menu bar.

mod config;
mod format;
mod login;
mod snapshot;
mod style;
mod usage;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use jiff::{Timestamp, ZonedDateTime};
use objc2_foundation::NSAttributedString;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

use config::{Appearance, Config};
use style::Surface;
use usage::{FetchError, Usage};

const PRESETS: [u64; 5] = [15, 30, 60, 120, 300];
const APPEARANCES: [(Appearance, &str); 3] = [
    (Appearance::Auto, "Automatic (follow menu bar)"),
    (Appearance::Light, "Light"),
    (Appearance::Dark, "Dark"),
];
const MAX_BACKOFF_SECS: u64 = 300;
/// `0.1.0 (abc1234)`, or just the version when built outside a git checkout.
fn build_version() -> String {
    let commit = env!("CLAUDE_METER_COMMIT");
    let version = env!("CARGO_PKG_VERSION");
    if commit.is_empty() {
        version.to_string()
    } else {
        format!("{version} ({commit})")
    }
}

/// How often the dropdown text is re-rendered so "resets in" / "ago" stay current.
const TICK: Duration = Duration::from_secs(5);

enum UserEvent {
    Menu(MenuEvent),
    Fetched(Result<Usage, FetchError>),
}

enum Cmd {
    RefreshNow,
    SetInterval(u64),
}

fn main() {
    // For `brew test` and bug reports; any other argument is ignored.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("claude-meter {}", build_version());
        return;
    }

    let cfg = Config::load();

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    // Without a handler, tray-icon queues every hover/click on the status item in an
    // unbounded global channel that nobody reads. Must be set before the first event.
    TrayIconEvent::set_event_handler(Some(|_: TrayIconEvent| {}));

    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = proxy.send_event(UserEvent::Menu(e));
    })));

    let (cmd_tx, cmd_rx) = mpsc::channel();
    let proxy = event_loop.create_proxy();
    let interval = cfg.refresh_secs;
    thread::spawn(move || worker(cmd_rx, proxy, interval));

    let mut app: Option<App> = None;
    let mut cfg = cfg;
    // Fixed deadline so unrelated wake-ups (mouse, menu) don't keep postponing the tick.
    let mut next_tick = Instant::now() + TICK;

    event_loop.run(move |event, _, control_flow| {
        if *control_flow != ControlFlow::Exit {
            *control_flow = ControlFlow::WaitUntil(next_tick);
        }
        match event {
            // tray-icon requires the status item to be created once the loop is running.
            Event::NewEvents(StartCause::Init) => match App::new(&cfg) {
                Ok(a) => {
                    style::apply_appearance(cfg.appearance, &a.menu);
                    app = Some(a);
                }
                Err(e) => {
                    eprintln!("claude-meter: cannot create menu bar item: {e}");
                    *control_flow = ControlFlow::Exit;
                }
            },
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                next_tick = Instant::now() + TICK;
                *control_flow = ControlFlow::WaitUntil(next_tick);
                if let Some(a) = &mut app {
                    a.render();
                }
            }
            Event::UserEvent(UserEvent::Fetched(result)) => {
                if let Some(a) = &mut app {
                    a.on_fetch(result);
                }
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let Some(a) = &mut app else { return };
                if e.id == *a.quit.id() {
                    *control_flow = ControlFlow::Exit;
                } else if e.id == *a.refresh.id() {
                    let _ = cmd_tx.send(Cmd::RefreshNow);
                } else if let Some(secs) = a.interval_clicked(&e) {
                    cfg.refresh_secs = secs;
                    if let Err(err) = cfg.save() {
                        eprintln!("claude-meter: cannot save config: {err}");
                    }
                    let _ = cmd_tx.send(Cmd::SetInterval(secs));
                } else if let Some(appearance) = a.appearance_clicked(&e) {
                    cfg.appearance = appearance;
                    if let Err(err) = cfg.save() {
                        eprintln!("claude-meter: cannot save config: {err}");
                    }
                    style::apply_appearance(appearance, &a.menu);
                    a.render();
                } else if e.id == *a.login.id() {
                    a.toggle_login();
                }
            }
            _ => {}
        }
    });
}

/// Polls on its own thread so a slow network never blocks the menu.
fn worker(rx: Receiver<Cmd>, proxy: EventLoopProxy<UserEvent>, mut interval: u64) {
    let agent = usage::agent();
    let mut backoff: Option<u64> = None;
    loop {
        let fetched_at = Instant::now();
        let result = usage::read_token().and_then(|t| usage::fetch(&agent, &t));
        eprintln!(
            "[{}] fetch: {}",
            ZonedDateTime::now().strftime("%H:%M:%S"),
            match &result {
                Ok(_) => "ok".to_string(),
                Err(e) => e.to_string(),
            }
        );
        backoff = match &result {
            Err(e) if e.wants_backoff() => Some(clamp_backoff(
                backoff.unwrap_or(interval).saturating_mul(2),
                interval,
            )),
            _ => None,
        };
        if proxy.send_event(UserEvent::Fetched(result)).is_err() {
            return; // event loop is gone
        }

        // Clicks queued while that fetch ran are already answered by it; drop them,
        // but keep any interval change.
        loop {
            match rx.try_recv() {
                Ok(Cmd::RefreshNow) => {}
                Ok(Cmd::SetInterval(secs)) => {
                    interval = secs;
                    backoff = backoff.map(|b| clamp_backoff(b, interval));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        let mut deadline = fetched_at + Duration::from_secs(backoff.unwrap_or(interval));
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Cmd::RefreshNow) | Err(RecvTimeoutError::Timeout) => break,
                Ok(Cmd::SetInterval(secs)) if secs == interval => {}
                Ok(Cmd::SetInterval(secs)) => {
                    // New interval counts from the last fetch, and an active backoff is kept.
                    interval = secs;
                    backoff = backoff.map(|b| clamp_backoff(b, interval));
                    deadline = fetched_at + Duration::from_secs(backoff.unwrap_or(interval));
                    if deadline <= Instant::now() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Backoff never drops below the interval or exceeds 5 min (or the interval, if longer).
fn clamp_backoff(secs: u64, interval: u64) -> u64 {
    secs.clamp(interval, MAX_BACKOFF_SECS.max(interval))
}

/// Indices into `App::rows`, in menu order: session, weekly, Opus, Sonnet, extra usage.
const SESSION: usize = 0;
const WEEKLY: usize = 1;

struct App {
    tray: TrayIcon,
    menu: Menu,
    rows: [MenuItem; 5],
    row_visible: [bool; 5],
    status: MenuItem,
    refresh: MenuItem,
    login: CheckMenuItem,
    quit: MenuItem,
    intervals: Vec<(u64, CheckMenuItem)>,
    appearance: Appearance,
    appearances: Vec<(Appearance, CheckMenuItem)>,
    last_ok: Option<(Usage, Timestamp)>,
    last_err: Option<String>,
}

impl App {
    fn new(cfg: &Config) -> Result<App, String> {
        let refresh_secs = cfg.refresh_secs;
        let menu = Menu::new();
        // Enabled on purpose: AppKit dims disabled items, washing out the colours.
        // Clicking a usage row does nothing.
        let rows: [MenuItem; 5] = std::array::from_fn(|_| MenuItem::new("", true, None));
        let status = MenuItem::new("Loading…", false, None);
        let refresh = MenuItem::new("Refresh now", true, None);
        let quit = MenuItem::new("Quit Claude Meter", true, None);
        let version = MenuItem::new(format!("Version {}", build_version()), false, None);
        let login = CheckMenuItem::new("Start at Login", true, false, None);

        let interval_menu = Submenu::new("Refresh interval", true);
        let mut intervals: Vec<(u64, CheckMenuItem)> = PRESETS
            .iter()
            .map(|&s| {
                (
                    s,
                    CheckMenuItem::new(format::interval_label(s), true, s == refresh_secs, None),
                )
            })
            .collect();
        if !PRESETS.contains(&refresh_secs) {
            let label = format!("Custom ({})", format::interval_label(refresh_secs));
            intervals.push((refresh_secs, CheckMenuItem::new(label, true, true, None)));
        }
        for (_, item) in &intervals {
            interval_menu.append(item).map_err(|e| e.to_string())?;
        }

        let appearance_menu = Submenu::new("Appearance", true);
        let appearances: Vec<(Appearance, CheckMenuItem)> = APPEARANCES
            .iter()
            .map(|&(a, label)| {
                (
                    a,
                    CheckMenuItem::new(label, true, a == cfg.appearance, None),
                )
            })
            .collect();
        for (_, item) in &appearances {
            appearance_menu.append(item).map_err(|e| e.to_string())?;
        }

        let settings = Submenu::new("Settings", true);
        settings
            .append_items(&[
                &interval_menu,
                &appearance_menu,
                &PredefinedMenuItem::separator(),
                &login,
            ])
            .map_err(|e| e.to_string())?;

        // Session and weekly rows are always shown; the rest only when the API returns them.
        let items: [&dyn IsMenuItem; 9] = [
            &rows[SESSION],
            &rows[WEEKLY],
            &status,
            &PredefinedMenuItem::separator(),
            &refresh,
            &settings,
            &PredefinedMenuItem::separator(),
            &version,
            &quit,
        ];
        menu.append_items(&items).map_err(|e| e.to_string())?;

        let tray = TrayIconBuilder::new()
            .with_title("✳ —")
            .with_tooltip("Claude Code usage")
            .with_menu(Box::new(menu.clone()))
            .build()
            .map_err(|e| e.to_string())?;

        let mut app = App {
            tray,
            menu,
            rows,
            row_visible: [true, true, false, false, false],
            status,
            refresh,
            login,
            quit,
            intervals,
            appearance: cfg.appearance,
            appearances,
            last_ok: None,
            last_err: None,
        };
        if let Err(err) = login::repair() {
            eprintln!("claude-meter: cannot repair Start at Login: {err}");
        }
        app.sync_login();
        app.render();
        Ok(app)
    }

    /// Shows the LaunchAgent's real state; a `brew services` agent wins and disables the item.
    fn sync_login(&self) {
        let state = login::state();
        self.login.set_checked(state != login::State::Off);
        self.login.set_enabled(state != login::State::BrewService);
        self.login.set_text(match state {
            login::State::BrewService => "Start at Login (via brew services)",
            _ => "Start at Login",
        });
    }

    fn toggle_login(&self) {
        // muda has already flipped the check mark; act on the state on disk instead.
        let result = match login::state() {
            login::State::Off => login::enable(),
            login::State::On => login::disable(),
            login::State::BrewService => Ok(()),
        };
        if let Err(err) = result {
            eprintln!("claude-meter: cannot change Start at Login: {err}");
        }
        self.sync_login();
    }

    fn on_fetch(&mut self, result: Result<Usage, FetchError>) {
        match result {
            Ok(u) => {
                if let Err(err) = snapshot::write(&u) {
                    eprintln!("claude-meter: cannot write the widget data: {err}");
                }
                self.last_ok = Some((u, Timestamp::now()));
                self.last_err = None;
            }
            Err(e) => self.last_err = Some(e.to_string()),
        }
        self.render();
    }

    /// Returns the newly chosen interval if `e` was an interval item.
    fn interval_clicked(&self, e: &MenuEvent) -> Option<u64> {
        let secs = self.intervals.iter().find(|(_, i)| e.id == *i.id())?.0;
        // muda toggles check items itself; enforce radio behaviour.
        for (s, item) in &self.intervals {
            item.set_checked(*s == secs);
        }
        Some(secs)
    }

    /// Returns the newly chosen appearance if `e` was an appearance item.
    fn appearance_clicked(&mut self, e: &MenuEvent) -> Option<Appearance> {
        let chosen = self.appearances.iter().find(|(_, i)| e.id == *i.id())?.0;
        for (a, item) in &self.appearances {
            item.set_checked(*a == chosen);
        }
        self.appearance = chosen;
        Some(chosen)
    }

    fn render(&mut self) {
        let now = Timestamp::now();
        let usage = self.last_ok.as_ref().map(|(u, _)| u);
        let theme = style::theme(&self.tray, self.appearance);

        let title = format::title_spans(usage, self.last_err.is_some(), now);
        self.tray
            .set_attributed_title(Some(&style::attributed(&title, theme, Surface::MenuBar)));
        let _ = self.tray.set_tooltip(Some(format::tooltip(usage, now)));

        let rows: [Option<Vec<format::Span>>; 5] = match usage {
            Some(u) => [
                Some(format::row_spans("Session (5h)", u.five_hour.as_ref(), now)),
                Some(format::row_spans(
                    "Weekly (all models)",
                    u.seven_day.as_ref(),
                    now,
                )),
                u.seven_day_opus
                    .as_ref()
                    .map(|w| format::row_spans("Weekly (Opus)", Some(w), now)),
                u.seven_day_sonnet
                    .as_ref()
                    .map(|w| format::row_spans("Weekly (Sonnet)", Some(w), now)),
                u.extra_usage.as_ref().and_then(format::extra_row_spans),
            ],
            None => [
                Some(format::row_spans("Session (5h)", None, now)),
                Some(format::row_spans("Weekly (all models)", None, now)),
                None,
                None,
                None,
            ],
        };
        for (idx, spans) in rows.into_iter().enumerate() {
            let text = spans.map(|s| style::attributed(&s, theme, Surface::Menu));
            self.set_row(idx, text.as_deref());
        }

        let status = match (&self.last_err, &self.last_ok) {
            (None, Some((_, at))) => format!("Updated {}", format::ago(*at, now)),
            (None, None) => "Loading…".into(),
            (Some(err), Some((_, at))) => {
                format!(
                    "⚠ {} · data from {}",
                    format::truncate(err, 70),
                    format::ago(*at, now)
                )
            }
            (Some(err), None) => format!("⚠ {}", format::truncate(err, 90)),
        };
        self.status.set_text(status);
    }

    /// Updates a row's text, inserting or removing it to show/hide.
    fn set_row(&mut self, idx: usize, text: Option<&NSAttributedString>) {
        let pos = self.row_visible[..idx].iter().filter(|v| **v).count();
        match (text, self.row_visible[idx]) {
            (Some(t), true) => self.rows[idx].set_attributed_title(Some(t)),
            (Some(t), false) => {
                self.rows[idx].set_attributed_title(Some(t));
                if self.menu.insert(&self.rows[idx], pos).is_ok() {
                    self.row_visible[idx] = true;
                }
            }
            (None, true) => {
                if self.menu.remove(&self.rows[idx]).is_ok() {
                    self.row_visible[idx] = false;
                }
            }
            (None, false) => {}
        }
    }
}
