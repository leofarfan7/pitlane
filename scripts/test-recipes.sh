#!/bin/sh
# Check the integration guide's recipes in disposable projects: Make, npm
# scripts, pytest and Cargo, each through the guide's fallback helper.
#
# Usage: scripts/test-recipes.sh [pitlane-binary]
#
# Uses a temporary state directory, a temporary PATH entry and projects in a
# temporary directory. Signals only processes it started. Needs make, npm,
# python3 with pytest and cargo; it does not install anything.
# shellcheck disable=SC2016 # quoted scripts expand later, in make or sh -c
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
bin_src=${1:-$repo/target/release/pitlane}
[ -x "$bin_src" ] || { echo "test-recipes: build $bin_src first" >&2; exit 1; }
for tool in make npm python3 cargo; do
    command -v "$tool" >/dev/null 2>&1 || { echo "test-recipes: needs $tool" >&2; exit 1; }
done
python3 -m pytest --version >/dev/null 2>&1 || { echo "test-recipes: needs pytest" >&2; exit 1; }

top=$(mktemp -d)
trap 'rm -rf "$top"' EXIT
root="$top/recipes"
mkdir -p "$root/bin" "$root/state"
# The helper exactly as docs/integration.md shows it.
helper_src=$root/with-pitlane
awk '/^```sh$/ && !done { inblk = 1; next } inblk && /^```$/ { inblk = 0; done = 1; next } inblk' \
    "$repo/docs/integration.md" >"$helper_src"
grep -q 'exec pitlane run' "$helper_src" || { echo "test-recipes: helper not found in the guide" >&2; exit 1; }
chmod +x "$helper_src"
chmod 700 "$root/state"
cp "$bin_src" "$root/bin/pitlane"
export PITLANE_STATE_DIR="$root/state"
export PATH="$root/bin:$PATH"
unset CI PITLANE_HELD_LANES PITLANE_LANE_FD
export npm_config_offline=true npm_config_cache="$root/npm-cache" CARGO_NET_OFFLINE=true
log=$root/log
: >"$log"
fail() { echo "test-recipes: FAIL: $*" >&2; exit 1; }

# A heavy step: records start and end around a short sleep.
mk_work() {
    cat >"$1/work.sh" <<'EOF'
#!/bin/sh
echo "start $1" >>"$LOG"
if [ "$1" = holder ]; then
    attempts=0
    while [ ! -f "$LOG.release" ]; do
        attempts=$((attempts + 1))
        [ "$attempts" -lt 300 ] || exit 1
        sleep 0.05
    done
else
    sleep 1
fi
echo "end $1" >>"$LOG"
EOF
    chmod +x "$1/work.sh"
}
export LOG="$log"

# Make project
make_dir="$root/make proj"
mkdir -p "$make_dir/scripts"
cp "$helper_src" "$make_dir/scripts/with-pitlane"
mk_work "$make_dir"
printf 'test:\n\tscripts/with-pitlane ./work.sh make\n\ncheck:\n\tscripts/with-pitlane $(MAKE) test\n\nfailing:\n\tscripts/with-pitlane sh -c "exit 3"\n' >"$make_dir/Makefile"

# Node package scripts
node_dir="$root/node-proj"
mkdir -p "$node_dir/scripts"
cp "$helper_src" "$node_dir/scripts/with-pitlane"
mk_work "$node_dir"
cat >"$node_dir/package.json" <<'EOF'
{ "name": "disposable", "private": true,
  "scripts": { "test": "scripts/with-pitlane ./work.sh node", "fail": "scripts/with-pitlane node -e \"process.exit(4)\"" } }
EOF

# pytest project
py_dir="$root/py-proj"
mkdir -p "$py_dir/scripts"
cp "$helper_src" "$py_dir/scripts/with-pitlane"
cat >"$py_dir/test_work.py" <<'EOF'
import os, time
def test_work():
    with open(os.environ["LOG"], "a") as f: f.write("start pytest\n")
    time.sleep(1)
    with open(os.environ["LOG"], "a") as f: f.write("end pytest\n")
EOF
cat >"$py_dir/test_fail.py.off" <<'EOF'
def test_fail():
    assert False
EOF

# Cargo project
cargo_dir="$root/cargo-proj"
mkdir -p "$cargo_dir/src" "$cargo_dir/scripts"
cp "$helper_src" "$cargo_dir/scripts/with-pitlane"
printf '[package]\nname = "disposable"\nversion = "0.0.0"\nedition = "2021"\n' >"$cargo_dir/Cargo.toml"
cat >"$cargo_dir/src/lib.rs" <<'EOF'
#[test]
fn work() {
    use std::io::Write;
    let log = std::env::var("LOG").unwrap();
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    writeln!(f, "start cargo").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    writeln!(f, "end cargo").unwrap();
}
EOF
(cd "$cargo_dir" && cargo test -q >/dev/null 2>&1) || fail "cargo prebuild"
: >"$log"

