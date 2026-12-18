#!/bin/sh
# Check a packaged archive from scripts/package.sh without installing it.
#
# Usage: scripts/smoke-package.sh <archive> <version>
#
# Runs the packaged binary against a temporary state directory only.
set -eu

archive=${1:?usage: scripts/smoke-package.sh <archive> <version>}
version=${2:?usage: scripts/smoke-package.sh <archive> <version>}

fail() {
    echo "smoke: $*" >&2
    exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

stem=$(basename "$archive" .tar.gz)
tar -xzf "$archive" -C "$work"

entries=$(tar -tzf "$archive" | sed 's,/*$,,' | sort -u)
for entry in $entries; do
    case $entry in
        "$stem" | "$stem"/*) ;;
        *) fail "unexpected archive entry: $entry" ;;
    esac
done

bin=$work/$stem/pitlane
if [ ! -f "$bin" ] || [ ! -x "$bin" ]; then fail "missing executable $stem/pitlane"; fi
[ -f "$work/$stem/README.md" ] || fail "missing README.md"

got=$("$bin" --version)
[ "$got" = "pitlane $version" ] || fail "version: expected 'pitlane $version', got '$got'"
"$bin" --help >/dev/null || fail "--help failed"

if [ "$(uname -s)" = Linux ] && command -v readelf >/dev/null 2>&1; then
    if readelf -l "$bin" | grep -q 'Requesting program interpreter'; then
        fail "Linux binary is dynamically linked"
    fi
fi

state=$work/state
mkdir -m 0700 "$state"
export PITLANE_STATE_DIR="$state"

set +e
"$bin" run --label smoke -- sh -c 'exit 3'
code=$?
set -e
[ "$code" -eq 3 ] || fail "run: expected exit 3, got $code"

# shellcheck disable=SC2016 # expanded by the inner shell
out=$("$bin" -- sh -c 'printf "%s|%s" "$1" "$2"' sh 'a b' '')
[ "$out" = 'a b|' ] || fail "arguments changed: '$out'"

json=$("$bin" status --json)
case $json in
    *'"running":null'*'"waiting":[]'*) ;;
    *) fail "status after release: $json" ;;
esac

PATH="$work/$stem:/usr/bin:/bin" "$bin" doctor >"$work/doctor.txt" 2>&1 ||
    fail "doctor reported a problem: $(cat "$work/doctor.txt")"

echo "smoke: $stem ok"
