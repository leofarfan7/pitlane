# Migrating from the Python runner

**Drain and switch the whole machine together.** The two runners use different locks and nesting protocols. Changing a shared symlink can leave a running owner on one lock and start new work on the other. Do not alias lock files, copy nesting variables or run one wrapper inside the other to bridge the queues.

## Inventory and prepare

One coordinator owns the freeze, the shared installation and the decision to reopen. Each project owner approves and stages changes to their own entry points, including older worktrees. Keep the inventory private. Record the following for each consumer.

| Entry point | Check before switching |
| --- | --- |
| Shell, Make, npm, editor, agent and scheduled jobs | Trace aliases, absolute paths, shared symlinks, cached commands, local copies and missing-tool fallbacks. Include pre/post hooks and recursive launches. |
| Python | Find direct imports, virtual environments, long-lived interpreters and scripts that call the old runner by path. Replace imports with a single outer CLI invocation. |
| pytest | Cover both direct and module launches. Use one [controller hook](integration.md#direct-pytest-launches) or outer wrapper. Keep workers out of admission and preserve worker limits. |
| CI and bypasses | Keep isolated CI unchanged. Treat self-hosted jobs sharing this machine as consumers. Check inherited CI flags and disable local unwrapped fallbacks. |

- [ ] Keep the prior executable, Python environment, link targets, project revisions, settings and worker caps recoverable. Stage the verified Rust executable at a separate versioned path. Keep the old path intact.
- [ ] Establish a way to stop **all** new launches. Pause schedulers, agents and automated retries and get acknowledgement from every terminal owner. Disable direct and fallback routes that could bypass the freeze. If any launcher cannot be accounted for or stopped, defer the switch.
- [ ] For managed launchers, use a shared admission setting with three possible states (`closed`, `legacy`, `rust`). Each launcher checks that its pinned runner matches the open setting before executing. Reject missing, closed, unknown or mismatched settings and missing executables. Never retry unwrapped. A check alone cannot stop a process already past it. Quiesce launchers before draining. An unmodified script or direct binary can ignore this setting.

## Switch and verify

1. Close admission and pause all launch sources. Have owners check their job lists, stopped jobs, queued work, foreground suites, workers and surviving descendants. Let admitted jobs finish or have their owners cancel them and confirm exit. Inspect the old runner separately. Check Rust `pitlane status --json` for each lane and state directory. Require no owner and no waiters. An idle snapshot cannot prove a drain. Never remove lock files.
2. While closed, have every project owner switch their pinned command and hooks. Disable old paths in active configurations. Confirm all owners have finished before opening even for probes.
3. Restart persistent agents and interpreters. In each fresh terminal and execution environment check `type -a pitlane` where supported, `command -v pitlane`, the resolved link target, `pitlane --version` and `pitlane doctor`. Confirm the intended executable, user, private local state directory and lane agree. Investigate PATH warnings even if doctor exits zero.
4. Keep normal jobs paused. Allow only coordinated synthetic probes on the chosen runner with one shared temporary state directory. In three disposable projects hold a foreground job, queue a second and cancel it, then verify the third waits until release and runs once. Check worker flags, failure status and [nested calls](cli.md#nested-runs). Verify a stale launcher refuses to start. Restore the agreed state configuration and recheck resolution.
5. Reopen for the chosen runner only after all owners confirm. Watch the first handoff. Keep the previous installation available for rollback and keep stale launchers disabled.

## Rollback

On overlap, unexpected bypass, wrong executable or state, self-wait, changed worker limits or failed cancellation, close admission immediately. Repeat the full drain across both runners. Restore the saved project revisions, Python imports, environment, links and caps together. Restart sessions and verify the saved paths and versions. Repeat the three-project probes with the old runner and confirm Rust launchers stay disabled before resuming. If verification fails, stay closed.

## Rehearsal evidence

Run `make check` or `make build && python3 tests/migration.py -v`. The [fixture](../tests/migration.py) uses the local release binary and a synthetic Python runner with its own advisory lock and inherited descriptor. The original Python implementation is outside this repository. These results establish the split-lock risk and exercise the procedure. They do not certify any installed runner or deploy an admission control mechanism.

| Probe | Observed result |
| --- | --- |
| Python owner, Rust contender and reverse | The contender printed its marker while the owner was still holding its turn. |
| Opposite runner nesting a call back to the busy runner | In both directions the inner call waited. Terminating the group ended the blocked invocation without printing the command marker. |
| Three disposable Git repositories, Python → Rust → Python | Closed and stale launchers refused work. In each phase the cancelled waiter produced no marker. The third job drained after the owner exited with the original `-n 2` arguments. The same Python file was reused on rollback. |

The rehearsal checks argument forwarding with a probe. For real pytest and xdist coverage run [the recipe suite](integration.md#recipes). Share only generic outcomes, platform and version. Keep command lines, paths, project identities and raw logs private.
