#!/bin/bash
# Called on the dispatch commit before building and again before drafting.
set -euo pipefail

fail() { echo "::error::$*" >&2; exit 1; }

[[ $GITHUB_REF == refs/heads/main && $SHA == "$GITHUB_SHA" && $SHA =~ ^[0-9a-f]{40}$ ]] ||
    fail "dispatch from main at the requested full SHA"
[[ $VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || fail "invalid version"
manifest=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
[[ $manifest == "$VERSION" ]] || fail "Cargo.toml version mismatch"

repo="repos/$GITHUB_REPOSITORY"
main=$(gh api "$repo/git/ref/heads/main" --jq .object.sha)
[[ $main == "$SHA" ]] || fail "main moved to $main"
result=$(gh api "$repo/commits/$SHA/check-runs?check_name=ci-required&filter=latest" \
    --jq '[.check_runs[] | select(.app.id == 15368)] | max_by(.id).conclusion')
[[ $result == success ]] || fail "ci-required has not passed"
tag=$(git ls-remote --tags "https://github.com/$GITHUB_REPOSITORY" "refs/tags/v$VERSION")
[[ -z $tag ]] || fail "tag v$VERSION already exists"
releases=$(gh api --paginate "$repo/releases" --jq '.[].tag_name')
if grep -Fxq "v$VERSION" <<<"$releases"; then fail "release already exists"; fi

if [[ $PUBLISH == false ]]; then
    scripts/release-notes.sh "$VERSION" >notes.md 2>/dev/null ||
        scripts/release-notes.sh Unreleased >notes.md
else
    [[ $PUBLISH == true && $VERSION != *-dev* && -s LICENSE ]] || fail "not publishable"
    scripts/release-notes.sh "$VERSION" >notes.md
    digest=$(shasum -a 256 notes.md | cut -d ' ' -f 1)
    [[ $digest == "$NOTES_SHA256" ]] || fail "approved notes digest mismatch"
fi
