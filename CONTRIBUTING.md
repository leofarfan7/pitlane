# Contributing

Start with the [v0.1.0 milestone](https://github.com/leofarfan7/pitlane/milestone/1). Choose the lowest numbered open step in the titles whose dependencies have landed. Read comments, agree on acceptance criteria and check for work in progress. See the [CLI contract](docs/cli.md) and [architecture](docs/architecture.md).

Use a fork for external contributions. These commands assume origin is the canonical repository. For a fork, fetch and branch from upstream/main and push to your fork. Substitute your issue number and topic.

```sh
git status --short --branch
git branch -avv
git worktree list
git fetch origin
git rev-list --left-right --count main...origin/main
git worktree add -b feat-19-archives ../pitlane-19 origin/main
cd ../pitlane-19
make check
make test-race
cargo run --locked -- --help
```

Investigate local-only commits before branching. Preserve unrelated edits. Run these checks before and after the change with Rust 1.94+, rustfmt, Clippy, Make, Git, Node.js and Python 3. Use only temporary state and synthetic fixtures. Add a failing regression test first and bound all process waits. See [integration tests](docs/integration.md#recipes) for additional prerequisites.

Review the staged diff and use conventional commit and PR titles such as `fix: preserve waiter order`. Update docs and CHANGELOG.md. Agents need explicit authorization to push and open a PR. Include closing keywords, platform evidence, limits and rollback. Wait for ci-required and manual squash. Verify the merged head and squash commit on origin/main before [authorized local cleanup](skills/post-merge-release/SKILL.md). Release and publication each require separate approval.

By submitting a contribution you agree to license it under the project's [MIT license](LICENSE).
