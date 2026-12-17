# First implementation task — serialize two foreground commands

**Status** In progress on branch `feat-run-default-lane`. `pitlane run` and its process tests exist. Local macOS and CI on macOS and Linux (glibc) pass; the musl targets are unverified. Decisions are recorded in [the CLI contract](cli.md). The bootstrap includes a CLI shell and smoke tests. The first milestone is a working default lane on macOS and Linux. Read the correctness section of [the roadmap](roadmap.md) before choosing lock lifetime semantics.

## Start with a failing integration test

1. Build on local main in a dedicated worktree. Use a project issue number if one exists. Start with `make check`.
2. Run two copies of Cargo's test binary from unrelated temporary directories sharing an isolated state root. Give the first child an explicit ready signal and a release gate. Bound every wait and reap only test-owned children.
3. While the first child holds the lane, assert that `pitlane run --no-wait -- <command>` exits 75 without starting the child. Start a blocking contender and verify it enters only after release. Use synchronization events and an independent overlap marker. Avoid timing-only assertions.
4. Implement the smallest `pitlane run -- <command> [args...]` that passes. Preserve non-UTF-8 arguments, cwd, environment, streams and exit codes. Execute directly without shell interpolation. Test missing executables, spaces in arguments and nonzero child exits.
5. Exercise normal release, cancellation and abnormal termination. Document the behavior if a supervisor dies before its child. Do not enable production integrations until crash recovery, nesting and mixed-version coordination are validated.

## Completion evidence

Run make check and add a bounded repeated contention target (make test-race) when the process tests exist. Update the README and changelog. Record what passed locally and in CI. Keep status, watch, FIFO fairness, timeouts, separate lanes and distribution in follow-up slices. See [the roadmap](roadmap.md) for acceptance goals.
