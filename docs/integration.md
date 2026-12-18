# Adding Pitlane to a project

This guide is for developers and coding agents who want a project's heavy commands to take turns with other projects and worktrees on the same machine. The [integrate-pitlane skill](../skills/integrate-pitlane/SKILL.md) gives an agent the same steps.

Pitlane only helps commands that use it. Every project and agent that should take turns has to wrap its heavy commands the same way and use the same lane names.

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

Wrap the whole foreground command once, at the outermost place where people and agents start it. A `pitlane run` inside an already wrapped command shares its turn, so nesting is safe, but one wrapper at the top keeps the turn easy to follow.

## Keep familiar commands

People and agents should keep typing the commands they already know. Put Pitlane inside the project's existing entry points, such as Make targets, package scripts or a `scripts/test` file, and give the project a fallback for machines without Pitlane.

A small helper script, for example `scripts/with-pitlane`:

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

These recipes are **not yet validated** against real projects. Each shows the command to wrap and what to watch for. Report problems or confirmed setups in an issue.

| Tool | Wrapped command | Notes |
| --- | --- | --- |
| pytest | `pitlane run -- pytest -n auto` | Wrap the controller. pytest-xdist workers are its child processes and run inside its turn. Activate the virtual environment before Pitlane, or call its `pytest` by path |
| Vitest | `pitlane run -- vitest run` | Keep `vitest` watch mode unwrapped |
| Jest | `pitlane run -- jest` | Keep `jest --watch` unwrapped |
| Playwright | `pitlane run -- playwright test` | A `webServer` that Playwright starts is its child and stops with it. Keep `--ui` mode unwrapped |
| Cargo | `pitlane run -- cargo test --locked` | Cargo's own "waiting for file lock" messages are about the build directory, not Pitlane |
| Go | `pitlane run -- go test ./...` | `go vet` and single-package runs are usually light enough to leave unwrapped |
| Make | `pitlane run -- make test` | Wrap the top-level target, not each recipe line. Wrapped commands inside recipes share the turn |
| Docker | `pitlane run -- docker compose run --rm tests` | The container runs in the Docker daemon. Keep the client in the foreground (no `-d`), so the lane is held while the container runs. If the client is killed abruptly, the container can keep running after the lane is released |

Package managers can find tools that are not on `PATH`. Inside package scripts, `scripts/with-pitlane vitest run` works because the script runner adds `node_modules/.bin` to `PATH` first. From a terminal, use `pitlane run -- npx vitest run` or `pitlane run -- pnpm exec vitest run`.

## Separate lanes

Start with the default lane for everything heavy. Add a named lane only for work that should not wait behind the rest, or that competes for something other than CPU, such as a shared test database or a fixed port:

```sh
pitlane run --lane database -- ./scripts/reset-test-db.sh
```

Use the same lane names in every participating project. If a command on one lane runs commands on another, take lanes in the same order everywhere. See [nesting across lanes](cli.md#nesting-across-lanes).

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
- Pass `--timeout <duration>` only when a bounded wait is required. Exit 75 means no turn came; the command did not run.
- Keep dev servers and watch modes outside Pitlane.
```

## Check the integration

Verify with real commands, from two separate directories or worktrees:

1. Start a wrapped heavy command in one, and the same or another wrapped command in the other. The second prints `waiting` and starts only after the first finishes.
2. While both run, `pitlane status` shows one owner and one waiter.
3. Press Ctrl-C in the waiting terminal. It exits without running its command, and the queue continues.
4. A failing test still fails with the same exit status through the wrapper.
5. With `CI=1`, or on a machine without Pitlane, the commands run directly.
6. A wrapped command that calls another wrapped command does not wait for itself.
