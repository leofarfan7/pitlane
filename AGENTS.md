# Pitlane development

Read README.md, docs/cli.md and docs/architecture.md first. Check the relevant roadmap section for design goals and the source and tests for current behavior.

## Starting work

Use the requested issue or the first open step whose dependencies are complete in the [ordered milestone](https://github.com/leofarfan7/pitlane/milestone/1). Sort by the numeric title prefix. Read acceptance criteria and comments. Follow [CONTRIBUTING.md](CONTRIBUTING.md) to inspect existing branches, fetch, check divergence, create an issue-numbered worktree and run a baseline. Start with the first uncovered acceptance test.

## Working rules

- Work in this session. Never delegate unless the user explicitly names the agent to launch.
- Use dedicated worktrees and short-lived hyphenated branches. Preserve unrelated edits. Use apply_patch for edits. Never reset, force push or discard someone else's work.
- Keep scope issue-sized. Track deferred work without duplicates. Create issues only when authorized.
- Prefer stable Rust and the standard library. Justify new dependencies. Commit Cargo.lock. Keep comments focused on non-obvious constraints. Document decisions affecting compatibility, cancellation, privacy and recovery.
- Preserve command arguments, terminal behavior and exit status. Keep diagnostic messages on stderr. No implicit network calls, telemetry, daemon or root requirement.
- Run tests only with isolated temporary state and synthetic fixtures. Never touch the live queue, unlink active locks, terminate unrelated processes or replace an installed executable. Never include personal paths, credentials or private project data in public files.
- Add a failing regression test for each reproducible bug. Use real subprocesses and bounded deadlines for process behavior. Verify both macOS and Linux through CI. Report exactly what ran and what remains unverified.

## Commands

- `make fmt` rewrites formatting. `make lint` checks rustfmt and Clippy.
- `make test` runs binary unit tests. `make test-integration` runs the CLI suites.
- `make build` builds the release profile. `make check` runs the complete local gate. Also run `make test-race` for repeated contention.
- Use `cargo run --locked -- --help` for the development CLI. Never rely on a global pitlane executable for validation.

## GitHub and delivery

Use [the GitHub workflow](skills/github-project-workflow/SKILL.md) and [maintainer checklist](docs/maintaining.md). Write conventional commits and issue-numbered branch names when an issue exists. No AI attribution in commits, branches, PRs, issues or releases. Push, open a PR or publish only when the user explicitly requests that action. Follow [post-merge instructions](skills/post-merge-release/SKILL.md) after merge. Keep CLAUDE.md linked to this file.
