//! Runs the command as a child while this process keeps holding the lane.
//!
//! The command inherits the lock descriptor. Both descriptors share one open
//! file description, and the `flock` belongs to it, so the lane stays held
//! while either the supervisor or the command is alive. If the supervisor is
//! killed abruptly, the orphaned command keeps the lane until it exits.
//!
//! Background processes started by the command inherit the descriptor as
//! well. After the command exits, the supervisor unlocks the shared open
//! file description explicitly, which releases the lane for every copy, so
//! a leftover background process never keeps the lane. Residual limits: a
//! command that closes the descriptor does not keep the lane after the
//! supervisor dies, and if the supervisor dies, background processes holding
//! the descriptor keep the lane until they exit.
//!
//! The owner record (see `lane`) is lent and released the same way, so
//! `status` shows the owner exactly while the lane can still be held.
//!
//! A nested run has no lock of its own. It supervises its command the same
//! way inside its owner's turn and leaves the lane to that owner.
//!
//! Signals while the command runs:
//! - SIGINT, SIGQUIT, SIGHUP normally reach the whole foreground process
//!   group, so the command already receives them. The supervisor survives
//!   them and waits for the command, as shells do.
//! - SIGTERM is usually addressed to one process, so it is forwarded.
//! - Signals inherited as ignored stay ignored for both processes.

use std::ffi::{OsString, c_int};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering};

use crate::{lane, sys};

static CHILD_PID: AtomicI32 = AtomicI32::new(0);
static RECEIVED: AtomicI32 = AtomicI32::new(0);

extern "C" fn on_signal(sig: c_int) {
    RECEIVED.store(sig, Ordering::SeqCst);
    if sig == sys::SIGTERM {
        let pid = CHILD_PID.load(Ordering::SeqCst);
        if pid > 0 {
            sys::send(pid, sig);
        }
    }
}

pub enum Outcome {
    Exited(ExitStatus),
    /// The command could not be started; carries the exit code to use.
    NotStarted(u8),
}

/// Runs the command. `owned` is the lane when this process owns it, and
/// `None` for a nested run inside an ancestor's turn.
pub fn run(owned: Option<&lane::Owner>, program: &OsString, args: &[OsString]) -> Outcome {
    for sig in [sys::SIGINT, sys::SIGQUIT, sys::SIGHUP, sys::SIGTERM] {
        sys::handle_unless_ignored(sig, on_signal);
    }
    // A signal that arrived after acquiring the lane but before spawning
    // cancels the run instead of starting the command.
    let early = RECEIVED.load(Ordering::SeqCst);
    if early != 0 {
        sys::reraise(early);
        return Outcome::NotStarted(128 + early as u8);
    }

    let mut command = Command::new(program);
    command.args(args);
    if let Some(owner) = owned {
        let mut lanes = lane::enclosing_lanes();
        lanes.push(owner.lane.clone());
        command.env(lane::HELD_VAR, lanes.join(","));
        match lane::lend(owner) {
            Ok(fd) => command.env(lane::LANE_FD_VAR, fd),
            Err(err) => {
                eprintln!("pitlane: cannot pass the lane to the command: {err}");
                return Outcome::NotStarted(70);
            }
        };
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            let code = if err.kind() == std::io::ErrorKind::NotFound {
                127
            } else {
                126
            };
            eprintln!(
                "pitlane: cannot run {}: {err}",
                std::path::Path::new(program).display()
            );
            return Outcome::NotStarted(code);
        }
    };
    let pid = child.id() as i32;
    CHILD_PID.store(pid, Ordering::SeqCst);
    if RECEIVED.load(Ordering::SeqCst) == sys::SIGTERM {
        sys::send(pid, sys::SIGTERM);
    }

    // std retries the wait on EINTR, so handled signals do not end it early.
    match child.wait() {
        Ok(status) => {
            // Release before exiting so copies of the descriptor left in
            // background processes do not keep the lane.
            if let Some(Err(err)) = owned.map(lane::release) {
                eprintln!("pitlane: cannot release the lane: {err}");
            }
            Outcome::Exited(status)
        }
        Err(err) => {
            // The command may still be running; its copy keeps the lane.
            eprintln!("pitlane: lost track of the command: {err}");
            Outcome::NotStarted(70)
        }
    }
}

/// Converts the command's status into ours, re-raising a fatal signal so the
/// caller sees the same termination.
pub fn exit_like(status: ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return code as u8;
    }
    let sig = status.signal().unwrap_or(0);
    sys::reraise(sig);
    128u8.wrapping_add(sig as u8)
}
