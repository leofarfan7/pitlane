---
name: github-project-workflow
description: Prepare a Pitlane issue branch, worktree and pull request.
---

Read [the contributor workflow](../../CONTRIBUTING.md) and the issue, including its dependencies. Check status, worktrees, remote and divergence before branching from current origin/main. Keep one issue per branch unless the maintainer groups issues. Use a separate worktree and a branch such as fix-27-cancel-waiter.

Run make check and make test-race, inspect the diff and commit with a conventional subject. Push and open a PR only on explicit request. Link completed issues with closing keywords, list validation evidence and flag compatibility changes. Never merge automatically. Follow [post-merge instructions](../post-merge-release/SKILL.md) after manual squash.
