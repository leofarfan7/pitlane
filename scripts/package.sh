#!/bin/sh
# Package a built release binary as dist/<stem>.tar.gz.
#
# Usage: scripts/package.sh <rust-target> [out-dir]
#        scripts/package.sh --stem <rust-target>
#
# Expects target/<rust-target>/release/pitlane to exist. The archive holds one
# directory named after the stem, with the binary and the documents users need.
set -eu

stem_only=0
if [ "${1:-}" = --stem ]; then
    stem_only=1
    shift
fi
target=${1:?usage: scripts/package.sh <rust-target> [out-dir]}
out=${2:-dist}

case $target in
    aarch64-apple-darwin) stem=pitlane-darwin-arm64 ;;
    x86_64-apple-darwin) stem=pitlane-darwin-amd64 ;;
    aarch64-unknown-linux-musl) stem=pitlane-linux-arm64 ;;
    x86_64-unknown-linux-musl) stem=pitlane-linux-amd64 ;;
    *)
        echo "package: unsupported target: $target" >&2
        exit 2
        ;;
esac
if [ "$stem_only" -eq 1 ]; then
    echo "$stem"
    exit 0
fi

binary=target/$target/release/pitlane
if [ ! -x "$binary" ]; then
    echo "package: missing $binary; build it first" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir "$work/$stem"
cp "$binary" "$work/$stem/pitlane"
chmod 0755 "$work/$stem/pitlane"
for doc in README.md CHANGELOG.md LICENSE LICENSE-APACHE LICENSE-MIT; do
    if [ -f "$doc" ]; then
        cp "$doc" "$work/$stem/$doc"
        chmod 0644 "$work/$stem/$doc"
    fi
done

mkdir -p "$out"
# COPYFILE_DISABLE keeps macOS tar from adding AppleDouble files.
COPYFILE_DISABLE=1 tar -C "$work" -czf "$out/$stem.tar.gz" "$stem"
echo "$out/$stem.tar.gz"
