#!/usr/bin/env bash
# Build, install, test and release larktools (RELEASING.md).
#
#   ./build.sh build            tests, clippy, release build
#   ./build.sh install          installs the local build as `larktools` (cargo install --path .)
#   ./build.sh smoke            release build, then the smoke test of the workflow on it
#   ./build.sh dry-run          runs the release workflow on main (builds, signs, smoke-tests on
#                               every OS, publishes nothing) and waits for it
#   ./build.sh release X.Y.Z    sets the version, checks, commits, pushes, tags vX.Y.Z and waits
#                               for the release workflow; needs docs/release-notes/X.Y.Z.md
#   ./build.sh status [X.Y.Z]   which version crates.io, PyPI, npm and GitHub Releases have
#   ./build.sh watch [RUN-ID]   waits for a workflow run (default: the latest release run)
set -euo pipefail

cd "$(dirname "$0")"
repo=verhas/larktools
npm_packages=(@verhas/larktools @verhas/larktools-linux-x64 @verhas/larktools-linux-arm64
    @verhas/larktools-darwin-x64 @verhas/larktools-darwin-arm64 @verhas/larktools-win32-x64)

say() { printf '\n== %s\n' "$*"; }
die() { echo "build.sh: $*" >&2; exit 1; }

current_version() { sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1; }

build() {
    say "tests"
    cargo test --locked
    say "clippy"
    cargo clippy --locked --all-targets -- -D warnings
    say "release build"
    cargo build --locked --release
    ./target/release/larktools --version
}

smoke() {
    cargo build --locked --release
    say "smoke test of target/release/larktools"
    .github/scripts/smoke.sh "$(current_version)" "$PWD/target/release/larktools"
}

# Waits for a run and prints each job's result; fails if the run failed.
watch() {
    local id=${1:-}
    if [ -z "$id" ]; then
        id=$(gh run list -R "$repo" -w release.yml -L 1 --json databaseId --jq '.[0].databaseId')
    fi
    echo "https://github.com/$repo/actions/runs/$id"
    gh run watch "$id" -R "$repo" --interval 30 > /dev/null || true
    gh run view "$id" -R "$repo" --json conclusion,jobs \
        --jq '(.jobs[] | "  \(.conclusion // .status)\t\(.name)"), "run: \(.conclusion)"'
    [ "$(gh run view "$id" -R "$repo" --json conclusion --jq .conclusion)" = success ] \
        || die "the run failed: gh run view $id -R $repo --log-failed"
}

# The run a push started: the newest release run for `ref` created after `since` (UTC ISO time).
run_for() {
    local ref=$1 since=$2 id=""
    for _ in $(seq 30); do
        id=$(gh run list -R "$repo" -w release.yml -L 5 --json databaseId,headBranch,createdAt \
            --jq "[.[] | select(.headBranch == \"$ref\" and .createdAt >= \"$since\")][0].databaseId // empty")
        [ -n "$id" ] && { echo "$id"; return; }
        sleep 5
    done
    die "no release run for $ref appeared"
}

clean_main() {
    [ "$(git rev-parse --abbrev-ref HEAD)" = main ] || die "not on main"
    [ -z "$(git status --porcelain)" ] || die "the working tree has changes; commit or stash them"
    git fetch -q origin main
    [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || die "main differs from origin/main; push or pull first"
}

dry_run() {
    clean_main
    local since
    since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    gh workflow run release.yml -R "$repo" --ref main
    watch "$(run_for main "$since")"
}

release() {
    local version=${1:-}
    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: ./build.sh release X.Y.Z"
    clean_main
    local old
    old=$(current_version)
    [ "$version" != "$old" ] || die "Cargo.toml is at $version already"
    git rev-parse -q --verify "refs/tags/v$version" > /dev/null && die "the tag v$version exists already"
    [ "$(printf '%s\n%s\n' "$old" "$version" | sort -V | tail -1)" = "$version" ] || die "$version is not after $old"
    [ -f "docs/release-notes/$version.md" ] || die "write docs/release-notes/$version.md first"
    git ls-remote --exit-code --tags origin "v$version" > /dev/null 2>&1 && die "the tag v$version is on GitHub already"

    say "version $old → $version"
    sed -i.bak "1,/^version = /s/^version = \".*\"$/version = \"$version\"/" Cargo.toml && rm Cargo.toml.bak
    cargo update --workspace --offline --quiet # Cargo.lock follows the new version, nothing else
    build
    smoke
    say "commit, push, tag"
    git add Cargo.toml Cargo.lock
    git commit -q -m "Release $version" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
    git push -q origin main
    local since
    since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    git tag "v$version"
    git push -q origin "v$version"
    say "release workflow"
    watch "$(run_for "v$version" "$since")"
    status "$version"
}

# Prints one field of a JSON document from a URL, or "?" (Python, so no particular curl is needed).
fetch_json() {
    python3 - "$1" "$2" 2> /dev/null << 'PY' || echo "?"
import json, sys, urllib.request
req = urllib.request.Request(sys.argv[1], headers={"User-Agent": "larktools build.sh"})
print(eval("json.load(urllib.request.urlopen(req, timeout=20))" + sys.argv[2]))
PY
}

status() {
    local want=${1:-$(current_version)}
    say "published versions (want $want)"
    local v
    v=$(fetch_json "https://crates.io/api/v1/crates/larktools" '["crate"]["max_version"]')
    printf '  %-34s %s\n' "crates.io larktools" "$v"
    v=$(fetch_json "https://pypi.org/pypi/larktools/json" '["info"]["version"]')
    printf '  %-34s %s\n' "PyPI larktools" "$v"
    for p in "${npm_packages[@]}"; do
        v=$(npm view --prefer-online "$p" version 2> /dev/null || echo "?")
        printf '  %-34s %s\n' "npm $p" "$v"
    done
    v=$(gh release view "v$want" -R "$repo" --json tagName,assets --jq '"\(.tagName), \(.assets | length) files"' 2> /dev/null || echo "none")
    printf '  %-34s %s\n' "GitHub Release v$want" "$v"
    echo "  (the registries may take a few minutes to show a new version)"
}

case "${1:-}" in
    build) build ;;
    install) cargo install --locked --force --path . ;;
    smoke) smoke ;;
    dry-run) dry_run ;;
    release) release "${2:-}" ;;
    status) status "${2:-}" ;;
    watch) watch "${2:-}" ;;
    *) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"; exit 2 ;;
esac
