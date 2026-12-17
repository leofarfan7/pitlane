# Pitlane development

Read README.md, docs/first-task.md and the relevant sections of docs/roadmap.md first. Check git status and existing branches before editing. The roadmap describes intended behavior. Tests and the current source establish what works today.

## First session

If asked to begin implementation, start with the first incomplete acceptance test in docs/first-task.md. Run make check for a baseline. Use the local main commit as the base while origin is empty. The initial local commit may still need an authorized bootstrap push. Do not initialize a second history. Once origin/main exists, fetch and check for divergence before branching.

## Working rules

- Work in this session. Never delegate unless the user explicitly names the agent to launch.
- Use dedicated worktrees and short-lived hyphenated branches. Preserve unrelated edits. Use apply_patch for edits. Never reset, force push or discard someone else's work.
- Keep scope issue-sized. Read existing issues when available. Put acceptance criteria in the issue and track deferred work without duplicates. Use docs/first-task.md as the local brief until issue creation is authorized.
- Prefer stable Rust and the standard library. Justify new dependencies. Commit Cargo.lock. Keep comments focused on non-obvious constraints. Document decisions affecting compatibility, cancellation, privacy and recovery.
- Preserve command arguments, terminal behavior and exit status. Keep diagnostic messages on stderr. No implicit network calls, telemetry, daemon or root requirement.
- Run tests only with isolated temporary state and synthetic fixtures. Never touch the live queue, unlink active locks, terminate unrelated processes or replace an installed executable. Never include personal paths, credentials or private project data in public files.
- Add a failing regression test for each reproducible bug. Use real subprocesses and bounded deadlines for process behavior. Verify both macOS and Linux through CI. Report exactly what ran and what remains unverified.

## Commands

- `make fmt` rewrites formatting. `make lint` checks rustfmt and Clippy.
- `make test` runs binary unit tests. `make test-integration` runs the CLI suites.
- `make build` builds the release profile. `make check` runs the complete local gate.
- Use `cargo run --locked -- --help` for the development CLI. Never rely on a global pitlane executable for validation.

## GitHub and delivery

Use [the GitHub workflow](skills/github-project-workflow/SKILL.md) and [maintainer checklist](docs/maintaining.md). Write conventional commits and issue-numbered branch names when an issue exists. No AI attribution in commits, branches, PRs, issues or releases. Push, open a PR or publish only when the user explicitly requests that action. Follow [post-merge instructions](skills/post-merge-release/SKILL.md) after merge. Keep CLAUDE.md linked to this file.
