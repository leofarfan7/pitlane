#!/bin/sh
# Install, upgrade or uninstall the Pitlane CLI from GitHub Releases.
#
# Usage: sh install.sh [--version <tag>] [--dir <dir>] [--force]
#        sh install.sh --uninstall [--dir <dir>] [--force]
#
# Downloads the archive for this OS and architecture, checks it against the
# release's SHA256SUMS and installs pitlane into ~/.local/bin by default.
# It never replaces a file it did not install unless --force is given.
set -eu

repo=leofarfan7/pitlane
version=${PITLANE_VERSION:-}
dir=${PITLANE_INSTALL_DIR:-}
from=
force=0
uninstall=0

usage() {
    cat <<'EOF'
Usage: install.sh [options]

Options:
  --version <tag>   Install this release, such as v0.1.0 (default: the latest)
  --dir <dir>       Install into this directory (default: ~/.local/bin)
  --from <source>   Read archives from this directory or HTTPS URL instead of
                    GitHub Releases; requires --version
  --force           Replace or remove a pitlane this installer did not install
  --uninstall       Remove the pitlane this installer installed
  -h, --help        Show this help

Environment: PITLANE_VERSION and PITLANE_INSTALL_DIR set the defaults for
--version and --dir.
EOF
}

say() { echo "pitlane-install: $*" >&2; }
die() {
    say "$*"
    exit 1
}

while [ $# -gt 0 ]; do
    case $1 in
        --version) [ $# -ge 2 ] || die "--version needs a value"; version=$2; shift 2 ;;
        --version=*) version=${1#*=}; shift ;;
        --dir) [ $# -ge 2 ] || die "--dir needs a value"; dir=$2; shift 2 ;;
        --dir=*) dir=${1#*=}; shift ;;
        --from) [ $# -ge 2 ] || die "--from needs a value"; from=$2; shift 2 ;;
        --from=*) from=${1#*=}; shift ;;
        --force) force=1; shift ;;
        --uninstall) uninstall=1; shift ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

[ -n "${HOME:-}" ] || die "HOME is not set"
[ -n "$dir" ] || dir=$HOME/.local/bin
case $dir in
    /*) ;;
    *) dir=$(pwd)/$dir ;;
esac
dest=$dir/pitlane
receipt_dir=$HOME/.local/share/pitlane
receipt=$receipt_dir/install-receipt

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sum=$(sha256sum <"$1") || return 1
    elif command -v shasum >/dev/null 2>&1; then
        sum=$(shasum -a 256 <"$1") || return 1
    else
        die "need sha256sum or shasum to verify downloads"
    fi
    printf '%s\n' "${sum%% *}"
}

receipt_field() {
    [ -f "$receipt" ] || return 0
    sed -n "s/^$1=//p" "$receipt" | head -n 1
}

# True when $dest is the regular file this installer last wrote there.
installed_by_us() {
    if [ ! -f "$dest" ] || [ -L "$dest" ]; then return 1; fi
    [ "$(receipt_field path)" = "$dest" ] || return 1
    current=$(sha256 "$dest") || return 1
    [ "$current" = "$(receipt_field sha256)" ]
}

[ ! -L "$dest" ] || die "refusing symlink at $dest"
[ ! -e "$dest" ] || [ -f "$dest" ] || die "expected a regular file at $dest"
[ ! -L "$receipt" ] || die "refusing symlink at $receipt"
[ ! -e "$receipt" ] || [ -f "$receipt" ] || die "invalid receipt at $receipt"

if [ "$uninstall" -eq 1 ]; then
    if [ ! -e "$dest" ] && [ ! -L "$dest" ]; then
        say "nothing to remove at $dest"
    elif installed_by_us || [ "$force" -eq 1 ]; then
        rm -f "$dest"
        say "removed $dest"
    else
        die "$dest was not installed by this installer or has changed; rerun with --force to remove it"
    fi
    if [ "$(receipt_field path)" = "$dest" ]; then
        rm -f "$receipt"
    fi
    say "lane state in ~/.local/state/pitlane was left in place; remove it when no pitlane run is active"
    exit 0
fi

case $(uname -s) in
    Darwin) os=darwin ;;
    Linux) os=linux ;;
    *) die "unsupported OS: $(uname -s)" ;;
esac
case $(uname -m) in
    arm64 | aarch64) arch=arm64 ;;
    x86_64 | amd64) arch=amd64 ;;
    *) die "unsupported architecture: $(uname -m)" ;;
esac

fetch() {
    # fetch <name> <output>
    case $base in
        https://*)
            curl -q --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$2" "$base/$1" ||
                die "could not download $base/$1; check the version and that this platform is supported"
            ;;
        *)
            [ -f "$base/$1" ] || die "$base has no $1; check the version and that this platform is supported"
            cp "$base/$1" "$2"
            ;;
    esac
}

if [ -n "$from" ]; then
    [ -n "$version" ] || die "--from requires --version"
    case $from in
        https://* | /*) base=${from%/} ;;
        *://*) die "--from accepts a directory or an https:// URL" ;;
        *) base=$(pwd)/${from%/} ;;
    esac
else
    command -v curl >/dev/null 2>&1 || die "curl is required to download releases"
    if [ -z "$version" ]; then
        latest=$(curl -q --proto '=https' --tlsv1.2 -fsSLI -o /dev/null -w '%{url_effective}' \
            "https://github.com/$repo/releases/latest") || die "could not find the latest release"
        version=${latest##*/tag/}
        [ "$version" != "$latest" ] || die "no published release found"
        case $version in *-*) die "latest release is not stable; specify --version" ;; esac
    fi
