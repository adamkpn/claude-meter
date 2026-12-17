#!/usr/bin/env bash
# Versioning helper behind `make release-pr` and `make tag`.
#
#   release.sh pr [patch|minor|major|X.Y.Z]
#       Branch release/vX.Y.Z off origin/main, bump Cargo.toml (+ Cargo.lock),
#       run `make verify`, push the branch and open a PR. Nothing touches main.
#   release.sh tag
#       On an up-to-date main, tag the version in Cargo.toml as vX.Y.Z and push the tag.
#   release.sh release [patch|minor|major|X.Y.Z]
#       End to end, waiting for each stage: pr → PR checks → merge → tag →
#       Release workflow → verify the GitHub release and the Homebrew tap.
#       YES=1 skips the confirmation prompt.
#   release.sh watch
#       Stages 5-6 only, for the version in Cargo.toml (resume after a manual merge/tag).
#
# GH overrides the GitHub CLI (e.g. GH="env GH_TOKEN=... gh").
set -euo pipefail
cd "$(dirname "$0")/.."

GH=${GH:-gh}
SEMVER='^[0-9]+\.[0-9]+\.[0-9]+$'

die() { echo "❌ $*" >&2; exit 1; }
stage() { printf '\n\033[1m▶ %s\033[0m\n' "$*"; }
# First `version = "..."` line is the [package] version.
cargo_version() { sed -n 's/^version = "\(.*\)"/\1/p' | head -1; }
require_clean() { [ -z "$(git status --porcelain)" ] || die "working tree is dirty: commit or stash first"; }
tag_exists() { git rev-parse -q --verify "refs/tags/$1" >/dev/null; }

next_version() {
    local cur=$1 bump=$2 major minor patch
    IFS=. read -r major minor patch <<<"$cur"
    case $bump in
        major) echo "$((major + 1)).0.0" ;;
        minor) echo "$major.$((minor + 1)).0" ;;
        patch) echo "$major.$minor.$((patch + 1))" ;;
        *) echo "$bump" ;;
    esac
}

cmd_pr() {
    local bump=${1:-patch} cur new branch
    require_clean
    git fetch -q --tags origin main
    cur=$(git show origin/main:Cargo.toml | cargo_version)
    [[ $cur =~ $SEMVER ]] || die "cannot read the version from origin/main:Cargo.toml"
    new=$(next_version "$cur" "$bump")
    [[ $new =~ $SEMVER ]] || die "BUMP must be patch, minor, major or X.Y.Z (got '$bump')"
    [ "$new" != "$cur" ] || die "$new is already the version on main"
    ! tag_exists "v$new" || die "tag v$new already exists"
    branch="release/v$new"
    ! git rev-parse -q --verify "refs/heads/$branch" >/dev/null || die "branch $branch already exists"

    echo "→ claude-meter $cur → $new on $branch"
    git switch -q -c "$branch" --no-track origin/main
    sed -i '' -E "1,/^version = \".*\"/ s/^version = \".*\"/version = \"$new\"/" Cargo.toml
    [ "$(cargo_version <Cargo.toml)" = "$new" ] || die "failed to bump Cargo.toml"
    cargo check -q # refreshes claude-meter's entry in Cargo.lock
    make verify
    git commit -q -am "Release v$new"
    git push -u origin "$branch"
    $GH pr create --base main --head "$branch" --title "Release v$new" \
        --body "Bumps claude-meter $cur → $new. After merging, run \`make tag\` on main."
    [ -n "${IN_RELEASE:-}" ] ||
        echo "✅ PR opened for v$new. After it merges: git switch main && git pull && make tag"
}

