#!/usr/bin/env bash
# Runs an installed larktools against the examples and checks that it behaves as expected.
#
#   smoke.sh VERSION COMMAND [ARGS...]
#
# COMMAND [ARGS...] is how to start larktools: a binary from an archive, the one a wheel installed,
# or `node …/bin/larktools.js` from the npm package. Used by the `smoke` job of release.yml on
# Linux, macOS (Apple Silicon, Intel) and Windows (Git Bash), and by `./build.sh smoke` locally.
#
# Checks: the version; for `number` and `align-tables`, `--diff` and `--check` write nothing, apply
# gives examples/expected/, a rerun changes nothing; a usage error exits 3; on Windows a quoted glob
# is expanded by larktools, elsewhere it is a file name (the shell expands there).
set -euo pipefail

version=$1
shift
lt=("$@")
repo=$(cd "$(dirname "$0")/../.." && pwd)
examples="$repo/examples"
docs=(docs/01-intro.md docs/02-usage.md)
failures=0

fail() { echo "FAIL: $*" >&2; failures=$((failures + 1)); }
pass() { echo "ok: $*"; }

# Runs larktools, recording the exit code in $code and the output in $out (stdout and stderr).
run() {
    set +e
    out=$("${lt[@]}" "$@" 2>&1)
    code=$?
    set -e
}

expect_code() { # what expected-code
    if [ "$code" -eq "$2" ]; then pass "$1 (exit $code)"; else fail "$1: exit $code, expected $2"; echo "$out" >&2; fi
}

windows=false
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) windows=true ;; esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R "$examples/.larktools" "$work/"
cd "$work"
fresh_docs() { rm -rf docs && cp -R "$examples/docs" docs; }
same_docs() { # command: compares docs/ with examples/expected/<command>/ (line endings ignored)
    for d in "${docs[@]}"; do
        diff --strip-trailing-cr "$d" "$examples/expected/$1/$(basename "$d")" > /dev/null || return 1
    done
}
unchanged_docs() {
    for d in "${docs[@]}"; do
        diff --strip-trailing-cr "$d" "$examples/docs/$(basename "$d")" > /dev/null || return 1
    done
}

run --version
if [ "$code" -eq 0 ] && [[ "$out" == *"larktools $version"* ]]; then pass "--version: $out"; else fail "--version: exit $code: $out"; fi

for command in number align-tables; do
    fresh_docs
    run --diff "$command" "${docs[@]}"
    expect_code "$command --diff" 0
    [[ "$out" == *"+++"* ]] && pass "$command --diff shows a diff" || fail "$command --diff shows no diff"
    unchanged_docs && pass "$command --diff wrote nothing" || fail "$command --diff changed the documents"
    run --check "$command" "${docs[@]}"
    expect_code "$command --check before" 1
    run --no-bak "$command" "${docs[@]}"
    expect_code "$command apply" 0
    same_docs "$command" && pass "$command gives examples/expected/$command" || fail "$command output differs from examples/expected/$command"
    run --check "$command" "${docs[@]}"
    expect_code "$command --check after apply" 0
done

run no-such-command docs/01-intro.md
expect_code "unknown command" 3

fresh_docs
if $windows; then
    # Windows shells do not expand globs; larktools does (spec §3.3).
    run --no-bak number 'docs/*.md'
    expect_code "number 'docs/*.md' (expanded by larktools)" 0
    same_docs number && pass "glob gave both documents" || fail "glob result differs from examples/expected/number"
    run --check number 'docs\*.md'
    expect_code "number --check 'docs\\*.md'" 0
    run --check number 'nothing/*.md'
    expect_code "glob without a match" 3
else
    # The shell expands; a quoted pattern is a file name.
    run --check number 'docs/*.md'
    expect_code "number 'docs/*.md' is a file name on $(uname -s)" 4
fi

if [ "$failures" -ne 0 ]; then
    echo "$failures check(s) failed" >&2
    exit 1
fi
echo "all checks passed"
