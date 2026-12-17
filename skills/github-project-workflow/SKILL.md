---
name: github-project-workflow
description: Prepare a Pitlane issue branch, worktree and pull request.
---

Check the remote, existing issues, status and worktrees. Use one issue and a short-lived branch such as fix-27-cancel-waiter. Start from updated origin/main or local main during bootstrap. Place worktrees outside the primary checkout. Run make check, inspect the diff and commit with a conventional subject. Push and open a PR only on explicit request. Link the issue with a closing keyword, list validation evidence and flag compatibility changes. Never merge automatically.
