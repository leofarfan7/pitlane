# CLI contract (development preview)

This file describes what the current binary does. Integration tests in `tests/run.rs` establish this behavior. The [roadmap](roadmap.md) describes planned commands.

## `pitlane run`

```text
pitlane run [--no-wait] [--] <command> [args...]
pitlane -- <command> [args...]
```

Runs `<command>` once the default lane is free. Pitlane does not use a shell. It executes the argument vector directly, and a bare command name is resolved through `PATH`. Arguments may contain spaces, empty strings or non-UTF-8 bytes. Every argument after the command name is passed through, including later `--` and `--no-wait`. Options must come before the command.

The command inherits the working directory, environment, stdin, stdout, stderr and terminal. Pitlane writes nothing when the lane is free. When it has to wait, it prints `waiting` and `acquired` lines to stderr.

### Exit status

| Status | Meaning |
| --- | --- |
| Command's code | The command ran and exited normally |
| Command's signal | The command was killed by a signal. Pitlane re-raises the same signal so the caller sees the same termination |
| 2 | Usage error. No command was started |
| 70 | The lane could not be used, for example because the state directory is unsafe |
| 75 | `--no-wait` was given and the lane is busy. No command was started |
| 126 | The command was found but could not be executed |
| 127 | The command was not found |

A command can itself exit with any of these codes, including 75. Scripts that must distinguish the two cases should check stderr or avoid `--no-wait`.

## Lane location and privacy

There is one lock file per user and lane: `<state>/default.lock`. The state directory is `$HOME/.local/state/pitlane` on both macOS and Linux, or `PITLANE_STATE_DIR` if set, which must be an absolute path. XDG variables are deliberately ignored. They are often unset in agent sandboxes, cron jobs and SSH sessions, and every participant must resolve the same path. This location is provisional until `pitlane doctor` exists.

Pitlane creates the directory with mode 0700. It refuses to use the directory if it is a symlink, owned by another user, or writable by group or others. The lock file is created with mode 0600 and must be a regular file owned by the user. No command arguments or other metadata are written yet.

## Locking and recovery

The lane is a kernel advisory lock (`flock`) on a local filesystem. The kernel releases it whenever the holding process exits, so routine failures never leave a stale lock, and lock files are never deleted. Waiters are not served in FIFO order yet: any waiter may enter next.

Pitlane supervises the command. It holds the lock, runs the command as a child process and waits for it. The lock descriptor is close-on-exec, so the command and its descendants do not hold the lane.

| Event | Outcome |
| --- | --- |
| Waiter receives SIGINT, SIGTERM or SIGKILL | The waiter exits by that signal and its command never starts |
| Command cannot be started | Exit 126 or 127. The lane is released |
| Ctrl-C, or SIGINT, SIGQUIT or SIGHUP to the process group | The command receives the signal from the terminal. The supervisor survives, waits for the command and reports its status |
| SIGTERM sent to the supervisor alone | Forwarded to the command. The supervisor waits for it and reports its status |
| A signal the caller ignores, as under `nohup` | It stays ignored for the supervisor and the command |
| SIGINT, SIGQUIT or SIGHUP sent to the supervisor alone | Not forwarded. The supervisor keeps waiting for the command |

**Known limit.** If the supervisor itself dies abruptly, for example from SIGKILL or a crash, the kernel releases the lane while the command may keep running. A waiter can then start alongside the orphaned command. `killed_supervisor_releases_the_lane_while_its_command_survives` documents this. Closing this gap requires a design decision, such as passing the lock to the child or adding a liveness record, and is tracked as follow-up work.

## Not yet implemented

FIFO fairness, `--timeout`, `--label`, `status`, `watch`, `doctor`, named lanes and nested runs. Running `pitlane run` inside another `pitlane run` on the same lane deadlocks today.
