# Adding Pitlane to a project

This guide is for developers and coding agents who want a project's heavy commands to take turns with other projects and worktrees on the same machine. The [integrate-pitlane skill](../skills/integrate-pitlane/SKILL.md) gives an agent the same steps.

Pitlane only helps commands that use it. Every project and agent that should take turns has to wrap its heavy commands the same way and use the same lane names.

## Inventory first

Already using the Python runner? Follow the [migration checklist](migration.md) before changing any entry point. The optional helper and per-machine rollback below can bypass coordination on a shared machine.

Trace documented commands, direct invocations, Make prerequisites, recursive scripts, npm pre/post hooks and CI jobs. Record worker caps, arguments and which steps run concurrently. For a multi-step build, move the foreground pipeline into one script and wrap that script once. Leave the inner commands plain. Keep existing caps such as `-n 2` and `--maxWorkers=4`.

## What to wrap

Wrap commands that use most of the machine for minutes at a time:

- Full test suites, especially parallel ones.
- Release builds and large compiles.
- Browser and end-to-end tests.
- Database resets and container-based test environments.

Leave these unwrapped:

- Quick checks such as formatting, linting a few files or type-checking one package.
- Long-running interactive processes: dev servers, `--watch` modes, REPLs and debuggers. They would hold the lane for as long as they run.
- CI jobs. CI runners are not shared with your other worktrees, so keep CI behavior unchanged unless you have a reason. The pattern below skips Pitlane when `CI` is set.

