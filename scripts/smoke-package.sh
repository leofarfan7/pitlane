#!/bin/sh
# Check a packaged archive from scripts/package.sh without installing it.
#
# Usage: scripts/smoke-package.sh <archive> <version>
#
# Runs the packaged binary against a temporary state directory only, and only
# signals processes that it started.
# shellcheck disable=SC2016 # the sh -c scripts expand in the inner shell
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
umask 022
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
for doc in README.md CHANGELOG.md LICENSE; do
    [ -s "$work/$stem/$doc" ] || fail "missing $doc"
done
[ -n "$(find "$bin" -type f -perm 0755)" ] || fail "expected executable mode 0755"

got=$("$bin" --version)
[ "$got" = "pitlane $version" ] || fail "version: expected 'pitlane $version', got '$got'"
"$bin" --help >/dev/null || fail "--help failed"

state=$work/state
mkdir -m 0700 "$state"
export PITLANE_STATE_DIR="$state"

set +e
"$bin" run --label smoke -- sh -c 'exit 3'
code=$?
set -e
[ "$code" -eq 3 ] || fail "run: expected exit 3, got $code"

out=$("$bin" -- sh -c 'printf "%s|%s" "$1" "$2"' sh 'a b' '')
[ "$out" = 'a b|' ] || fail "arguments changed: '$out'"

# Contention: while a run holds the lane, --no-wait exits 75 without starting
# its command, and a blocking run starts after the holder finishes.
gate=$work/gate
"$bin" run --label holder -- sh -c '
    touch "$1/held"
    n=0
    while [ ! -e "$1/gate" ]; do
        n=$((n + 1))
        [ "$n" -lt 600 ] || exit 1
        sleep 0.05
    done
' sh "$work" &
holder=$!
tries=0
while [ ! -e "$work/held" ]; do
    tries=$((tries + 1))
    [ "$tries" -le 200 ] || { kill "$holder"; fail "holder never started"; }
    sleep 0.05
done
set +e
"$bin" run --no-wait -- touch "$work/overlap" 2>"$work/busy.txt"
code=$?
set -e
[ "$code" -eq 75 ] || { kill "$holder"; fail "--no-wait while busy: expected 75, got $code"; }
[ ! -e "$work/overlap" ] || { kill "$holder"; fail "--no-wait started its command"; }
"$bin" run --timeout 20s -- sh -c '[ -e "$1" ] && touch "$1.after"' sh "$gate" 2>/dev/null &
waiter=$!
tries=0
until "$bin" status --json | grep -q '"position":1'; do
    tries=$((tries + 1))
    [ "$tries" -le 200 ] || fail "waiter did not register"
    sleep 0.05
done
[ ! -e "$gate.after" ] || fail "waiter ran while the lane was held"
touch "$gate"
wait "$holder" || fail "holder failed"
wait "$waiter" || fail "waiter did not run after the handoff"
[ -e "$gate.after" ] || fail "waiter did not run after the handoff"

json=$("$bin" status --json)
case $json in
    *'"running":null'*'"waiting":[]'*) ;;
    *) fail "status after release: $json" ;;
esac

PATH="$work/$stem:/usr/bin:/bin" "$bin" doctor >"$work/doctor.txt" 2>&1 ||
    fail "doctor reported a problem: $(cat "$work/doctor.txt")"

echo "smoke: $stem ok"
