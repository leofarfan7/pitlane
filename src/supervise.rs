//! Runs the command as a child while this process keeps holding the lane.
//!
//! The lock descriptor is close-on-exec, so the command and its descendants
//! never hold the lane themselves; the lane is released exactly when this
//! supervisor exits. Known limit: if the supervisor is killed abruptly
//! (SIGKILL, crash), the kernel releases the lane while the command may keep
//! running, and a waiter can then overlap with it.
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

use crate::sys;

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

pub fn run(program: &OsString, args: &[OsString]) -> Outcome {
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

    let mut child = match Command::new(program).args(args).spawn() {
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
        Ok(status) => Outcome::Exited(status),
        Err(err) => {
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
