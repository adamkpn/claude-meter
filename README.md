# claude-meter

Claude Code plan usage in the macOS menu bar: the same numbers as `/usage` in Claude Code.

```
✳ 35% (2h13m)  72% (week · Sun 09:00)
  │    │        │         └ when the weekly limit resets (adds the date when 6+ days away)
  │    │        └ weekly usage, all models
  │    └ time left until the 5-hour session resets
  └ session usage
```

Percentages are coloured by how close you are to the limit:

| Colour | Usage |
|---|---|
| green | below 50% |
| yellow | 50 to 74% (a darker amber on a light menu bar, for contrast) |
| orange | 75 to 89% |
| red | 90% and above |

The dropdown shows:
- each limit with a coloured bar, its percentage and its reset time: session (5h), weekly all models, weekly Opus and weekly Sonnet (the last two only when your plan reports them)
- extra usage spend, when enabled and non-zero
- when it last updated, or the current error
- Refresh now, Refresh interval, Appearance, and Quit

Hovering the menu bar item shows the same numbers as plain text.

**Appearance** picks the colour palette: Automatic (follows the menu bar, the default), Light or Dark.
macOS draws the menu bar background itself, so forcing Light on a dark menu bar (or Dark on a light one)
also changes the text colour against it. The choice is saved as `"appearance": "auto" | "light" | "dark"`
in the config file below.

## Requirements

- macOS, with Claude Code signed in with a Claude subscription (`claude` → `/login`).
  API-key, Bedrock and gateway logins have no plan limits to show.
- Rust (`brew install rust`).

## Run

```sh
make run        # = cargo run --release
```

Every fetch is logged to stderr (`[13:05:47] fetch: ok`). Run `make` to list all targets.

## Install as an app (no Dock icon, survives reboots)

```sh
make install    # builds the .app, quits a running copy, replaces /Applications/claude-meter.app, launches it
```

`make install` deletes the old bundle before copying the new one. Writing a rebuilt binary over the
old one in place can make macOS reject it, because it caches code signatures. `INSTALL_DIR=...`
installs somewhere else.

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

## Development

| Command | What it does |
|---|---|
| `make verify` | `cargo fmt --check`, clippy (`-D warnings`), tests, release build: the pre-merge gate |
| `make security` | `cargo audit` (RustSec), Trivy (dependency CVEs, secrets, misconfig), Gitleaks (full git history) |
| `make security-full` | `security` plus a CycloneDX SBOM in `target/security/sbom.cdx.json` |

Trivy and Gitleaks run as pinned Docker containers, so you need Docker running.
`cargo audit` runs natively: `cargo install cargo-audit --locked`.

### Releasing

Versions come from `Cargo.toml`, and tags are `vX.Y.Z`. Nothing is committed straight to `main`:

```sh
make release-pr BUMP=patch    # or minor / major / 1.2.3: release/vX.Y.Z branch off origin/main, bump, verify, push, open PR
# merge the PR, then:
git switch main && git pull
make tag                      # tags main as vX.Y.Z and pushes the tag
```

`release-pr` uses `gh`. If your active `gh` account can't reach the repo, pass `GH="env GH_TOKEN=$(gh auth token --user <account>) gh"`.

## Uninstall

```sh
make uninstall   # quit and remove the .app, keep the config
make purge       # also delete ~/Library/Application Support/claude-meter/ (asks first)
```
