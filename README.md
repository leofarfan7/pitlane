# Pitlane

A Rust CLI for sharing one machine across coding agents, repositories and Git worktrees. The goal is to let expensive foreground commands take turns on macOS and Linux.

**Development preview.** `pitlane run -- <command> [args...]` serializes commands on one default lane for the current user. `--no-wait` exits 75 when the lane is busy. Waiters are not served in FIFO order yet. A nested `pitlane run` inside a wrapped command runs within the outer run's turn. Status, timeouts and named lanes are not implemented. See the [CLI contract](docs/cli.md) for exact behavior and known limits. Keep existing installations in place.

## Start developing

Use Rust 1.94 or newer with rustfmt, Clippy and Make.

```sh
make check
make test-race
cargo run --locked -- --help
```

[Start with the first implementation task](docs/first-task.md). Read the [roadmap](docs/roadmap.md) for the intended CLI and the [maintainer checklist](docs/maintaining.md) for repository setup.

See [contributing](CONTRIBUTING.md), [agent instructions](AGENTS.md) and [security reporting](SECURITY.md). Distribution is disabled pending license and package-name review.
