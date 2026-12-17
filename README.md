# claude-meter

Claude Code plan usage in the macOS menu bar: the same numbers as `/usage` in Claude Code.

```
✳ 42% · 18%          ← 5-hour session · weekly (all models)
```

The dropdown shows:
- each limit with a bar and its reset time: session (5h), weekly all models, weekly Opus and weekly Sonnet (the last two only when your plan reports them)
- extra usage spend, when enabled
- when it last updated, or the current error
- Refresh now, the Refresh interval submenu, and Quit

## Requirements

- macOS, with Claude Code signed in with a Claude subscription (`claude` → `/login`).
  API-key, Bedrock and gateway logins have no plan limits to show.
- Rust (`brew install rust`).

## Run

```sh
cargo run --release
```

Every fetch is logged to stderr (`[13:05:47] fetch: ok`).

## Install as an app (no Dock icon, survives reboots)

```sh
./scripts/bundle.sh
rm -rf /Applications/claude-meter.app      # when updating: quit claude-meter first
ditto target/claude-meter.app /Applications/claude-meter.app
open /Applications/claude-meter.app
```

Remove the old bundle before copying. Writing a rebuilt binary over the old one in place
can make macOS reject it, because it caches code signatures.

To start it at login: System Settings → General → Login Items → **+** → `claude-meter.app`.

## Refresh interval

The default is **30 s**. Change it from the menu (**Refresh interval** → 15s / 30s / 1m / 2m / 5m), or edit
`~/Library/Application Support/claude-meter/config.json`:

```json
{ "refresh_secs": 45 }
```

Any value from 10 s to 86400 s (24 h) works; values outside that range are clamped. A value that isn't one of the presets appears in the menu as "Custom". The file is read at startup, so quit and reopen claude-meter after editing it. Choosing an interval from the menu overwrites the file.

After a 429, a 5xx, or a locked Keychain, the app backs off: it doubles the delay, up to 5 minutes (or your interval, if that is longer). It returns to your interval after the next response that is not one of those errors. **Refresh now** always fetches immediately. Several clicks during a fetch count as one.

## How it works

- It reads Claude Code's OAuth token from the Keychain item `Claude Code-credentials` with `/usr/bin/security`, the same tool Claude Code uses, so macOS doesn't ask for permission.
- It calls `GET https://api.anthropic.com/api/oauth/usage`, the endpoint behind `/usage`. TLS is checked against the macOS trust store, so CAs installed by an admin (for example a corporate TLS proxy) are trusted.
- It is **read-only**. It never refreshes the token or writes to the Keychain or `~/.claude`. If the token has expired, it shows "Token expired" until any `claude` command refreshes it.

The usage endpoint is undocumented and may change. Every field is optional, and a field that is missing, `null` or of an unexpected type is treated as absent, so a change hides a row instead of crashing the app. Errors show in the dropdown, and ⚠ appears in the title while the data is stale.

## Uninstall

Quit from the menu, then delete `claude-meter.app` and `~/Library/Application Support/claude-meter/`.
