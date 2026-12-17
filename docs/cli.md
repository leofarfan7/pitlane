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

Pitlane supervises the command. It holds the lock, runs the command as a child process and waits for it. The command inherits a copy of the lock descriptor. Both copies share one open file description, which owns the `flock`, so the lane stays held while either the supervisor or the command is alive. When the command exits, the supervisor unlocks the open file description before it exits itself. This releases the lane for every copy, so background processes that the command started and that inherited the descriptor do not keep the lane.

| Event | Outcome |
| --- | --- |
| Waiter receives SIGINT, SIGTERM or SIGKILL | The waiter exits by that signal and its command never starts |
| Command cannot be started | Exit 126 or 127. The lane is released |
| Ctrl-C, or SIGINT, SIGQUIT or SIGHUP to the process group | The command receives the signal from the terminal. The supervisor survives, waits for the command and reports its status |
| SIGTERM sent to the supervisor alone | Forwarded to the command. The supervisor waits for it and reports its status |
| A signal the caller ignores, as under `nohup` | It stays ignored for the supervisor and the command |
| SIGINT, SIGQUIT or SIGHUP sent to the supervisor alone | Not forwarded. The supervisor keeps waiting for the command |
| Supervisor killed abruptly, for example by SIGKILL, while the command runs | The command keeps the lane until it exits. Waiters keep waiting |

**Known limits.** These apply only after the supervisor has died abruptly, because the supervisor then cannot unlock:

- A command that closes inherited descriptors, as some daemons do, releases the lane early. A waiter can then start alongside it.
- Background processes that the command started keep the lane until they exit or close the descriptor, even after the command itself exits. Stopping them releases the lane. No lock file has to be deleted.

The descriptor is passed under whatever number it has. It is not advertised to the command, and commands should not rely on it.

## Not yet implemented

FIFO fairness, `--timeout`, `--label`, `status`, `watch`, `doctor`, named lanes and nested runs. Running `pitlane run` inside another `pitlane run` on the same lane deadlocks today.