echo "== 1. concurrent invocations from four projects serialize"
(cd "$make_dir" && make -s test) 2>"$root/e1" &
p1=$!
(cd "$node_dir" && npm test --silent) 2>"$root/e2" &
p2=$!
(cd "$py_dir" && scripts/with-pitlane python3 -m pytest -q -p no:cacheprovider test_work.py >/dev/null) 2>"$root/e3" &
p3=$!
(cd "$cargo_dir" && scripts/with-pitlane cargo test -q >/dev/null) 2>"$root/e4" &
p4=$!
for p in $p1 $p2 $p3 $p4; do wait "$p" || fail "a concurrent run failed"; done
cat "$log"
awk '/^start/ { if (open) bad = 1; open = 1 } /^end/ { open = 0 } END { exit bad }' "$log" || fail "overlap"
[ "$(grep -c '^start' "$log")" -eq 4 ] || fail "not all four ran"
grep -h waiting "$root"/e* | head -3

echo "== 2. SIGTERM to a waiter (background jobs ignore SIGINT): it exits, its command never runs, the queue continues"
: >"$log"
(cd "$make_dir" && scripts/with-pitlane ./work.sh holder) 2>/dev/null &
holder=$!
wait_for_line() {
    i=0
    until grep -q "$1" "$2" 2>/dev/null; do
        i=$((i + 1))
        [ "$i" -le 100 ] || fail "timeout waiting for $1"
        sleep 0.05
    done
}
wait_for_line 'start holder' "$log"
(cd "$node_dir" && exec scripts/with-pitlane ./work.sh cancelled) 2>"$root/waiter" &
waiter=$!
wait_for_line waiting "$root/waiter"
(cd "$py_dir" && exec scripts/with-pitlane sh -c 'echo "start after" >>"$LOG"; echo "end after" >>"$LOG"') 2>"$root/after" &
after=$!
wait_for_line waiting "$root/after"
kill -TERM "$waiter"
set +e; wait "$waiter"; wcode=$?; set -e
[ "$wcode" -eq 143 ] || fail "unexpected waiter status $wcode"
touch "$log.release"
wait "$holder"; wait "$after"
cat "$log"
grep -q cancelled "$log" && fail "cancelled waiter ran"
grep -q 'start after' "$log" || fail "queue stalled"
echo "waiter exit status $wcode"

echo "== 3. failures keep their exit status"
set +e
(cd "$make_dir" && make -s failing 2>/dev/null); m=$?
(cd "$node_dir" && npm run --silent fail 2>/dev/null); n=$?
cp "$py_dir/test_fail.py.off" "$py_dir/test_fail.py"
(cd "$py_dir" && scripts/with-pitlane python3 -m pytest -q -p no:cacheprovider test_fail.py >/dev/null 2>&1); p=$?
rm "$py_dir/test_fail.py"
set -e
echo "make $m (recipe exit 3 -> make 2), npm $n, pytest $p"
if [ "$m" -ne 2 ] || [ "$n" -ne 4 ] || [ "$p" -ne 1 ]; then fail "exit status changed"; fi

echo "== 4. nested wrapped commands do not wait for themselves"
: >"$log"
(cd "$make_dir" && make -s check) &
nested=$!
i=0
while kill -0 "$nested" 2>/dev/null; do
    i=$((i + 1)); [ "$i" -le 100 ] || { kill "$nested"; fail "nested run deadlocked"; }
    sleep 0.1
done
wait "$nested"
cat "$log"

echo "== 5. CI bypass and missing installation run directly"
out=$(cd "$make_dir" && CI=1 scripts/with-pitlane sh -c 'echo "${PITLANE_LANE_FD:-direct}"')
[ "$out" = direct ] || fail "CI did not bypass"
out=$(cd "$make_dir" && PATH="$root/empty" scripts/with-pitlane /bin/sh -c 'echo "${PITLANE_LANE_FD:-direct}"')
[ "$out" = direct ] || fail "missing pitlane did not fall back"
out=$(cd "$make_dir" && scripts/with-pitlane sh -c 'echo "${PITLANE_LANE_FD:-direct}"')
[ "$out" != direct ] || fail "pitlane not used"
echo "CI bypass ok, fallback ok, wrapped ok"
echo "test-recipes: ok"
