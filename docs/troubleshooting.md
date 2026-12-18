# Troubleshooting

Start with `pitlane doctor`. It changes nothing, and prints one finding per line with `ok:`, `warning:` or `problem:`. It checks which `pitlane` your shell finds, the state directory and each lane.

## Two commands ran at the same time

Pitlane only coordinates commands started through `pitlane run` with the same Pitlane state directory and lane. Check each of these:

- **Both commands are wrapped.** A command started without `pitlane run` never waits.
- **Both use the same executable.** If doctor warns `PATH resolves pitlane to` another file, that other program is not this Pitlane. Shells, IDEs and agents can have different `PATH`s. Run `pitlane doctor` from each of them, or `command -v pitlane`.
- **Both use the same state directory.** Doctor prints it and where it came from. `PITLANE_STATE_DIR` set in only one environment, or a different `HOME`, as in some sandboxes and containers, gives separate lanes.
- **Both use the same lane.** Commands on different `--lane` names may overlap by design.
- **The state directory is on a local filesystem.** Lock behavior on network filesystems is not supported.
- **Nested runs.** A `pitlane run` inside a wrapped command shares that command's turn, by design. Runs it starts in parallel do not wait for each other.

If the first command's supervisor was killed, its command keeps the lane, unless the command closes inherited file descriptors. See the known limits in the [CLI contract](cli.md#locking-and-recovery).

## A command waits and nothing seems to run

Run `pitlane status` to see the owner and the queue. The owner row shows its label, directory and process ID (`status --json` has the `pid`).

- **The owner is still working.** Wait, or stop that command yourself if you started it.
- **The owner's command finished but its background processes are still running.** When the supervisor was killed abruptly, those processes keep the lane until they exit. Stop them to release it.
- **A waiter ahead of you is stopped**, for example with Ctrl-Z. It holds up the queue until it continues or exits. Resume it with `fg`, or end it.
- **Two lanes wait for each other.** Pitlane does not detect deadlocks between owners on different lanes. Take lanes in the same order everywhere, or use `--timeout`.

You never need to delete a lock file. The kernel releases a lane when the process holding it exits. Deleting files in the state directory can break ordering and does not help.

## Exit status 75

The lane was busy with `--no-wait`, or `--timeout` expired before the turn came. The command did not start. Pitlane prints `pitlane: the default lane is busy` or `pitlane: timed out waiting for the default lane` on stderr, with your lane name. A wrapped command can itself exit with 75, so check stderr when it matters.

## Exit status 70

The lane could not be used. The message on stderr names the reason. Most often the state directory is unsafe: Pitlane refuses a directory that is a symlink, owned by another user, or writable by group or others. Doctor shows the same problem. Fix the permissions, for example with `chmod 700 ~/.local/state/pitlane`, and do not loosen them.

## Exit status 126 or 127

The command could not be executed (126) or was not found (127). Pitlane runs the command directly, without a shell, so aliases, shell functions and builtins are not available. Wrap a shell explicitly when you need one:

```sh
pitlane run -- sh -c 'make lint && make test'
```

## The installer refuses to replace pitlane

The install script replaces only a binary it installed itself. If another program named `pitlane` is in the install directory, move it aside, choose a different `--dir`, or rerun with `--force`. See [installing](install.md).

## Reporting a problem

Include the output of `pitlane --version` and `pitlane doctor`, your OS, and the smallest set of commands that shows the problem. Check the output for private paths or project names first. Report security issues privately as described in [SECURITY.md](../SECURITY.md).
