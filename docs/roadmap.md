# Product roadmap

Design proposals for the first release. See [current capabilities](../README.md) before trying examples.

## Product and audience

Developers running Codex, Claude Code, Cursor and manual terminals often have multiple worktrees testing unrelated changes at once. Two suites can each try to use every core, slow each other down and cause spurious timeouts. Pitlane gives participating commands a shared turn across repositories for the same local user. A developer installs it once and keeps using familiar project commands.

The README should explain the benefit in 15 seconds. Show three terminals running these commands concurrently.

```sh
pitlane run -- pytest -n auto
pitlane run -- pnpm test
pitlane run -- cargo test
```

A fourth terminal shows the proposed display.

```text
$ pitlane status
Pitlane • default

RUNNING
● backend-api   feat-auth        pytest       01:42

WAITING
1 dashboard     fix-navigation   pnpm test    00:38
2 payments      feat-refunds     cargo test   00:12
```

Waiting commands start automatically. No service, database, network, account, telemetry, elevated privileges or configuration required for normal operation. Commands outside Pitlane remain independent. Project-specific worker caps still matter.

## CLI contract

| Proposed command | Behavior |
| --- | --- |
| `pitlane run -- <command> [args...]` | Wait and execute the original argument vector |
| `pitlane -- <command>` | Short form |
| `pitlane run --no-wait -- <command>` | Exit 75 immediately when busy, without starting the command |
| `pitlane run --timeout 5m -- <command>` | Bound queue time only |
| `pitlane run --label "Backend" -- <command>` | Set a readable label |
| `pitlane status` | Show owner, elapsed time and ordered waiters |
| `pitlane status --json` | Stable documented output for scripts and agents |
| `pitlane watch` | Refresh a terminal dashboard |
| `pitlane doctor` | Diagnose PATH, version, permissions, lock location and conflicts without disrupting jobs |
| `pitlane --version` | Report the installed version |

Preserve working directory, environment, arguments, stdin, stdout, stderr, terminal interaction and child exit status. Send coordination messages to stderr. Keep progress visible during long waits. Support Ctrl-C and plain output in redirected terminals. Specify timeout, invalid argument, missing executable, permission and signal outcomes before implementation. Document that a child can itself exit 75.

### Named lanes

Start with one shared default lane. Once that works reliably, add explicit independent lanes if needed.

```sh
pitlane run --lane cpu -- pytest -n auto
pitlane run --lane cpu -- pnpm build
pitlane run --lane database -- ./reset-test-db.sh
```

Jobs sharing a lane serialize. Different lanes may overlap. Use the same convention in every participating project. Keep heavy workloads on the default lane unless separation is intentional. Other candidates include Docker environments, browser tests, GPU jobs and fixed ports. Define valid names, nesting and deadlock behavior before shipping this option.

## Rust implementation

Use stable Rust, Cargo, a committed Cargo.lock and a documented minimum supported Rust version. Ship a standalone CLI for Apple Silicon and Intel macOS, plus ARM64 and x86-64 Linux. Prefer the standard library and small, justified crates for CLI parsing, JSON, Unix signals and file locking. Keep the implementation synchronous unless a concrete requirement warrants more complexity.

Rust provides native binaries, explicit resource lifetimes and strong types for process and queue state. Budget time for Unix process behavior, portability and packaging. Keep the Python prototype as a behavioral reference. Write black-box compatibility tests before replacing it.

| Target | Planned archive stem |
| --- | --- |
| aarch64-apple-darwin | pitlane-darwin-arm64 |
| x86_64-apple-darwin | pitlane-darwin-amd64 |
| aarch64-unknown-linux-musl | pitlane-linux-arm64 |
| x86_64-unknown-linux-musl | pitlane-linux-amd64 |

Verify static Linux builds, minimum macOS compatibility and installation on clean machines. Document tested platforms separately from cross-compiled targets.

## Correctness and recovery

- Retain kernel-backed advisory locking on a local filesystem. One stable lock file per user and lane. Never unlink a live lock. All participating shells and worktrees must resolve the same location.
- Validate ownership, private permissions and symlinks. Keep state local and minimal. Exclude command arguments, credentials and nesting tokens from public status. Use generic labels and synthetic fixtures.
- Define FIFO by completed registration under a short queue lock. Persist order atomically. Use a liveness mechanism that survives PID reuse. Skip abandoned tickets, prevent newcomers from overtaking waiters and test cancellation at handoff.
- Supervise foreground commands. The Python prototype passes a descriptor through exec. Children may close it early or descendants may retain it. Prototype a supervisor that holds the lock while waiting, handles signals and reaps children. Explicitly test supervisor death while a child survives. Document any limits before promising crash guarantees.
- Validate nested runs against the active owner. Allow sequential same-job nesting without deadlock. Specify behavior for concurrent descendants and different lanes. Never allow a stale token to bypass a new owner.
- Treat kernel lock state as authoritative. Publish metadata atomically. Handle missing, stale and malformed records safely. Use monotonic time for deadlines.
- Test cancellation, normal completion, command startup failure, crashes and abrupt termination at every step. No user should have to delete a lock to recover from routine failures.

