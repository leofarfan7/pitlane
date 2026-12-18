#!/bin/sh
# Print the CHANGELOG.md section for a version, without its heading.
#
# Usage: scripts/release-notes.sh <version|Unreleased>
#
# Exits 1 when the section is missing or empty.
set -eu

section=${1:?usage: scripts/release-notes.sh <version|Unreleased>}
cd "$(dirname "$0")/.."

notes=$(awk -v want="## $section" '
    $0 == want { found = 1; next }
    found && /^## / { exit }
    found { print }
' CHANGELOG.md | sed -e '/./,$!d')

if [ -z "$notes" ]; then
    echo "release-notes: CHANGELOG.md has no '## $section' section with entries" >&2
    exit 1
fi
printf '%s\n' "$notes"
