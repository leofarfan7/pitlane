# Changelog

## Unreleased

- Added development CLI help and version reporting.
- Added `pitlane run [--no-wait] -- <command>` to serialize commands on a default lane with a kernel advisory lock. It preserves arguments, working directory, environment, streams and exit status. Startup failures exit 126 or 127, and busy `--no-wait` exits 75.
- Added the `make test-race` contention stress target and a CI step that runs it.
