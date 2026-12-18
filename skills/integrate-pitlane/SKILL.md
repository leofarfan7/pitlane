---
name: integrate-pitlane
description: Add Pitlane to a project's heavy test and build commands so they take turns with other worktrees and agents on the same machine.
---

Follow the official [integration guide](../../docs/integration.md). Do not invent new conventions.

1. Read the project's instructions (README, AGENTS.md, CLAUDE.md, contributing docs). Inventory the real heavy entry points: Make targets, package scripts, test scripts, task runners and the commands documented for people and agents. Note which are run directly and which run in CI.
2. Verify the intended binary by absolute path with doctor and check PATH for collisions. If absent, document direct fallback. Never install or replace a binary as part of this change.
3. Wrap each heavy foreground command once, at its outermost entry point, through a small fallback helper that runs the command directly when Pitlane is missing or `CI` is set. Keep command names, flags, environment, terminal behavior and exit codes unchanged. Never wrap inside recursive scripts or per recipe line. Trace recursive builds and npm hooks. Preserve worker caps and never retry a failed command outside the lane.
4. Leave quick checks, dev servers, watch modes and interactive tools unwrapped. Keep CI behavior unchanged unless the user asks otherwise. Use the default lane unless the user asks for named lanes.
5. For direct pytest CLI use the guide's root conftest controller hook when appropriate. Otherwise wrap the controller once in the helper. Preserve the active virtual environment and skip xdist workers. Check descriptor forwarding in nested launchers.
6. Update developer docs and agent instructions with the guide's "Instructions for agents" section, adapted to the project's commands.
7. Verify with disposable fixtures sharing private temporary PITLANE_STATE_DIR from two separate directories: the second waits and starts after the first; `pitlane status` shows the owner and waiter; Ctrl-C on a waiter exits without running its command; failures keep their exit status; `CI=1` bypasses Pitlane; nested wrapped commands do not wait for themselves. Report exactly what ran and what was not verified. Test missing PATH fallback and document how to revert the helper, hook and entry points.

Never kill processes you did not start, delete files in the Pitlane state directory, or replace an installed `pitlane`.
