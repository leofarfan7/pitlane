#!/bin/sh
# Exercise install.sh against a local archive, in a temporary HOME only.
#
# Usage: scripts/test-install.sh <dist-dir> <version>
#
# <dist-dir> holds the archive for this machine from scripts/package.sh. The
# test writes its own SHA256SUMS next to a copy of it and never touches the
# real HOME, PATH entries or an installed pitlane.
set -eu

dist=${1:?usage: scripts/test-install.sh <dist-dir> <version>}
version=${2:?usage: scripts/test-install.sh <dist-dir> <version>}
installer=$(cd "$(dirname "$0")/.." && pwd)/install.sh

case $(uname -s) in
    Darwin) os=darwin ;;
    Linux) os=linux ;;
esac
case $(uname -m) in
    arm64 | aarch64) arch=arm64 ;;
    x86_64 | amd64) arch=amd64 ;;
esac
archive=pitlane-$os-$arch.tar.gz

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() {
    echo "test-install: $*" >&2
    exit 1
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    else
        shasum -a 256 "$1" | cut -d ' ' -f 1
    fi
}

mkdir "$work/release" "$work/home"
cp "$dist/$archive" "$work/release/"
(cd "$work/release" && printf '%s  %s\n' "$(sha256 "$archive")" "$archive" >SHA256SUMS)

bin=$work/home/bin
install_cmd() {
    HOME=$work/home sh "$installer" --from "$work/release" --version "$version" --dir "$bin" "$@"
}

# Fresh install into a directory that does not exist yet.
install_cmd 2>"$work/log" || fail "fresh install failed: $(cat "$work/log")"
[ -x "$bin/pitlane" ] || fail "binary not installed"
[ "$("$bin/pitlane" --version)" = "pitlane ${version#v}" ] || fail "installed version differs"
grep -q 'is not on PATH' "$work/log" || fail "no PATH guidance: $(cat "$work/log")"
receipt=$work/home/.local/share/pitlane/install-receipt
grep -qx "path=$bin/pitlane" "$receipt" || fail "receipt missing path"

# Reinstalling over our own install is an upgrade and succeeds.
install_cmd 2>"$work/log" || fail "reinstall failed: $(cat "$work/log")"

# A changed file is no longer ours: refuse, and leave it alone.
printf '#!/bin/sh\necho other\n' >"$bin/pitlane"
if install_cmd 2>"$work/log"; then fail "replaced a file it did not install"; fi
grep -q 'was not installed by this installer' "$work/log" || fail "unclear refusal: $(cat "$work/log")"
[ "$("$bin/pitlane")" = other ] || fail "foreign file was modified"
if HOME=$work/home sh "$installer" --uninstall --dir "$bin" 2>"$work/log"; then
    fail "uninstall removed a file it did not install"
fi
[ -f "$bin/pitlane" ] || fail "foreign file was removed"

# --force replaces it.
install_cmd --force 2>"$work/log" || fail "forced install failed: $(cat "$work/log")"
[ "$("$bin/pitlane" --version)" = "pitlane ${version#v}" ] || fail "forced install has wrong version"

# A checksum mismatch installs nothing.
other=$work/other-bin
printf '%s  %s\n' 0000000000000000000000000000000000000000000000000000000000000000 "$archive" \
    >"$work/release/SHA256SUMS"
if HOME=$work/home sh "$installer" --from "$work/release" --version "$version" --dir "$other" \
    2>"$work/log"; then
    fail "installed despite a checksum mismatch"
fi
grep -q 'checksum mismatch' "$work/log" || fail "unclear checksum error: $(cat "$work/log")"
[ ! -e "$other/pitlane" ] || fail "binary installed despite a checksum mismatch"

# A version that differs from the binary installs nothing.
(cd "$work/release" && printf '%s  %s\n' "$(sha256 "$archive")" "$archive" >SHA256SUMS)
if HOME=$work/home sh "$installer" --from "$work/release" --version v9.9.9 --dir "$other" \
    2>"$work/log"; then
    fail "installed a binary reporting another version"
fi
[ ! -e "$other/pitlane" ] || fail "binary installed despite a version mismatch"

# Uninstall removes our file and the receipt.
HOME=$work/home sh "$installer" --uninstall --dir "$bin" 2>"$work/log" ||
    fail "uninstall failed: $(cat "$work/log")"
[ ! -e "$bin/pitlane" ] || fail "uninstall left the binary"
[ ! -e "$receipt" ] || fail "uninstall left the receipt"

echo "test-install: ok"