Wrap the whole foreground command once, at the outermost place where people and agents start it. For nested commands, follow the [Python and Node forwarding examples](cli.md#launchers-that-close-descriptors). A launcher that drops the descriptor can cause exit 75.

## Keep familiar commands

People and agents should keep typing the commands they already know. Put Pitlane inside the project's existing entry points, such as Make targets, package scripts or a `scripts/test` file, and give the project a fallback for machines without Pitlane.

Make this helper executable as `scripts/with-pitlane`. First verify [which executable wins](install.md#package-identity). A missing binary or nonempty CI variable runs the command directly. A coordination error or command failure must never trigger a second unwrapped attempt.

```sh
#!/bin/sh
# Run a heavy command through Pitlane when it is installed, outside CI.
if [ -z "${CI:-}" ] && command -v pitlane >/dev/null 2>&1; then
    exec pitlane run -- "$@"
fi
exec "$@"
```

Then use it in the entry points:

```make
test:
	scripts/with-pitlane cargo test --locked
```

```json
{
  "scripts": {
    "test": "scripts/with-pitlane vitest run",
    "test:watch": "vitest"
  }
}
```

The helper passes arguments, exit status and the terminal through unchanged, with or without Pitlane. `exec` keeps signals such as Ctrl-C going straight to the command. If another tool named `pitlane` might be installed, check with `pitlane doctor` on each machine. The helper cannot tell the two apart.

## Recipes

Each recipe shows the command to wrap and what to watch for. The **Checked** column says what has been verified. `make test-recipes` runs the checked ones in disposable projects through the helper above. They are started together from separate directories and must take turns. A cancelled waiter must not run, failures must keep their exit status, nested wrapped commands must not wait for themselves, and `CI=1` and a missing Pitlane must run the command directly. Report problems or confirmed setups in an issue. Use Node with npm and an activated Python 3.10+ environment containing pytest and pytest-xdist.

| Tool | Wrapped command | Checked | Notes |
| --- | --- | --- | --- |
| Make | `pitlane run -- make test` | Yes | Wrap the top-level target, not each recipe line. Wrapped commands inside recipes share the turn |
| npm scripts | `"test": "scripts/with-pitlane ..."` | Yes | Applies to any package script. pnpm and Yarn scripts work the same way but are not checked |
| pytest | `pytest -n 2` | Direct, module and two local xdist workers | Use the controller hook below for direct CLI launches |
| Cargo | `pitlane run -- cargo test --locked` | Yes | Cargo's own "waiting for file lock" messages are about the build directory, not Pitlane |
| Vitest | `pitlane run -- vitest run` | No | Keep `vitest` watch mode unwrapped |
| Jest | `pitlane run -- jest` | No | Keep `jest --watch` unwrapped |
| Playwright | `pitlane run -- playwright test` | No | A `webServer` that Playwright starts is its child and stops with it. Keep `--ui` mode unwrapped |
| Go | `pitlane run -- go test ./...` | No | `go vet` and single-package runs are usually light enough to leave unwrapped |
| Docker | `pitlane run -- docker compose run --rm tests` | No | The container runs in the Docker daemon. Keep the client in the foreground (no `-d`), so the lane is held while the container runs. If the client is killed abruptly, the container can keep running after the lane is released |

Package managers can find tools that are not on `PATH`. Inside package scripts, `scripts/with-pitlane vitest run` works because the script runner adds `node_modules/.bin` to `PATH` first. From a terminal, use `pitlane run -- npx vitest run` or `pitlane run -- pnpm exec vitest run`.

### Direct pytest launches

For a project where direct CLI suites are heavy, put this hook in the root `conftest.py` loaded at startup. Choose this or the shell helper for pytest. It restarts the controller once before collection, preserving the interpreter, original flags and worker count. The marker prevents a restart loop. Workers never acquire a turn.

```python
import os
import shutil
import sys
import pytest


@pytest.hookimpl(tryfirst=True)
def pytest_cmdline_main(config):
    if os.environ.pop("PROJECT_PYTEST_RESTART", None):
        return
    if os.getenv("CI") or hasattr(config, "workerinput") or os.getenv("PYTEST_XDIST_WORKER"):
        return
    if config.option.collectonly or config.option.help or config.option.version:
        return
    cli = shutil.which("pitlane")
    if cli:
        env = dict(os.environ, PROJECT_PYTEST_RESTART="1")
        os.execve(cli, [cli, "run", "--label", "pytest", "--",
                        sys.executable, *sys.orig_argv[1:]], env)
```

Activate the virtual environment before running `pytest` or `python -m pytest`. Startup imports run twice. Keep them free of side effects. Use the shell helper instead for embedded `pytest.main()`, custom launchers, projects with lightweight direct tests or invocations that skip the root conftest. The hook cannot coordinate work done before it loads. Remove the hook to roll back.

## Separate lanes

Start with the default lane for everything heavy. Add a named lane only for work that should not wait behind the rest, or that competes for something other than CPU, such as a shared test database or a fixed port:

```sh
pitlane run --lane database -- ./scripts/reset-test-db.sh
```

Use the same lane names in every participating project. If a command on one lane runs commands on another, take lanes in the same order everywhere. See [nesting across lanes](cli.md#nesting-across-lanes).

## Rolling back

For a shared installation that must keep serializing work, use [coordinated rollback](migration.md#rollback) instead.

The helper makes Pitlane optional, so rollback has two levels:

- **On one machine**, uninstall Pitlane or set `CI=1` for a session. The project's commands keep working and simply stop taking turns.
- **In the project**, revert the change that added the helper. The entry points go back to calling the tools directly. Nothing else in the project depends on Pitlane, and no lane state lives in the repository.

## Instructions for agents

Add a short section to the project's agent instructions (`AGENTS.md`, `CLAUDE.md` or similar):

```markdown
## Shared machine

Heavy commands go through Pitlane so they take turns with other worktrees and agents.
Use the project commands (`make test`, `pnpm test`) as usual. They wrap Pitlane already.

- A `pitlane: waiting for the default lane` message is normal. Keep waiting; do not cancel and retry.
- Run `pitlane status` to see who holds the lane and who is waiting.
- Never kill processes you did not start, and never delete files in the Pitlane state directory.
- Do not bypass Pitlane by calling the underlying tool directly for a full suite.
- Use a timeout only for bounded waits. Check stderr before interpreting exit 75 because the command can also return 75.
- Keep dev servers and watch modes outside Pitlane.
```

## Check the integration

Use disposable projects with one shared private temporary PITLANE_STATE_DIR and the intended binary first on PATH. Verify from two directories or worktrees.

1. Start a wrapped heavy command in one, and the same or another wrapped command in the other. The second prints `waiting` and starts only after the first finishes.
2. While both run, `pitlane status` shows one owner and one waiter.
3. Press Ctrl-C in the waiting terminal. It exits without running its command, and the queue continues.
4. A failing test still fails with the same exit status through the wrapper.
5. With `CI=1`, or on a machine without Pitlane, the commands run directly.
6. A wrapped command that calls another wrapped command does not wait for itself.

Run `make test-recipes` in the Pitlane checkout for the automated coverage on stable macOS and Linux CI. The cancellation fixture uses SIGTERM after both waiters register. Interactive Ctrl-C requires the separate terminal check above.
