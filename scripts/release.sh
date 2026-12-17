#!/usr/bin/env bash
# Versioning helper behind `make release-pr` and `make tag`.
#
#   release.sh pr [patch|minor|major|X.Y.Z]
#       Branch release/vX.Y.Z off origin/main, bump Cargo.toml (+ Cargo.lock),
#       run `make verify`, push the branch and open a PR. Nothing touches main.
#   release.sh tag
#       On an up-to-date main, tag the version in Cargo.toml as vX.Y.Z and push the tag.
#
# GH overrides the GitHub CLI (e.g. GH="env GH_TOKEN=... gh").
set -euo pipefail
cd "$(dirname "$0")/.."

GH=${GH:-gh}
SEMVER='^[0-9]+\.[0-9]+\.[0-9]+$'

die() { echo "❌ $*" >&2; exit 1; }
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

case ${1:-} in
    pr) cmd_pr "${2:-patch}" ;;
    tag) cmd_tag ;;
    *) die "usage: $0 pr [patch|minor|major|X.Y.Z] | tag" ;;
esac