## Installation and distribution

Target a one-command installation. These examples are proposals, pending release and name checks.

```sh
brew install leofarfan7/tap/pitlane
cargo install --locked --git https://github.com/leofarfan7/pitlane --tag v0.1.0
```

Offer direct downloads from GitHub Releases with SHA-256 checksums, installation into ~/.local/bin, PATH guidance and upgrade/uninstall instructions. Provide a short shell installer from a controlled HTTPS location. Detect OS and architecture, verify downloads, refuse to overwrite unrelated executables, and support pinned releases. Document manual verification. Consider Homebrew core once eligible.

**Naming checkpoint.** [An existing Formula 1 tool on PyPI](https://pypi.org/project/pitlane/) also installs a command named pitlane. Review crates.io, Homebrew, GitHub, domains and executable conflicts before public distribution. Choose a distinct package or binary name if necessary. Only advertise `cargo install pitlane --locked` after confirming the crate name and publishing. Installation diagnostics should identify which binary a shell resolves.

## Agent and project integration

Ship a public guide and an optional `skills/integrate-pitlane/SKILL.md`. A developer should be able to ask an agent to integrate Pitlane using the official guide.

1. Read project instructions. Inventory actual heavy test and build entry points, direct invocations and CI paths.
2. Preserve familiar commands, flags, environment, terminal and exit codes. Wrap the entire foreground pipeline once. Avoid recursive scripts.
3. Keep lightweight checks, interactive servers and watch sessions outside the lane. Keep CI behavior unchanged by default. Document the project's fallback when Pitlane is missing.
4. For pytest, cover direct invocations and acquire on the controller only. Skip xdist workers. Design a supported adapter to replace the Python import. Test cleanup, nested calls and virtual environments.
5. Update developer docs, AGENTS.md and CLAUDE.md. Teach agents to wait, inspect status and avoid bypassing coordination.
6. Verify real contention from separate directories, release, cancellation, failure propagation, nesting and CI bypass.

Write getting-started, installation, configuration, troubleshooting and agent integration guides. Include recipes for pytest, Vitest, Jest, Playwright, Cargo, Go tests, Make and Docker. Clearly label examples that have yet to be validated.

## CI and releases

Run formatting checks, Clippy, unit tests, real subprocess integration tests, contention stress tests, release builds and installation smoke tests on macOS and Linux. Cross-compile the full target matrix. Keep publishing permissions out of PR jobs. Verify that concurrent commands never overlap and a cancelled waiter never starts. Include non-Git directories, linked worktrees, paths with spaces, redirected streams, corrupt metadata and busy exit 75.

Use semantic versioning starting at v0.1.0. Stay on 0.x while refining the contract. For each explicitly approved release, pin a reviewed commit, verify the version, build archives, generate checksums and provenance attestations, smoke-test the packaged binaries, review release notes, publish to GitHub Releases and update the Homebrew tap. Add crates.io publishing only once naming and ownership are settled. Document macOS signing and distribution requirements before launch.

## Milestones and acceptance gates

1. **Foundation.** Confirm name, ownership and license. Set up repository instructions, contributor and security docs, issue templates, project workflow, CLI specification, compatibility fixtures and CI. A contributor can build and run the first tests from a clean clone.
2. **Core.** Implement Rust execution, locking, FIFO, supervision, nesting, timeouts, status, JSON, watch and doctor. Demonstrate no overlap, orderly recovery and faithful command behavior on macOS and Linux. Evaluate named lanes after default coordination is stable.
3. **Distribution.** Prepare release automation, Homebrew tap, verified installer, public guides, agent skill and README demo. Validate a release candidate on clean machines and pilot it locally. Publish v0.1.0 only after approval.
4. **Adoption.** Migrate pilot projects in separate PRs, remove duplicate code after compatibility checks, verify cross-project contention and observe everyday usage. Document the upgrade and rollback path.

## Scope limits

Keep the initial product free and open source. Leave desktop and menu-bar apps, web dashboards, cloud synchronization, daemons, automatic CPU allocation, weighted scheduling, Windows, MCP servers, automatic repository modification, plugins and paid features outside the initial scope. Revisit only when real usage demonstrates demand.

**First development step:** write the public CLI contract and isolated contention tests, then implement the smallest Rust command that passes them on both operating systems.
