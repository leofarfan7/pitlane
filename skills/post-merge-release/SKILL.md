---
name: post-merge-release
description: Verify a merged Pitlane PR, clean local branches and prepare approved releases.
---

Default to cleanup only. Verify the merged PR, exact head SHA and merge commit on origin/main. Stop on mismatches or dirty task worktrees. Fast-forward the primary checkout only when clean and on main. Remove only authorized task worktrees and matching local branches. Never delete remote branches.

For a requested release follow docs/maintaining.md. Confirm the version, exact main commit and release notes before publication. Verify assets and immutable release state. Never reuse or move a published tag.