fi
case $version in
    v[0-9]*) ;;
    [0-9]*) version=v$version ;;
    *) die "invalid version: $version" ;;
esac
case $version in *[!0-9A-Za-z.-]*) die "invalid version: $version" ;; esac
printf '%s\n' "$version" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$' ||
    die "invalid version: $version"
stem=pitlane-${version#v}-$os-$arch
archive=$stem.tar.gz
if [ -z "$from" ]; then
    base=https://github.com/$repo/releases/download/$version
fi

if [ -e "$dest" ] || [ -L "$dest" ]; then
    if ! installed_by_us && [ "$force" -eq 0 ]; then
        die "$dest exists and was not installed by this installer. Move it aside, choose another --dir, or rerun with --force to replace it"
    fi
fi

work=$(mktemp -d)
stage=
records=
cleanup() {
    rm -rf "$work"
    if [ -n "$stage" ]; then rm -rf "$stage"; fi
    if [ -n "$records" ]; then rm -rf "$records"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

say "downloading $archive $version"
fetch "$archive" "$work/$archive"
fetch SHA256SUMS "$work/SHA256SUMS"

expected=$(awk -v f="$archive" '$2 == f || $2 == "*" f { print $1; if (++n > 1) exit 1 }' "$work/SHA256SUMS") ||
    die "ambiguous checksum entries for $archive"
[ -n "$expected" ] || die "SHA256SUMS has no entry for $archive"
actual=$(sha256 "$work/$archive")
[ "$actual" = "$expected" ] || die "checksum mismatch for $archive: expected $expected, got $actual"

new=$work/pitlane
tar -xOzf "$work/$archive" "$stem/pitlane" >"$new" &&
    [ -s "$new" ] || die "$archive does not contain $stem/pitlane"
chmod 0755 "$new"
reported=$("$new" --version) || die "the downloaded pitlane does not run on this machine"
[ "$reported" = "pitlane ${version#v}" ] ||
    die "the downloaded binary reports '$reported', expected 'pitlane ${version#v}'"

mkdir -p "$dir" "$receipt_dir"
stage=$(mktemp -d "$dir/.pitlane-install.XXXXXXXX")
records=$(mktemp -d "$receipt_dir/.receipt.XXXXXXXX")
cp "$new" "$stage/pitlane"
chmod 0755 "$stage/pitlane"
digest=$(sha256 "$stage/pitlane")
printf 'path=%s\nsha256=%s\nversion=%s\n' "$dest" "$digest" "$version" >"$records/new"
# Keep the previous executable until all receipt writes have succeeded.
if [ -f "$receipt" ]; then cp "$receipt" "$records/old"; fi
mv -f "$records/new" "$receipt"
if ! mv -f "$stage/pitlane" "$dest"; then
    if [ -f "$records/old" ]; then mv -f "$records/old" "$receipt"; else rm -f "$receipt"; fi
    die "could not install $dest"
fi

say "installed pitlane ${version#v} to $dest"
case ":${PATH:-}:" in
    *":$dir:"*)
        found=$(command -v pitlane 2>/dev/null || true)
        if [ -n "$found" ] && [ "$found" != "$dest" ]; then
            say "warning: your shell finds $found first on PATH"
        fi
        ;;
    *)
        say "$dir is not on PATH. Add this line to your shell profile:"
        say "  export PATH=\"$dir:\$PATH\""
        ;;
esac
say "run 'pitlane doctor' to check the installation"
