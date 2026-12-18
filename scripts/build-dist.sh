#!/bin/sh
# Test, build, package and check one distribution target. Used by CI and the
# release workflow so both run the same steps.
#
# Usage: scripts/build-dist.sh <rust-target> [out-dir]
#
# Tests and smoke checks run when this machine can execute the target: natively,
# or under Rosetta for x86_64 macOS on Apple Silicon. Otherwise the target is
# only built and packaged, and a notice says so.
set -eu

target=${1:?usage: scripts/build-dist.sh <rust-target> [out-dir]}
out=${2:-dist}
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
stem=$(scripts/package.sh --stem "$target")

case $target in
    aarch64-*) want=arm64 ;;
    x86_64-*) want=x86_64 ;;
esac
case $(uname -m) in
    arm64 | aarch64) have=arm64 ;;
    *) have=$(uname -m) ;;
esac

runner=
if [ "$want" = "$have" ]; then
    runnable=yes
    execution=native
elif [ "$(uname -s)" = Darwin ] && [ "$want" = x86_64 ] && arch -x86_64 /usr/bin/true 2>/dev/null; then
    runnable=yes
    runner="arch -x86_64"
    execution=rosetta
else
    runnable=no
    execution=none
fi

if [ "$runnable" = yes ]; then
    cargo test --locked --target "$target"
else
    if [ "${CI:-}" = true ]; then
        echo "::error::this runner cannot smoke-test $target" >&2
        exit 1
    fi
    echo "::notice::$target is built and packaged only; this runner cannot execute it"
fi

cargo build --locked --release --target "$target"
scripts/check-binary.sh "$target"
scripts/package.sh "$target" "$out"

if [ "$runnable" = yes ]; then
    $runner sh scripts/smoke-package.sh "$out/$stem.tar.gz" "$version"
    $runner sh scripts/test-install.sh "$out" "v$version"
fi
echo "build-dist: $stem tested=$runnable execution=$execution"
