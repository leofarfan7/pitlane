//! Lane locks: one stable file per user and lane, held with a kernel advisory
//! lock (`flock` via `File::lock`). The kernel releases it when the holding
//! process exits for any reason, so no stale state needs cleaning up. Lock
//! files are never unlinked: removing one would let a newcomer lock a fresh
//! inode while the old holder still runs.
//!
//! Nested runs. The owner lends its lock descriptor to the command and names
//! it in `PITLANE_LANE_FD`. A `pitlane run` that finds the lane busy checks
//! whether that descriptor shares the open file description of an active
//! owner of the same lock file. If so, it runs inside the owner's turn
//! without locking. The descriptor itself is the credential: the variable
//! only names it, so a copied variable grants nothing to a process that did
//! not inherit the descriptor.
//!
//! "Active" is recorded in the open file description's file offset, which
//! every copy of the descriptor shares and no other open of the file sees.
//! The owner sets it before lending and resets it before unlocking, so a
//! descriptor kept by a background process after its owner finished is
//! recognized as stale and its holder queues like anyone else.

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Seek, SeekFrom};
use std::os::fd::{AsRawFd, BorrowedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::{queue, sys};

pub const DEFAULT_LANE: &str = "default";

/// Names the lock descriptor lent to the command. Internal to Pitlane.
pub const LANE_FD_VAR: &str = "PITLANE_LANE_FD";

/// File offset that marks an open file description as lent by an active
/// owner. Lock files stay empty, so no read or write moves it.
const LENT_OFFSET: u64 = 1;

pub enum Acquire {
    Held(File),
    Busy(File),
    /// The lane is held by an owner whose descriptor this process inherited.
    Nested,
}

/// Resolves the state directory. `PITLANE_STATE_DIR` overrides the default
/// `$HOME/.local/state/pitlane`. XDG variables are deliberately ignored: they
/// are often unset in agent sandboxes, cron and SSH sessions, and every
/// participant must resolve the same path to share a lane.
pub fn state_dir() -> io::Result<PathBuf> {
    let (dir, source) = match std::env::var_os("PITLANE_STATE_DIR") {
        Some(dir) => (PathBuf::from(dir), "PITLANE_STATE_DIR"),
        None => match std::env::var_os("HOME") {
            Some(home) => (Path::new(&home).join(".local/state/pitlane"), "HOME"),
            None => return Err(invalid("HOME is not set")),
        },
    };
    if !dir.is_absolute() {
        return Err(invalid(&format!("{source} must be an absolute path")));
    }
    Ok(dir)
}

/// Creates the state directory if needed and verifies it is a real directory
/// owned by this user and not writable by anyone else.
pub fn prepare_state_dir(dir: &Path) -> io::Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
        _ => {}
    }
    let meta = fs::symlink_metadata(dir)?;
    if !meta.file_type().is_dir() {
        return Err(invalid("not a directory (symlinks are refused)"));
    }
    if meta.uid() != sys::current_uid() {
        return Err(invalid("owned by another user"));
    }
    if meta.mode() & 0o022 != 0 {
        return Err(invalid("writable by other users; expected mode 0700"));
    }
    Ok(())
}

/// Opens the lane's lock file and tries to lock it without blocking. A busy
/// lane held by an owner this process descends from is reported as nested.
/// A free lane with queued waiters is reported busy, so newcomers queue
/// behind them (see `queue`).
pub fn try_acquire(dir: &Path, lane: &str) -> io::Result<Acquire> {
    let file = open_lock_file(&dir.join(format!("{lane}.lock")))?;
    match file.try_lock() {
        // Checked while holding the lane: a waiter that registers later is
        // behind this run anyway.
        Ok(()) if queue::has_waiters(dir, lane)? => {
            file.unlock()?;
            Ok(Acquire::Busy(file))
        }
        Ok(()) => Ok(Acquire::Held(file)),
        // The kernel lock decides first: an inherited descriptor is only
        // considered while someone holds the lane, never to take a free one.
        Err(TryLockError::WouldBlock) if inherited_from_owner(&file) => Ok(Acquire::Nested),
        Err(TryLockError::WouldBlock) => Ok(Acquire::Busy(file)),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// Prepares a held lock to be inherited by the command. Returns the value
/// for `LANE_FD_VAR`.
pub fn lend(file: &File) -> io::Result<String> {
    sys::inherit_on_exec(file.as_raw_fd())?;
    (&*file).seek(SeekFrom::Start(LENT_OFFSET))?;
    Ok(file.as_raw_fd().to_string())
}

/// Ends the owner's turn for every copy of the descriptor. Copies left in
/// background processes become stale before the lane is unlocked.
pub fn release(file: &File) -> io::Result<()> {
    let unmarked = (&*file).seek(SeekFrom::Start(0)).map(drop);
    let unlocked = file.unlock();
    unmarked.and(unlocked)
}

/// Whether `LANE_FD_VAR` names a descriptor of this process that shares the
/// open file description of an active owner of `lock`'s file.
fn inherited_from_owner(lock: &File) -> bool {
    let Some(fd) = std::env::var_os(LANE_FD_VAR)
        .and_then(|value| value.to_str()?.parse::<RawFd>().ok())
        .filter(|fd| *fd >= 0 && sys::is_open(*fd))
    else {
        return false;
    };
    // SAFETY: the descriptor is open, and it is borrowed only to duplicate
    // it. The duplicate shares the open file description and its offset.
    let Ok(inherited) = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned() else {
        return false;
    };
    let inherited = File::from(inherited);
    let (Ok(theirs), Ok(ours)) = (inherited.metadata(), lock.metadata()) else {
        return false;
    };
    (theirs.dev(), theirs.ino()) == (ours.dev(), ours.ino())
        && (&inherited).stream_position().ok() == Some(LENT_OFFSET)
}

pub fn open_lock_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    // Compare the opened inode with the path's own entry so a symlink or a
    // swapped file cannot redirect the lock.
    let opened = file.metadata()?;
    let entry = fs::symlink_metadata(path)?;
    if !entry.file_type().is_file() || (entry.dev(), entry.ino()) != (opened.dev(), opened.ino()) {
        return Err(invalid("lock file is not a regular file"));
    }
    if opened.uid() != sys::current_uid() {
        return Err(invalid("lock file is owned by another user"));
    }
    Ok(file)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
