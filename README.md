# Pitlane

A Rust CLI for sharing one machine across coding agents, repositories and Git worktrees. The goal is to let expensive foreground commands take turns on macOS and Linux.

**Development preview.** `pitlane run -- <command> [args...]` serializes commands on a lane for the current user. Waiters are served in arrival order. `--no-wait` exits 75 when the lane is busy, and `--timeout 5m` gives up after waiting that long. `--lane cpu` picks an independent named lane. A nested `pitlane run` inside a wrapped command runs within the outer run's turn. `pitlane status` shows the owner and the waiters in order, `--json` gives the same for scripts, `pitlane watch` keeps it on screen and `pitlane doctor` checks the installation. See the [CLI contract](docs/cli.md) for exact behavior and known limits. Keep existing installations in place.

## Install

No release has been published yet. Build from source with Rust 1.94 or newer:

```sh
cargo install --locked --git https://github.com/leofarfan7/pitlane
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
