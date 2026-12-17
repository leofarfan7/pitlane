# Changelog

## Unreleased

- Added development CLI help and version reporting.
- Added `pitlane run [--no-wait] -- <command>` to serialize commands on a default lane with a kernel advisory lock. It preserves arguments, working directory, environment, streams and exit status. Startup failures exit 126 or 127, and busy `--no-wait` exits 75.
- Added the `make test-race` contention stress target and a CI step that runs it.
- Fixed a waiter starting alongside a command whose supervisor was killed abruptly. The command now inherits the lane and keeps it until it exits (#4).
- Fixed a nested `pitlane run` on the same lane deadlocking. It now runs inside the outer run's turn, validated through the inherited lock descriptor. Stale or copied descriptors cannot bypass a new owner (#6).
- Waiters on a lane are now served in the order they registered, and a newcomer can no longer take a free lane ahead of them. Waiters that exit while queued are skipped (#5).
