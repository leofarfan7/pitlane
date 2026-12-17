# CLI contract (development preview)

This file describes what the current binary does. Integration tests in `tests/run.rs` establish this behavior. The [roadmap](roadmap.md) describes planned commands.

## `pitlane run`

```text
pitlane run [--no-wait] [--] <command> [args...]
pitlane -- <command> [args...]
```

Runs `<command>` once the default lane is free. Pitlane does not use a shell. It executes the argument vector directly, and a bare command name is resolved through `PATH`. Arguments may contain spaces, empty strings or non-UTF-8 bytes. Every argument after the command name is passed through, including later `--` and `--no-wait`. Options must come before the command.

The command inherits the working directory, environment, stdin, stdout, stderr and terminal. Pitlane adds one variable, `PITLANE_LANE_FD`, described under [Nested runs](#nested-runs). Pitlane writes nothing when the lane is free. When it has to wait, it prints `waiting` and `acquired` lines to stderr. The `waiting` line appears once the run has its place in the queue.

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

Pitlane creates the directory with mode 0700. It refuses to use the directory if it is a symlink, owned by another user, or writable by group or others. The lock file is created with mode 0600 and must be a regular file owned by the user. Waiters queue in `<state>/default.queue/`, which is checked like the state directory. It holds a `lock` file and one empty ticket file per waiter, with mode 0600. No command arguments or other metadata are written.

## Locking and recovery

The lane is a kernel advisory lock (`flock`) on a local filesystem. The kernel releases it whenever the holding process exits, so routine failures never leave a stale lock, and lock files are never deleted.

## Waiting order

Waiters are served in the order they registered. The kernel does not order `flock` waiters, and on Linux a newcomer can take a lane that was just released ahead of all of them, so Pitlane keeps its own queue:

- A run that finds the lane busy registers a ticket under a short queue lock. Its place is fixed when the ticket is created, and it prints `waiting` after that.
- Each waiter keeps its ticket locked. A waiter waits for the one just ahead of it, and only the first in line waits for the lane itself. It deletes its ticket once it holds the lane.
- A run that finds the lane free while others are queued does not take it. It queues behind them, or exits 75 with `--no-wait`.
- A ticket counts only while its lock is held. The kernel releases that lock when a waiter exits for any reason, including SIGKILL, so a cancelled waiter is skipped and never starts. No process IDs are involved, so PID reuse cannot keep a dead ticket alive. Abandoned tickets are deleted the next time the queue is read. Entries that are not tickets are ignored.
- The lane lock still decides who runs. The queue only decides who asks for it next, so a damaged or deleted queue can affect order but never lets two commands overlap.

A waiter that is stopped, for example with Ctrl-Z, keeps its place and holds up the waiters behind it until it continues or exits. Nested runs never queue. Runs from Pitlane versions without the queue ignore it, so they can still enter ahead of queued waiters.

Pitlane supervises the command. It holds the lock, runs the command as a child process and waits for it. The command inherits a copy of the lock descriptor. Both copies share one open file description, which owns the `flock`, so the lane stays held while either the supervisor or the command is alive. When the command exits, the supervisor unlocks the open file description before it exits itself. This releases the lane for every copy, so background processes that the command started and that inherited the descriptor do not keep the lane.

| Event | Outcome |
| --- | --- |
| Waiter receives SIGINT, SIGTERM or SIGKILL | The waiter exits by that signal and its command never starts. The waiters behind it keep their order |
| Command cannot be started | Exit 126 or 127. The lane is released |
| Ctrl-C, or SIGINT, SIGQUIT or SIGHUP to the process group | The command receives the signal from the terminal. The supervisor survives, waits for the command and reports its status |
| SIGTERM sent to the supervisor alone | Forwarded to the command. The supervisor waits for it and reports its status |
| A signal the caller ignores, as under `nohup` | It stays ignored for the supervisor and the command |
| SIGINT, SIGQUIT or SIGHUP sent to the supervisor alone | Not forwarded. The supervisor keeps waiting for the command |
| Supervisor killed abruptly, for example by SIGKILL, while the command runs | The command keeps the lane until it exits. Waiters keep waiting |

**Known limits.** These apply only after the supervisor has died abruptly, because the supervisor then cannot unlock:

- A command that closes inherited descriptors, as some daemons do, releases the lane early. A waiter can then start alongside it.
- Background processes that the command started keep the lane until they exit or close the descriptor, even after the command itself exits. Stopping them releases the lane. No lock file has to be deleted.

## Nested runs

A `pitlane run` started inside another one on the same lane runs its command at once, inside the outer run's turn. For example, a wrapped Make target can call a wrapped test script. The nested run neither waits nor releases the lane. `--no-wait` succeeds in a nested run, and output and exit status work as for any run.

Nested runs are validated against the active owner, never trusted from the environment alone:

- The owner sets `PITLANE_LANE_FD` to the number of the lock descriptor that its command inherits. The variable is internal, and commands should not read or set it.
- When the lane is busy, a run checks whether that number names a descriptor it inherited. The descriptor must be open on the same lock file and share the open file description of an owner whose command is still running. Only then does the run count as nested.
- The descriptor is the credential and the variable only names it. A variable copied into a process that did not inherit the descriptor, such as a saved environment or a new shell, grants nothing. Such a run waits like any other, even if it opens the lock file itself.
- The owner marks its descriptor stale before it releases the lane. A background process that kept the descriptor after its owner finished therefore queues behind a new owner like anyone else.
- When the lane is free, a run takes it normally whatever the variable says.

Nested runs share the owner's turn. Runs that the command starts in parallel, for example under `make -j`, do not wait for each other. Commands from other owners never overlap with them. A nested run that is still running in the background when the owner's command exits loses the lane like any other background process, so a waiter can start alongside it.

The variable holds only a descriptor number, so it has nothing secret to leak. Even so, future status output will not show it. Only the default lane exists today. Nesting across different lanes will be specified together with named lanes.

## Not yet implemented

`--timeout`, `--label`, `status`, `watch`, `doctor` and named lanes.
