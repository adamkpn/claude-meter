class ClaudeMeter < Formula
  desc "Claude Code plan usage in the menu bar"
  homepage "https://github.com/adamkpn/claude-meter"
  # Generated from packaging/homebrew/ in claude-meter by `make dist`;
  # the release workflow copies it into the tap. Edit it there, not here.
  url "https://github.com/adamkpn/claude-meter/releases/download/v@VERSION@/claude-meter-@VERSION@-macos-universal.tar.gz"
  sha256 "@TAR_SHA256@"

  livecheck do
    url :stable
    strategy :github_latest
  end

  depends_on macos: :monterey

  def install
    prefix.install "Claude Meter.app"
    bin.install_symlink prefix/"Claude Meter.app/Contents/MacOS/claude-meter"
  end

  # Restarted only if it crashes, so Quit from its menu stays quit until next login.
  service do
    run [opt_prefix/"Claude Meter.app/Contents/MacOS/claude-meter"]
    keep_alive successful_exit: false
    process_type :interactive
  end

  def caveats
    <<~EOS
      Open it:
        open "#{opt_prefix}/Claude Meter.app"
      then tick Settings > Start at Login in its menu, or instead start it now
      and at every login with:
        brew services start claude-meter

      Before `brew uninstall claude-meter`, untick Start at Login, or run
      `brew services stop claude-meter`.

      It shows the plan usage of your Claude Code login, so sign in to
      Claude Code (`claude`, then /login) with a Claude subscription first.

      The claude-meter cask (`brew install --cask adamkpn/tap/claude-meter`)
      installs the same app into /Applications. Install one or the other.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/claude-meter --version")
  end
end