cmd_tag() {
    local v
    require_clean
    [ "$(git branch --show-current)" = main ] || die "tags are cut from main: git switch main && git pull"
    git fetch -q --tags origin main
    [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || die "local main differs from origin/main: git pull first"
    v=$(cargo_version <Cargo.toml)
    [[ $v =~ $SEMVER ]] || die "cannot read the version from Cargo.toml"
    ! tag_exists "v$v" || die "v$v is already tagged: run make release-pr BUMP=... first"
    git tag -a "v$v" -m "claude-meter v$v"
    git push origin "v$v"
    echo "✅ tagged and pushed v$v"
}

# owner/name from the origin URL (https, ssh, or an ssh host alias such as git@github-me:o/r.git).
repo_slug() { git remote get-url origin | sed -E 's#\.git$##; s#^.*[:/]([^/:]+/[^/]+)$#\1#'; }

# wait_for DESCRIPTION TIMEOUT_SECS CMD...: retry CMD every 5 s until it succeeds.
wait_for() {
    local what=$1 timeout=$2 waited=0
    shift 2
    printf '  waiting for %s ' "$what"
    until "$@" >/dev/null 2>&1; do
        [ "$waited" -lt "$timeout" ] || { echo; die "timed out after ${timeout}s waiting for $what"; }
        printf '.'
        sleep 5
        waited=$((waited + 5))
    done
    echo " ✓"
}

pr_has_checks() { [ "$($GH pr checks "$1" --repo "$REPO" --json name --jq length 2>/dev/null || echo 0)" -gt 0 ]; }
pr_merged() { [ "$($GH pr view "$1" --repo "$REPO" --json state --jq .state)" = MERGED ]; }
release_run_id() {
    $GH run list --repo "$REPO" --workflow release.yml --event push --branch "$1" \
        --json databaseId --jq '.[0].databaseId // empty'
}
has_release_run() { [ -n "$(release_run_id "$1")" ]; }
tap_file_has() { # TAP_PATH VERSION
    grep -q "$2" <<<"$($GH api "repos/$TAP/contents/$1" --jq .content | base64 --decode)"
}
tap_has() { tap_file_has Formula/claude-meter.rb "v$1/" && tap_file_has Casks/claude-meter.rb "version \"$1\""; }

# Stages 5-6: wait for the tag's Release workflow, then check what users get.
cmd_watch() {
    local v=${1:-$(cargo_version <Cargo.toml)} run assets url code
    [[ $v =~ $SEMVER ]] || die "cannot read the version from Cargo.toml"

    stage "5/6 Release workflow for v$v"
    wait_for "the Release run of v$v to start" 180 has_release_run "v$v"
    run=$(release_run_id "v$v")
    echo "  https://github.com/$REPO/actions/runs/$run"
    $GH run watch "$run" --repo "$REPO" --interval 15 --exit-status ||
        die "Release workflow failed: $GH run view $run --repo $REPO --log-failed (re-run: $GH run rerun $run --repo $REPO --failed)"

    stage "6/6 GitHub release and Homebrew tap"
    assets=$($GH release view "v$v" --repo "$REPO" --json assets --jq '.assets | length')
    [ "$assets" -ge 4 ] || die "release v$v has $assets assets, expected 4 (tarball, zip, 2 sha256)"
    echo "  release v$v: $assets assets ✓"
    wait_for "Formula + Cask for $v in $TAP" 120 tap_has "$v"
    url="https://github.com/$REPO/releases/download/v$v/claude-meter-$v-macos-universal.tar.gz"
    code=$(curl -sIL -o /dev/null -w '%{http_code}' "$url")
    [ "$code" = 200 ] ||
        die "Homebrew can't download the release (HTTP $code): is $REPO public? $url"
    echo "  anonymous download: HTTP 200 ✓"
    if command -v brew >/dev/null; then
        HOMEBREW_NO_ENV_HINTS=1 brew update --quiet >/dev/null
        grep -q "stable $v" <<<"$(brew info --formula "$TAP_NAME/claude-meter" 2>/dev/null | head -1)" ||
            die "brew update did not pick up claude-meter $v from $TAP_NAME"
        echo "  brew sees claude-meter $v ✓"
    fi
    echo
    echo "✅ claude-meter v$v is released: https://github.com/$REPO/releases/tag/v$v"
    echo "   install:  brew install $TAP_NAME/claude-meter    (or --cask)"
    echo "   upgrade:  brew upgrade claude-meter               (or --cask)"
}

cmd_release() {
    local bump=${1:-patch} cur new branch open pr
    require_clean
    $GH api "repos/$REPO" --jq .full_name >/dev/null 2>&1 ||
        die "gh cannot access $REPO: pass GH=\"env GH_TOKEN=\$(gh auth token --user <account>) gh\""
    git fetch -q --tags origin main
    cur=$(git show origin/main:Cargo.toml | cargo_version)
    new=$(next_version "$cur" "$bump")
    [[ $new =~ $SEMVER ]] || die "BUMP must be patch, minor, major or X.Y.Z (got '$bump')"
    branch="release/v$new"
    open=$($GH pr list --repo "$REPO" --state open --json headRefName \
        --jq '[.[] | select(.headRefName | startswith("release/"))] | map(.headRefName) | join(" ")')
    [ -z "$open" ] || die "a release PR is already open ($open): merge or close it first"
    [ "$($GH api "repos/$REPO" --jq .private)" = false ] ||
        echo "⚠️  $REPO is private: the release will publish, but brew can't download it (stage 6 fails)."

    cat <<EOF
Release claude-meter $cur → $new, end to end:
  1. open PR $branch (bump + make verify)
  2. wait for the PR's checks
  3. merge the PR into main
  4. tag v$new on main and push it
  5. wait for the Release workflow (build, security, publish, tap)
  6. verify the GitHub release, the $TAP formula + cask, and the download
EOF
    if [ -z "${YES:-}" ]; then
        printf 'Proceed? [y/N] '
        { read -r ans </dev/tty; } 2>/dev/null || die "no terminal to confirm on: pass YES=1"
        [ "$ans" = y ] || die "aborted"
    fi

    stage "1/6 Release PR"
    IN_RELEASE=1 cmd_pr "$new"
    pr=$($GH pr view "$branch" --repo "$REPO" --json url --jq .url)
    echo "  $pr"

    stage "2/6 PR checks"
    wait_for "checks to start on $branch" 180 pr_has_checks "$branch"
    $GH pr checks "$branch" --repo "$REPO" --watch --fail-fast --interval 15 ||
        die "PR checks failed: $pr"

    stage "3/6 Merge"
    $GH pr merge "$branch" --repo "$REPO" --merge --delete-branch ||
        die "could not merge $pr (review required?). Merge it, then: git switch main && git pull && make tag && make release-watch"
    wait_for "the PR to be merged" 120 pr_merged "$branch"

    stage "4/6 Tag"
    git switch -q main
    git pull -q --ff-only origin main
    git branch -q -d "$branch" 2>/dev/null || true
    [ "$(cargo_version <Cargo.toml)" = "$new" ] || die "main's Cargo.toml is not at $new after the merge"
    cmd_tag

    cmd_watch "$new"
}

REPO=$(repo_slug)
TAP="${REPO%%/*}/homebrew-tap"
TAP_NAME="${REPO%%/*}/tap"

case ${1:-} in
    pr) cmd_pr "${2:-patch}" ;;
    tag) cmd_tag ;;
    release) cmd_release "${2:-patch}" ;;
    watch) cmd_watch ;;
    *) die "usage: $0 pr [patch|minor|major|X.Y.Z] | tag | release [patch|minor|major|X.Y.Z] | watch" ;;
esac
