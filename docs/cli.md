# CLI contract (development preview)

This file describes what the current binary does. Integration tests in `tests/run.rs` establish this behavior. The [roadmap](roadmap.md) describes planned work.

## `pitlane run`

```text
pitlane run [--lane <name>] [--label <text>] [--no-wait | --timeout <duration>] [--] <command> [args...]
pitlane -- <command> [args...]
```

Runs `<command>` once its lane is free, the `default` lane unless `--lane` is given. Pitlane does not use a shell. It executes the argument vector directly, and a bare command name is resolved through `PATH`. Arguments may contain spaces, empty strings or non-UTF-8 bytes. Every argument after the command name is passed through, including later `--` and `--no-wait`. Options must come before the command. Options that take a value accept `--name value` and `--name=value`. The short form takes no options.

| Option | Effect |
| --- | --- |
| `--lane <name>` | Use a [named lane](#named-lanes) instead of `default` |
| `--label <text>` | The name `status` shows for this run. Defaults to the program's base name, without arguments. Control characters are replaced with `?` and the label is cut to 64 characters |
| `--no-wait` | Exit 75 at once if the lane is busy, without starting the command |
| `--timeout <duration>` | Exit 75 if the lane is not acquired within the duration. It bounds only the time spent waiting, never the command. `0` behaves like `--no-wait`. Cannot be combined with `--no-wait` |

A duration is a whole number with an optional unit: `ms`, `s` (the default), `m` or `h`, such as `90`, `250ms` or `5m`. The deadline uses a monotonic clock and starts when Pitlane starts. Initial queue inspection, registration, rechecks and handoff share one deadline. A busy queue lock also counts as busy for `--no-wait` and `--timeout 0`, even on an idle lane.

The command inherits the working directory, environment, stdin, stdout, stderr and terminal. Pitlane adds `PITLANE_LANE_FD` and `PITLANE_HELD_LANES`, described under [Nested runs](#nested-runs). The command also inherits two open descriptors, for the lane lock and the owner record. Pitlane writes nothing to the terminal when the lane is free. When it has to wait, it prints `waiting` and `acquired` lines to stderr, or a `timed out` line. The `waiting` line appears once the run has its place in the queue. On a terminal, a run that waits also sets the [title](#terminal-title).

### Exit status

| Status | Meaning |
| --- | --- |
| Command's code | The command ran and exited normally |
| Command's signal | The command was killed by a signal. Pitlane re-raises the same signal so the caller sees the same termination |
| 2 | Usage error. No command was started |
| 70 | The lane could not be used, for example because the state directory is unsafe |
| 75 | The lane was busy with `--no-wait`, an enclosing turn could not be verified, or the lane was not acquired before `--timeout`. No command was started |
| 126 | The command was found but could not be executed |
| 127 | The command was not found |

A command can itself exit with any of these codes, including 75. Scripts that must distinguish the cases should check stderr or avoid `--no-wait` and `--timeout`.

A run that times out leaves the queue exactly like a waiter that is killed: its place is released, the waiters behind it keep their order and its command never starts.

## `pitlane status`

```text
pitlane status [--lane <name>] [--json]
```

Shows who holds a lane and who waits for it, in order:

```text
Pitlane • default

RUNNING
● Back end   api        01:42

WAITING
1 pnpm       web        00:38
2 cargo      payments   00:12
```

Each row shows the label, the base name of the working directory and the time spent running or waiting, as MM:SS or H:MM:SS. `none` stands for an empty section, and `-` for a missing value. Status exits 0 whether the lane is free or busy, and 70 if the state directory is unsafe.

Status is read-only. It never takes the lane, creates no files or directories, and leaves the queue as it is. A missing state directory reads as an idle lane. Status is a snapshot. Just after a handoff the new owner can be missing for a moment, before it has written its record.

### JSON

`--json` prints one line of JSON. Scripts and agents can rely on this format. Fields may be added within the same `schema` version, and other changes increase it.

```json
{"schema":1,"lane":"default","running":{"label":"Back end","directory":"api","pid":4242,"since":1766000000,"elapsed_seconds":102},"waiting":[{"position":1,"label":"pnpm","directory":"web","pid":4250,"since":1766000064,"elapsed_seconds":38}]}
```

| Field | Meaning |
| --- | --- |
| `schema` | Format version, currently 1 |
| `lane` | Lane name |
| `running` | The owner, or `null` when the lane is free |
| `waiting` | Waiters in the order they will run. Empty when nobody waits |
| `position` | 1 for the next waiter. Only in `waiting` |
| `label`, `directory` | Strings, possibly empty |
| `pid` | Process ID of the `pitlane run` process, or `null` if unknown. If that process was killed while its command runs, the ID can belong to a process that has exited |
| `since` | Unix time in seconds when the run took the lane or started waiting, or `null` |
| `elapsed_seconds` | Seconds since `since`, or `null` |

## `pitlane watch`

```text
pitlane watch [--lane <name>] [--interval <duration>]
```

On an interactive terminal, watch opens a separate screen and restores your shell when you exit. It refreshes every second or every `--interval`. It also shows the lane in the [terminal title](#terminal-title). The top row names the lane. The running job shows elapsed time and the numbered queue shows time spent waiting. Narrow windows shorten labels and can hide directory names. Use `pitlane status` for the full list.

Click a job to inspect its label, directory name, PID and timing. Press Enter to inspect the first job. In the detail view, use ↑ or ↓ to browse jobs and click the panel or press Enter to go back. The view returns to the list when the selected process leaves the lane.

Scroll with the wheel, ↑ and ↓ or `k` and `j`. Press `g` for the first waiter. Click the footer controls or press `r` to refresh and `q` to quit. Ctrl-C also exits, including when stdin is redirected. Quitting watch leaves jobs alone.

Mouse input requires a terminal with SGR mouse reporting. Run `PITLANE_MOUSE=0 pitlane watch` to keep normal terminal text selection. Set `NO_COLOR=1` for a monochrome dashboard.

With redirected stdout or `TERM=dumb`, watch prints plain snapshots separated by blank lines without escape sequences. Watch reads like `status` and exits 0 when its output is closed.

## Terminal title

Terminals that show the title in their tabs, such as Warp, iTerm2 and Ghostty, show the lane at a glance:

| Title | Meaning |
| --- | --- |
| `▞▞ Pitlane` | `watch`, and the lane is free |
| `▞▞ Api › Build 01:42 +2` | `watch`, and `build` from the `api` directory is running with two waiters |
| `▞▞ Web › Tests #2` | `run` is waiting, second in line |
| `▞▞ Web › Tests` | `run` waited and now holds the lane |

A lane other than `default` is added at the end, as in `▞▞ Pitlane · cpu`. An all-lowercase label or directory name is capitalized, and a directory name is cut to 16 characters. Titles hold nothing else from the command, so its arguments never appear. `status` and its JSON are unchanged.

`run` leaves the title alone when the lane is free. After a wait it sets the title for the last time just before the command starts, so the command can set its own. Pitlane does not restore the previous title. Most shells set it again at the next prompt.

Titles use the OSC 0 escape sequence, on stdout for `watch` and stderr for `run`. None is written if that stream is not a terminal, if Pitlane runs in the background, if `TERM` is `dumb`, or if `PITLANE_NO_TITLE` is set to a non-empty value.

## `pitlane doctor`

```text
pitlane doctor
```

Checks the installation and prints one finding per line, prefixed with `ok:`, `warning:` or `problem:`:

- The version and the path of this executable.
- Which `pitlane` each shell resolves through `PATH`. A different program first on `PATH` is a warning, because commands wrapped with it would not take turns. Other copies further down are listed. Doctor never runs them.
- The state directory, where its path came from and whether it is private.
- Each lane in the state directory, whether its lock file is safe, and its owner and number of waiters.

Doctor is read-only in the same way as `status`. It never takes a lane and creates nothing. It exits 1 if it found a problem and 0 otherwise, even with warnings.

## Named lanes

Lanes are independent. Runs on the same lane take turns, and runs on different lanes can overlap. Keep heavy work on the default lane unless separate lanes are intentional, and use the same names in every participating project.

A lane name has 1 to 32 characters: lowercase ASCII letters, digits, `-` and `_`, starting with a letter or digit. Other names are usage errors. Names never contain `.` or `/`, so each one maps to its own files in the state directory.

## Lane location and privacy

There is one lock file per user and lane: `<state>/<lane>.lock`, such as `<state>/default.lock`. The state directory is `$HOME/.local/state/pitlane` on both macOS and Linux, or `PITLANE_STATE_DIR` if set, which must be an absolute path. XDG variables are deliberately ignored. They are often unset in agent sandboxes, cron jobs and SSH sessions, and every participant must resolve the same path. `pitlane doctor` prints the location in use.

Pitlane creates the directory with mode 0700. It refuses to use the directory if it is a symlink, owned by another user, or writable by group or others. The lock file is created with mode 0600 and must be a regular file owned by the user. Waiters queue in `<state>/<lane>.queue/`, which is checked like the state directory. It holds a `lock` file and one ticket file per waiter.

The owner of a lane writes `<state>/<lane>.owner`. Each ticket and the owner file hold a short record for `status`: the label, the base name of the working directory, a process ID and a start time. All files have mode 0600. Command arguments, the environment and `PITLANE_LANE_FD` are never written. A label defaults to the program's base name, so a program path is not stored either. Pass `--label` to show a generic name instead.

The owner file is written to a temporary file and renamed into place. The record counts as current only while its file is locked. The run holds that lock and its command inherits it, like the lane itself, so a stale record is never shown and never has to be deleted.

## Locking and recovery

The lane is a kernel advisory lock (`flock`) on a local filesystem. The kernel releases it whenever the holding process exits, so routine failures never leave a stale lock, and lock files are never deleted.

## Waiting order

Waiters are served in the order they registered. The kernel does not order `flock` waiters, and on Linux a newcomer can take a lane that was just released ahead of all of them, so Pitlane keeps its own queue:

- A run that finds the lane busy registers a ticket under a short queue lock. Writing the ticket's record is part of registration. Its place is fixed when the ticket is created, and it prints `waiting` after that.
- Each waiter keeps its ticket locked. A waiter waits for the one just ahead of it, and only the first in line waits for the lane itself. It deletes its ticket once it holds the lane.
- A run that finds the lane free while others are queued does not take it. It queues behind them, or exits 75 with `--no-wait`.
- A ticket counts only while its lock is held. The kernel releases that lock when a waiter exits for any reason, including SIGKILL, so a cancelled waiter is skipped and never starts. No process IDs are involved, so PID reuse cannot keep a dead ticket alive. Abandoned tickets are deleted the next time the queue is read. Entries that are not tickets are ignored.
- The lane lock still decides who runs. The queue only decides who asks for it next, so a damaged or deleted queue can affect order but never lets two commands overlap.

A waiter that is stopped, for example with Ctrl-Z, keeps its place and holds up the waiters behind it until it continues or exits. Nested runs never queue. Runs from Pitlane versions without the queue ignore it, so they can still enter ahead of queued waiters.

Pitlane supervises the command. It holds the lock, runs the command as a child process and waits for it. The command inherits a copy of the lock descriptor. Both copies share one open file description, which owns the `flock`, so the lane stays held while either the supervisor or the command is alive. When the command exits, the supervisor unlocks the open file description before it exits itself. This releases the lane for every copy, so background processes that the command started and that inherited the descriptor do not keep the lane.

| Event | Outcome |
| --- | --- |
| Waiter receives SIGINT, SIGTERM or SIGKILL | The waiter exits by that signal and its command never starts. The waiters behind it keep their order |
| `--timeout` expires while waiting | Exit 75. The command never starts, and the waiters behind it keep their order |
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

- The owner sets `PITLANE_LANE_FD` to the number of the lock descriptor that its command inherits, added to the numbers of any enclosing owners on other lanes. Launchers that close descriptors must explicitly forward these numbers unchanged.
- When the lane is busy, a run checks whether one of those numbers names a descriptor it inherited. The descriptor must be open on the same lock file and share the open file description of an owner whose command is still running. Only then does the run count as nested.
- The descriptor is the credential and the variable only names it. A variable copied into a process that did not inherit the descriptor, such as a saved environment or a new shell, grants nothing.
- The owner marks its descriptor stale before it releases the lane. A stale descriptor cannot bypass another owner.
- When the lane is free, a run takes it normally whatever the variable says.

Nested runs share the owner's turn. Runs that the command starts in parallel, for example under `make -j`, do not wait for each other. Commands from other owners never overlap with them. A nested run that is still running in the background when the owner's command exits loses the lane like any other background process, so a waiter can start alongside it.

The variable holds only descriptor numbers, so it has nothing secret to leak. Even so, records and status output never include it.

### Launchers that close descriptors

Wrap the outer foreground command once when possible. For an intentional nested run from inside a wrapped Python process, preserve the lane descriptors with `pass_fds`.

```python
import os, subprocess
fds = tuple(map(int, os.environ["PITLANE_LANE_FD"].split(",")))
subprocess.run(["pitlane", "run", "--", "true"], pass_fds=fds, check=True)
```

In Node, map each inherited descriptor to the same child slot.

```js
const stdio = ['inherit', 'inherit', 'inherit']
for (const fd of process.env.PITLANE_LANE_FD.split(',').map(Number)) {
  stdio[fd] = fd
}
require('node:child_process').spawn('pitlane', ['run', '--', 'true'], {stdio})
```

`PITLANE_HELD_LANES` lists enclosing lane names. If a listed lane is busy and no valid descriptor proves nesting, Pitlane exits 75 with a diagnostic before queueing. A copied or stale hint can also cause this refusal, including across state directories. Start independent work from a fresh shell. Never clear the hint to retry inside the same turn. If a launcher strips the environment too, or the outer binary predates this hint, Pitlane cannot detect self-wait. Use a single outer wrapper or bound the inner wait with `--timeout`. Forwarding only the lane descriptor does not keep the display record alive after both its holders die.

### Nesting across lanes

`PITLANE_LANE_FD` lists one descriptor per enclosing owner, separated by commas, with the innermost last. A run on another lane inside an owner's command acquires that lane normally, waiting or queueing if it is busy, and adds its own descriptor to the list. A run nested further in on any enclosing lane still shares that lane's turn. For example, `default`, then `cpu`, then `default` again does not deadlock. Up to 16 enclosing lanes are recognized.

Pitlane does not detect deadlocks between owners. If one owner holds `a` and waits for `b` while another holds `b` and waits for `a`, both wait forever. Take lanes in the same order everywhere, or bound the inner wait with `--timeout`.

The command also inherits the descriptor of the owner record, so `status` keeps showing an owner whose supervisor was killed while its command still runs.
