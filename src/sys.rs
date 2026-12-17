//! The few libc calls std does not expose.
//!
//! Declared directly instead of adding the `libc` crate. Every type and
//! constant used here has the same value on macOS and Linux (glibc and musl).
//! `signal()` is used rather than `sigaction()` because its struct layout
//! differs per platform; on all supported targets `signal()` installs a
//! persistent handler with `SA_RESTART`.

use std::ffi::c_int;

pub const SIGHUP: c_int = 1;
pub const SIGINT: c_int = 2;
pub const SIGQUIT: c_int = 3;
pub const SIGTERM: c_int = 15;

const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;
const SIG_ERR: usize = usize::MAX;

unsafe extern "C" {
    fn getuid() -> u32;
    fn getpid() -> i32;
    fn kill(pid: i32, sig: c_int) -> c_int;
    fn signal(signum: c_int, handler: usize) -> usize;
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
        if signal(sig, SIG_DFL) != SIG_ERR {
            kill(getpid(), sig);
        }
    }
}
