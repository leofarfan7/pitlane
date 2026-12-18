# Pitlane

Make heavy commands take turns on one Mac or Linux machine. Wrap a test suite in one worktree and a build in another. Pitlane starts the next command as soon as the first finishes.

## Try it in two terminals

If you use the legacy Python runner, read the [migration checklist](docs/migration.md) before installing or switching any projects. The two runners can start work at the same time.

[Install the preview](#install) first. In a directory called `api`, start a short stand-in for a build.

```sh
pitlane run --label build -- sleep 20
```

While it runs, try this in a second terminal in `web`. Running the waiter in the background leaves the prompt free to inspect the queue.

```sh
pitlane run --label tests -- echo done &
waiter=$!
pitlane status
wait "$waiter"
```

Here’s a run with a five-second build. The numbered row shows that tests are first in line. Once the build exits, Pitlane starts the tests automatically.

```text
pitlane: waiting for the default lane
Pitlane • default

RUNNING
● build   api   00:02

WAITING
1 tests   web   00:01
pitlane: acquired the default lane
done
```

If status runs before the waiter registers, run it again. Only wrapped commands sharing the same user, local state directory and lane take turns. Each command still controls its own worker count. Use your test runner’s worker options to limit parallelism within a turn.

## Install

**Development preview.** Homebrew and direct release downloads are planned. Build from source with Rust 1.94 or newer. Check [package identity](docs/install.md#package-identity) first if another tool uses the name `pitlane`.

```sh
cargo install --locked --git https://github.com/leofarfan7/pitlane
pitlane doctor
```

See [installing](docs/install.md) for release archives, the install script, verification, upgrades and uninstalling. Then read [getting started](docs/getting-started.md), the [integration guide](docs/integration.md) for adding Pitlane to a project, and [troubleshooting](docs/troubleshooting.md).

## Start developing

Use Rust 1.94 or newer with rustfmt, Clippy, Make, Git, Node.js and Python 3.

```sh
make check
make test-race
cargo run --locked -- --help
```

Choose the next numbered step in the [open milestone](https://github.com/leofarfan7/pitlane/milestone/1). Read the [CLI contract](docs/cli.md), [architecture](docs/architecture.md), [roadmap](docs/roadmap.md) and [maintainer checklist](docs/maintaining.md).

See [contributing](CONTRIBUTING.md), [agent instructions](AGENTS.md) and [security reporting](SECURITY.md). Pitlane is [MIT licensed](LICENSE). Releases require separate approval. Check [package identity](docs/install.md#package-identity) before installing alongside another tool named pitlane.
