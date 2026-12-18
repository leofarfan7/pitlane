#!/bin/sh
# Exercise install.sh against a local archive, in a temporary HOME only.
#
# Usage: scripts/test-install.sh <dist-dir> <version> [installer]
#
# <dist-dir> holds the archive for this machine from scripts/package.sh. The
# test writes its own SHA256SUMS next to a copy of it and never touches the
# real HOME, PATH entries or an installed pitlane. Paths contain spaces on
# purpose.
set -eu

dist=${1:?usage: scripts/test-install.sh <dist-dir> <version>}
version=${2:?usage: scripts/test-install.sh <dist-dir> <version>}
installer=${3:-$(cd "$(dirname "$0")/.." && pwd)/install.sh}

case $(uname -s) in
    Darwin) os=darwin ;;
    Linux) os=linux ;;
esac
case $(uname -m) in
    arm64 | aarch64) arch=arm64 ;;
    x86_64 | amd64) arch=amd64 ;;
esac
archive=pitlane-${version#v}-$os-$arch.tar.gz

top=$(mktemp -d)
trap 'rm -rf "$top"' EXIT
work="$top/with space"
mkdir "$work"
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

release="$work/release dir"
mkdir "$release" "$work/home"
cp "$dist/$archive" "$release/"
good_sums() {
    printf '%s  %s\n' "$(sha256 "$release/$archive")" "$archive" >"$release/SHA256SUMS"
}
good_sums

bin="$work/home/my bin"
installer_in() {
    # installer_in <dir> [options...]
    target_dir=$1
    shift
    HOME="$work/home" sh "$installer" --from "$release" --version "$version" --dir "$target_dir" "$@" \
        2>"$work/log"
}
log() { cat "$work/log"; }
receipt="$work/home/.local/share/pitlane/install-receipt"

# Fresh install into a directory that does not exist yet.
installer_in "$bin" || fail "fresh install failed: $(log)"
[ -x "$bin/pitlane" ] || fail "binary not installed"
[ "$("$bin/pitlane" --version)" = "pitlane ${version#v}" ] || fail "installed version differs"
grep -q 'is not on PATH' "$work/log" || fail "no PATH guidance: $(log)"
grep -qx "path=$bin/pitlane" "$receipt" || fail "receipt missing path"

# Running it again is an idempotent upgrade.
installer_in "$bin" || fail "reinstall failed: $(log)"
installed=$(sha256 "$bin/pitlane")

cat "$release/SHA256SUMS" >"$work/row"
cat "$work/row" >>"$release/SHA256SUMS"
if installer_in "$bin"; then fail "accepted duplicate checksums"; fi
grep -q 'ambiguous' "$work/log" || fail "unclear duplicate error: $(log)"
good_sums

if installer_in "$bin" --version 'v1/../../other'; then fail "accepted malformed tag"; fi
grep -q 'invalid version' "$work/log" || fail "did not validate version before lookup"

# Install a distinct fixture version, then upgrade to the real archive.
old=pitlane-0.0.1-$os-$arch
mkdir "$work/$old"
printf '#!/bin/sh\necho "pitlane 0.0.1"\n' >"$work/$old/pitlane"
tar -czf "$release/$old.tar.gz" -C "$work" "$old"
printf '%s  %s\n' "$(sha256 "$release/$old.tar.gz")" "$old.tar.gz" >>"$release/SHA256SUMS"
installer_in "$bin" --version 0.0.1 || fail "rollback failed: $(log)"
[ "$("$bin/pitlane" --version)" = "pitlane 0.0.1" ] || fail "rollback version"
installer_in "$bin" || fail "upgrade failed: $(log)"
[ "$(sha256 "$bin/pitlane")" = "$installed" ] || fail "upgrade digest"

# A broken receipt must not leave the old executable replaced on error.
mv "$receipt" "$work/saved-receipt"
mkdir "$receipt"
if installer_in "$bin" --version 0.0.1 --force; then fail "accepted receipt directory"; fi
[ "$(sha256 "$bin/pitlane")" = "$installed" ] || fail "receipt error changed the executable"
rmdir "$receipt"
mv "$work/saved-receipt" "$receipt"

# A bad digest installs nothing and keeps the previous binary.
printf '%s  %s\n' 0000000000000000000000000000000000000000000000000000000000000000 "$archive" \
    >"$release/SHA256SUMS"
if installer_in "$bin"; then fail "installed despite a checksum mismatch"; fi
grep -q 'checksum mismatch' "$work/log" || fail "unclear checksum error: $(log)"
[ "$(sha256 "$bin/pitlane")" = "$installed" ] || fail "previous binary changed after a bad digest"
good_sums

# An interrupted download fails verification the same way.
cp "$release/$archive" "$work/full.tar.gz"
head -c 1000 "$work/full.tar.gz" >"$release/$archive"
if installer_in "$bin"; then fail "installed a truncated archive"; fi
grep -q 'checksum mismatch' "$work/log" || fail "unclear truncation error: $(log)"
[ "$(sha256 "$bin/pitlane")" = "$installed" ] || fail "previous binary changed after truncation"
cp "$work/full.tar.gz" "$release/$archive"

# A missing asset is reported, and nothing changes.
mv "$release/$archive" "$work/moved.tar.gz"
if installer_in "$bin"; then fail "succeeded without an archive"; fi
grep -q 'check the version' "$work/log" || fail "unclear missing-asset error: $(log)"
mv "$work/moved.tar.gz" "$release/$archive"

# A binary reporting another version installs nothing.
other="$work/other bin"
if HOME="$work/home" sh "$installer" --from "$release" --version v9.9.9 --dir "$other" 2>"$work/log"; then
    fail "installed with a version that has no archive"
fi
cp "$release/$archive" "$release/pitlane-9.9.9-$os-$arch.tar.gz"
printf '%s  %s\n' "$(sha256 "$release/$archive")" "pitlane-9.9.9-$os-$arch.tar.gz" >>"$release/SHA256SUMS"
if HOME="$work/home" sh "$installer" --from "$release" --version v9.9.9 --dir "$other" 2>"$work/log"; then
    fail "installed a binary reporting another version"
fi
grep -q 'does not contain\|reports' "$work/log" || fail "unclear version error: $(log)"
[ ! -e "$other/pitlane" ] || fail "binary installed despite a version mismatch"
good_sums

# A changed file is no longer ours: refuse to replace or remove it.
printf '#!/bin/sh\necho other\n' >"$bin/pitlane"
if installer_in "$bin"; then fail "replaced a file it did not install"; fi
grep -q 'was not installed by this installer' "$work/log" || fail "unclear refusal: $(log)"
[ "$("$bin/pitlane")" = other ] || fail "foreign file was modified"
if HOME="$work/home" sh "$installer" --uninstall --dir "$bin" 2>"$work/log"; then
    fail "uninstall removed a file it did not install"
fi
[ -f "$bin/pitlane" ] || fail "foreign file was removed"

# A symlink at the destination is refused too.
linked="$work/linked bin"
mkdir "$linked"
ln -s "$bin/pitlane" "$linked/pitlane"
if installer_in "$linked"; then fail "replaced a symlink"; fi
[ -L "$linked/pitlane" ] || fail "symlink was replaced"
if installer_in "$linked" --force; then fail "forced install followed a symlink"; fi
if HOME="$work/home" sh "$installer" --uninstall --force --dir "$linked" 2>"$work/log"; then
    fail "forced uninstall removed a symlink"
fi

# Simulate GitHub's latest redirect and an interrupted HTTPS transfer.
mkdir "$work/tools"
cat >"$work/tools/curl" <<'EOF'
#!/bin/sh
case "$*" in
    */releases/latest) printf 'https://github.com/leofarfan7/pitlane/releases/tag/v1.2.3' ;;
    */releases/download/v1.2.3/pitlane-1.2.3-*.tar.gz) echo interrupted >&2; exit 18 ;;
    *) exit 2 ;;
esac
EOF
chmod +x "$work/tools/curl"
if PATH="$work/tools:$PATH" HOME="$work/home" PITLANE_VERSION='' sh "$installer" 2>"$work/log"; then
    fail "installed despite interrupted transfer"
fi
grep -q interrupted "$work/log" || fail "latest stable URL not requested"
[ ! -e "$work/home/.local/bin/pitlane" ] || fail "partial download installed"

# --force replaces the foreign file.
installer_in "$bin" --force || fail "forced install failed: $(log)"
[ "$("$bin/pitlane" --version)" = "pitlane ${version#v}" ] || fail "forced install has wrong version"

# Uninstall removes our file and the receipt.
HOME="$work/home" sh "$installer" --uninstall --dir "$bin" 2>"$work/log" || fail "uninstall failed: $(log)"
[ ! -e "$bin/pitlane" ] || fail "uninstall left the binary"
[ ! -e "$receipt" ] || fail "uninstall left the receipt"

echo "test-install: ok"
