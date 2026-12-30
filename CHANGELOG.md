# Changelog

## Unreleased

## 0.1.1

- Redesigned `pitlane watch` as a dashboard that restores the shell on exit. Click a job or press Enter to inspect it. Use the wheel or arrow keys to browse, `r` to refresh and `q` to quit. Redirected output stays plain.
- `pitlane watch`, and `pitlane run` while it waits, show the lane in the terminal title. Set `PITLANE_NO_TITLE=1` to turn this off.

## 0.1.0

Pitlane's first Rust release lets builds and tests take turns across projects on one Mac or Linux machine. Wrap a foreground command with `pitlane run --`, inspect the queue with `pitlane status` or `pitlane watch`, and check your setup with `pitlane doctor`.

**Upgrading from Python requires a coordinated switch.** The runners use separate locks and can run jobs simultaneously. Pause new jobs, drain every queue and keep a rollback copy. Replace direct script calls and Python imports together. Follow the [migration checklist](https://github.com/leofarfan7/pitlane/blob/main/docs/migration.md) before resuming.

For a fresh install or an upgrade from a Rust preview, follow the [installation guide](https://github.com/leofarfan7/pitlane/blob/main/docs/install.md). Verify the archive for your platform and check that every terminal resolves the same executable. Intel Mac coverage uses Rosetta on Apple Silicon.

### Changes

- Documented coordinated migration from the Python runner and tested cutover and rollback across three disposable repositories (#24).

- Require archive execution in CI and recheck release inputs before drafting (#19, #20).
- Reject ambiguous checksums, malformed versions and symlink destinations even with `--force`. Stage upgrades before replacing an installation (#21).
- Added a verified Homebrew formula generator and a two-terminal quick start (#22, #23).

- Added weekly Rust advisory checks and documented main protection (#15).
- Adopted the MIT license and documented package identity and executable conflicts (#16).
- Updated contributor instructions and documented queue architecture (#17).
- Tested direct pytest and xdist controller integration in disposable projects (#18).

- Nested runs now exit 75 with a diagnostic if a launcher drops the lane descriptor but retains the enclosing lane hint. Documented Python and Node forwarding (#11).
- Applied no-wait and timeout limits to initial queue inspection and handoff (#12).
- Fixed SIGKILL propagation and added repeated cancellation and recovery checks (#13).
- Verified the release CLI across repositories and worktrees. Status leaves missing queue locks absent, and a dangling lock symlink no longer creates its target (#14).
- Added development CLI help and version reporting.
- Added `pitlane run [--no-wait] -- <command>` to serialize commands on a default lane with a kernel advisory lock. It preserves arguments, working directory, environment, streams and exit status. Startup failures exit 126 or 127, and busy `--no-wait` exits 75.
- Added the `make test-race` contention stress target and a CI step that runs it.
- Fixed a waiter starting alongside a command whose supervisor was killed abruptly. The command now inherits the lane and keeps it until it exits (#4).
- Fixed a nested `pitlane run` on the same lane deadlocking. It now runs inside the outer run's turn, validated through the inherited lock descriptor. Stale or copied descriptors cannot bypass a new owner (#6).
- Waiters on a lane are now served in the order they registered, and a newcomer can no longer take a free lane ahead of them. Waiters that exit while queued are skipped (#5).
- Added `pitlane status` and `pitlane status --json`, which show a lane's owner and its waiters in order without changing anything. Runs record a label, the working directory's base name, a process ID and a start time for them. Command arguments are never recorded.
- Added `pitlane watch` to refresh the status view, with plain output when redirected.
- Added `pitlane doctor` to check PATH, the state directory and lanes without changing them.
- Added `pitlane run --timeout <duration>` to bound queue time. A run that times out exits 75 and the waiters behind it keep their order.
- Added `pitlane run --label <text>` to set the name shown by status.
- Added named lanes with `--lane <name>`. Runs nested across lanes keep sharing each enclosing owner's turn.
- Added release packaging for macOS (Apple Silicon and Intel) and static musl Linux (ARM64 and x86-64). Archives are named `pitlane-<version>-<os>-<arch>.tar.gz`. CI tests, packages and smoke-tests every archive and checks architecture, static linkage and the minimum macOS version. A manual release workflow builds a candidate from an exact main commit with SHA-256 checksums and a manifest and, when publishing approved notes, build provenance and a draft release.
- Added `install.sh`, which verifies the archive checksum and version, installs into `~/.local/bin` and never replaces or removes a `pitlane` it did not install.
- Added installation, getting started, troubleshooting and project integration guides, and the `integrate-pitlane` agent skill.
