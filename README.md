# Pitlane

A Rust CLI for sharing one machine across coding agents, repositories and Git worktrees. The goal is to let expensive foreground commands take turns on macOS and Linux.

**Development preview.** Only help and version reporting are implemented. The current binary cannot coordinate commands. Keep existing installations in place.

## Start developing

Use Rust 1.94 or newer with rustfmt, Clippy and Make.

```sh
make check
cargo run --locked -- --help
```

[Start with the first implementation task](docs/first-task.md). Read the [roadmap](docs/roadmap.md) for the intended CLI and the [maintainer checklist](docs/maintaining.md) for repository setup.

See [contributing](CONTRIBUTING.md), [agent instructions](AGENTS.md) and [security reporting](SECURITY.md). Distribution is disabled pending license and package-name review.
