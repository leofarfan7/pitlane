---
name: post-merge-release
description: Verify a merged Pitlane PR, clean local branches and prepare approved releases.
---

Default to cleanup only. Verify the merged PR, exact head SHA and merge commit on origin/main. Stop on mismatches or dirty task worktrees. Fast-forward the primary checkout only when clean and on main. Remove only authorized task worktrees and matching local branches. Never delete remote branches.

For a requested release follow docs/maintaining.md and its release workflow section. Run a dry run first and confirm the version, exact main commit and release notes digest with the maintainer before dispatching with publish. Leave the draft for the maintainer to publish. Verify assets and immutable release state. Never reuse or move a published tag.

Check both release tag rules, the main-only environment and immutability before dispatch. Compare the draft target and notes with the approval. Verify the manifest, checksums and provenance of every downloaded asset against the approved SHA. Stop on partial drafts or existing tags and follow the recovery procedure. A tap change needs a separate reviewed PR based on published hashes.
