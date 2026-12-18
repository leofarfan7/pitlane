#!/bin/sh
# Check a built release binary's architecture, Linux linkage and minimum macOS
# version, without running it. Run on the build machine's native tools.
#
# Usage: scripts/check-binary.sh <rust-target>
set -eu

target=${1:?usage: scripts/check-binary.sh <rust-target>}
cd "$(dirname "$0")/.."
bin=target/$target/release/pitlane

fail() {
    echo "check-binary: $*" >&2
    exit 1
}
[ -f "$bin" ] || fail "missing $bin"

case $target in
    *-apple-darwin)
        case $target in
            aarch64-*) arch=arm64 min=11.0 ;;
            x86_64-*) arch=x86_64 min=10.12 ;;
        esac
        archs=$(lipo -archs "$bin")
        [ "$archs" = "$arch" ] || fail "architecture is '$archs', expected $arch"
        # Newer deployment targets record LC_BUILD_VERSION (minos), older
        # ones LC_VERSION_MIN_MACOSX (version).
        commands=$(otool -l "$bin")
        minos=$(printf '%s\n' "$commands" | awk '
            /LC_BUILD_VERSION|LC_VERSION_MIN_MACOSX/ { found = 1 }
            found && ($1 == "minos" || $1 == "version") { print $2; exit }
        ')
        [ "$minos" = "$min" ] || fail "minimum macOS is '$minos', expected $min"
        echo "check-binary: $target is $archs and needs macOS $minos or later"
        ;;
    *-linux-musl)
        case $target in
            aarch64-*) machine=AArch64 ;;
            x86_64-*) machine='Advanced Micro Devices X86-64' ;;
        esac
        header=$(readelf -h "$bin")
        printf '%s\n' "$header" | grep -q "Machine: *$machine\$" || fail "$bin is not $machine"
        programs=$(readelf -l "$bin")
        if printf '%s\n' "$programs" | grep -q 'Requesting program interpreter'; then
            fail "$bin is dynamically linked"
        fi
        dynamic=$(readelf -d "$bin")
        case $dynamic in *"(NEEDED)"*) fail "$bin needs shared libraries" ;; esac
        echo "check-binary: $target is $machine and statically linked"
        ;;
    *) fail "unsupported target: $target" ;;
esac
