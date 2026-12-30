//! The few libc calls std does not expose.
//!
//! These process and descriptor calls are declared directly. Every type and
//! constant used here has the same value on macOS and Linux (glibc and musl).
//! `signal()` is used rather than `sigaction()` because its struct layout
//! differs per platform; on all supported targets `signal()` installs a
//! persistent handler with `SA_RESTART`.

use std::ffi::c_int;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, RawFd};

pub const SIGHUP: c_int = 1;
pub const SIGINT: c_int = 2;
pub const SIGQUIT: c_int = 3;
const SIGKILL: c_int = 9;
pub const SIGTERM: c_int = 15;

const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;
const SIG_ERR: usize = usize::MAX;

const F_GETFD: c_int = 1;
const F_SETFD: c_int = 2;
const FD_CLOEXEC: c_int = 1;

unsafe extern "C" {
    fn getuid() -> u32;
    fn getpid() -> i32;
    fn getpgrp() -> i32;
    fn tcgetpgrp(fd: c_int) -> i32;
    fn kill(pid: i32, sig: c_int) -> c_int;
    fn signal(signum: c_int, handler: usize) -> usize;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

pub fn current_uid() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { getuid() }
}

/// Sends `sig` to `pid`. Async-signal-safe.
pub fn send(pid: i32, sig: c_int) {
    // SAFETY: kill has no memory-safety preconditions.
    unsafe {
        kill(pid, sig);
    }
}

/// Reports whether `fd` is an open descriptor in this process.
pub fn is_open(fd: RawFd) -> bool {
    // SAFETY: F_GETFD only inspects the descriptor table; no memory is passed.
    unsafe { fcntl(fd, F_GETFD) != -1 }
}

/// Reports whether this process is in the foreground job of terminal `fd`.
/// False if `fd` is not its controlling terminal.
pub fn in_foreground(fd: BorrowedFd) -> bool {
    // SAFETY: both calls only query process groups; no memory is passed.
    unsafe { tcgetpgrp(fd.as_raw_fd()) == getpgrp() }
}

/// Clears close-on-exec on `fd` so that commands started afterwards inherit it.
pub fn inherit_on_exec(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor the caller owns; no memory is passed.
    unsafe {
        let flags = fcntl(fd, F_GETFD);
        if flags == -1 || fcntl(fd, F_SETFD, flags & !FD_CLOEXEC) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Installs `handler` for `sig` unless the signal is inherited as ignored, in
/// which case it stays ignored (as under nohup) so the command inherits that.
pub fn handle_unless_ignored(sig: c_int, handler: extern "C" fn(c_int)) {
    // SAFETY: the handler only touches atomics and calls kill, both
    // async-signal-safe.
    unsafe {
        let previous = signal(sig, handler as usize);
        if previous == SIG_IGN {
            signal(sig, SIG_IGN);
        }
    }
}

/// Terminates this process with the same signal that ended the command, so
/// shells observe the same status. Returns only if the signal did not kill us.
pub fn reraise(sig: c_int) {
    // SAFETY: restoring the default disposition and signalling ourselves.
    unsafe {
        // SIGKILL always has its default action and rejects signal().
        if sig == SIGKILL || signal(sig, SIG_DFL) != SIG_ERR {
            kill(getpid(), sig);
        }
    }
}
