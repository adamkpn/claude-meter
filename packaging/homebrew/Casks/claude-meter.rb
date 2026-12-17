cask "claude-meter" do
  # Generated from packaging/homebrew/ in claude-meter by `make dist`;
  # the release workflow copies it into the tap. Edit it there, not here.
  version "@VERSION@"
  sha256 "@ZIP_SHA256@"

  url "https://github.com/adamkpn/claude-meter/releases/download/v#{version}/claude-meter-#{version}-macos-app.zip"
  name "Claude Meter"
  desc "Claude Code plan usage in the menu bar"
  homepage "https://github.com/adamkpn/claude-meter"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :monterey

  app "Claude Meter.app"

  uninstall quit: "io.github.adamkpn.claude-meter"

  # The Start at Login agent survives upgrades; zap removes it.
  zap trash: [
    "~/Library/Application Support/claude-meter",
    "~/Library/LaunchAgents/io.github.adamkpn.claude-meter.plist",
  ]

  caveats <<~EOS
    claude-meter is not notarized. If macOS says it cannot be opened or that
    Apple could not verify it, click "Open Anyway" in
    System Settings > Privacy & Security (again after each upgrade).

    To start it at login, tick Settings > Start at Login in its menu.

    The claude-meter formula (`brew install adamkpn/tap/claude-meter`) installs
    the same app into Homebrew's prefix with no Gatekeeper prompt.
    Install one or the other.
  EOS
end
