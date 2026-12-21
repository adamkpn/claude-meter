# claude-meter

Claude Code plan usage in the macOS menu bar: the same numbers as `/usage` in Claude Code.

```
✳ 35% (2h13m)  72% (week · 20 Dec 09:00)
  │    │        │         └ when the weekly limit resets (day, month and time)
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
- Refresh now
- **Settings**: Refresh interval, Appearance, Start at Login
- the running version and git commit (`Version 0.1.0 (abc1234)`, also printed by `claude-meter --version`), and Quit

Hovering the menu bar item shows the same numbers as plain text.

**Settings → Appearance** picks the colour palette: Automatic (follows the menu bar, the default), Light or Dark.
macOS draws the menu bar background itself, so forcing Light on a dark menu bar (or Dark on a light one)
also changes the text colour against it. The choice is saved as `"appearance": "auto" | "light" | "dark"`
in the config file below.

**Settings → Start at Login** writes a LaunchAgent, `~/Library/LaunchAgents/io.github.adamkpn.claude-meter.plist`,
that opens claude-meter when you log in. Unticking it deletes the file. Neither starts nor quits the copy
that's running now. macOS lists it under *System Settings → General → Login Items → Allow in the Background*.
If `brew services start claude-meter` already starts it at login, the item shows
"Start at Login (via brew services)" and is greyed out, so you don't get two copies.

## Requirements

- macOS 12 or later, with Claude Code signed in with a Claude subscription (`claude` → `/login`).
  API-key, Bedrock and gateway logins have no plan limits to show.
- To build from source: Rust (`brew install rust`).

## Install with Homebrew

The formula and the cask both install the same universal (Apple Silicon and Intel) `Claude Meter.app`
from the GitHub release. Pick one:

```sh
brew install adamkpn/tap/claude-meter          # formula: app inside Homebrew's prefix
brew services start claude-meter               # start it now and at every login

