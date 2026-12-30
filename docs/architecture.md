# How a turn works

Follow `src/main.rs` from argument parsing to the [CLI contract](cli.md). Commands run directly with inherited streams. There is no daemon.

1. **Admission.** `lane.rs` opens a stable per-user, per-lane file in private local state. The kernel lock determines ownership. Never unlink the file. A replacement inode would allow simultaneous owners.
2. **Ordering.** `queue.rs` serializes registration with a short queue lock. Live, locked tickets define FIFO order. Each waiter waits behind its predecessor, then for the lane. New arrivals yield to existing tickets. Cancellation drops the ticket lock. Writers prune abandoned tickets without trusting PIDs. A monotonic deadline bounds admission through handoff.
3. **Nesting.** A child inherits the open lock descriptor. Pitlane checks the lane file and active shared file offset before reusing a turn. A lane name hint can prevent a self-wait if a launcher drops the descriptor. Losing both signals can deadlock. Concurrent descendants share a turn and different lanes need a consistent acquisition order.
4. **Supervision.** `supervise.rs` waits for the foreground child, forwards TERM, lets foreground group signals reach the child and reproduces its status or signal. Normal completion explicitly unlocks shared descriptors. After supervisor death an inherited descriptor can protect a surviving child or delay recovery in descendants. A child that closed it early loses that protection.
5. **Observation.** `record.rs` encodes display metadata. `status.rs` reads locked owner and ticket records. A handoff can briefly lack a record. Status exposes a label, directory basename, PID and timing, so use generic labels. Arguments and descriptor credentials stay out of public records. `title.rs` shows the same records in the terminal title. A waiter refreshes its position on a thread that only lists tickets and takes no lock. The thread is stopped before the command starts.

The watch dashboard uses `libc` for platform-specific terminal settings, input polling and window dimensions, and `unicode-width` to fit labels in terminal cells. Neither adds a runtime service. The screen guard restores input and cursor state before propagating interrupts. Only display records feed the dashboard. Running jobs and queue files use the same protocol as 0.1.0.

See `tests/run.rs` for subprocess behavior and `tests/contract.py` for release binary checks. Use isolated temporary state even when reproducing a crash.