brew install --cask adamkpn/tap/claude-meter   # cask: app in /Applications
```

- **Formula:** no Gatekeeper prompt. Start it at login from **Settings → Start at Login**, or with
  `brew services start claude-meter`, which also restarts it if it crashes (Quit from its menu keeps it
  quit until the next login). Use one or the other. `brew upgrade` then
  `brew services restart claude-meter` runs the new version.
- **Cask:** the app is in `/Applications` and Spotlight. It is not notarized, so the first time
  you open it after an install or upgrade, macOS may block it: click **Open Anyway** in
  *System Settings → Privacy & Security*. `brew uninstall --cask --zap claude-meter` also removes the config.

Install only one of them. To switch, uninstall the other first (see Uninstall).

## Run from source

```sh
make run        # = cargo run --release
```

Every fetch is logged to stderr (`[13:05:47] fetch: ok`). Run `make` to list all targets.

## Install from source as an app (no Dock icon, survives reboots)

```sh
make install    # builds the .app, quits a running copy, replaces "/Applications/Claude Meter.app", launches it
```

`make install` deletes the old bundle before copying the new one. Writing a rebuilt binary over the
old one in place can make macOS reject it, because it caches code signatures. `INSTALL_DIR=...`
installs somewhere else.

To start it at login, tick **Settings → Start at Login** in its menu.

## Desktop widget (local only)

An optional macOS widget (small and medium) shows the session and weekly numbers on the desktop or in
Notification Center. It is **not** part of the Homebrew release: you build it yourself, signed with your own
Apple Development certificate, and it runs on that Mac only.

```sh
make widget-install    # builds widget/ with Xcode, installs ~/Applications/Claude Meter Widget.app, opens it once
```

Then right-click the desktop → **Edit Widgets** → search "Claude" → add **Claude usage**.

- **Needs:** full Xcode (not only the Command Line Tools), `brew install xcodegen`, and an Apple Development
  certificate (sign in under Xcode → Settings → Accounts). The team ID is read from the certificate.
- **How it gets data:** widgets are sandboxed and can't read the Keychain, so the menu bar app writes
  `~/Library/Application Support/claude-meter/usage.json` (percentages and reset times only) after every
  fetch, and the widget reads that one folder. **Claude Meter must be running** and updated to a version that writes it.
- **Freshness:** macOS decides when a widget reloads (the widget asks for every 5 minutes), so it can trail the menu bar
  by a few minutes. It shows "⚠ not updating" when the data is over 15 minutes old.
- **Remove:** delete `~/Applications/Claude Meter Widget.app`.

## Refresh interval

The default is **2 minutes**. Change it from the menu (**Settings → Refresh interval** → 15s / 30s / 1m / 2m / 5m), or edit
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

Versions come from `Cargo.toml`, and tags are `vX.Y.Z`. Nothing is committed straight to `main`.

One command does the whole release and waits for each stage before starting the next:

```sh
make release BUMP=minor       # or patch / major / 1.2.3; YES=1 skips the confirmation
```

| Stage | What it does | Waits for |
|---|---|---|
| 1. Release PR | `release/vX.Y.Z` off `origin/main`, bumps `Cargo.toml`, `make verify`, pushes, opens the PR | `make verify` |
| 2. PR checks | | every check on the PR to pass (stops on the first failure) |
| 3. Merge | merges the PR into `main` (merge commit) and deletes the branch | GitHub to report it merged |
| 4. Tag | `git pull` on `main`, then `make tag` | the tag push |
| 5. Release workflow | | the `Release` run for the tag: build, security, publish, tap |
| 6. Verify | release has its 4 files, the tap's formula and cask name the new version, the tarball downloads anonymously, `brew update` sees it | the tap commit (up to 2 min) |

Before stage 1 it checks that your `gh` account can push to the repo and that the version is newer than
`main`'s. If stage 1 fails before anything is pushed, it undoes the bump and puts you back on your branch.
After that, a failure stops with the next command to run. For example, if the merge needs a review, merge by
hand, then run `git switch main && git pull && make tag && make release-watch`. `make release-watch` re-runs
stages 5-6 for the version on `origin/main`, or `WATCH=X.Y.Z`.

The same steps by hand:

```sh
make release-pr BUMP=patch    # or minor / major / 1.2.3: release/vX.Y.Z branch off origin/main, bump, verify, push, open PR
# merge the PR, then:
git switch main && git pull
make tag                      # tags main as vX.Y.Z and pushes the tag
```

Pushing the tag starts `.github/workflows/release.yml`. It runs `make verify`, `make dist` (a universal
build with the Rust toolchain pinned in the Makefile) and `make security`, publishes the GitHub release,
and copies the rendered `Formula/claude-meter.rb` and `Casks/claude-meter.rb` (templates in
`packaging/homebrew/`) into [adamkpn/homebrew-tap](https://github.com/adamkpn/homebrew-tap). The tap step needs
the repo secret `HOMEBREW_TAP_DEPLOY_KEY`: the private half of a deploy key with write access to the
tap repo only. Without it, the tap step fails after the release is published.

The app icon is `packaging/AppIcon.icns`, drawn by `packaging/make-icon.swift`. After editing the script,
run `make icon` (needs the Xcode command line tools) and commit the new `.icns`.

`make dist` builds the same release files locally in `target/dist/` (`make toolchain` installs the pinned
toolchain first).

`release`, `release-watch` and `release-pr` use `gh`. If your active `gh` account can't reach the repo, pass `GH="env GH_TOKEN=$(gh auth token --user <account>) gh"`.

## Uninstall

```sh
brew services stop claude-meter && brew uninstall claude-meter   # formula: stop the login service first
brew uninstall --cask --zap claude-meter                         # cask, its config and login item
make uninstall   # from source: quit and remove the .app and its login item, keep the config
make purge       # also delete ~/Library/Application Support/claude-meter/ (asks first)
```

With the formula, untick **Settings → Start at Login** before uninstalling; otherwise delete
`~/Library/LaunchAgents/io.github.adamkpn.claude-meter.plist` yourself.
