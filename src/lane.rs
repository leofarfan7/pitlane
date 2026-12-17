//! Lane locks: one stable file per user and lane, held with a kernel advisory
//! lock (`flock` via `File::lock`). The kernel releases it when the holding
//! process exits for any reason, so no stale state needs cleaning up. Lock
//! files are never unlinked: removing one would let a newcomer lock a fresh
//! inode while the old holder still runs.

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::sys;

pub const DEFAULT_LANE: &str = "default";

pub enum Acquire {
    Held(File),
    Busy(File),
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

/// Opens the lane's lock file and tries to lock it without blocking.
pub fn try_acquire(dir: &Path, lane: &str) -> io::Result<Acquire> {
    let file = open_lock_file(&dir.join(format!("{lane}.lock")))?;
    match file.try_lock() {
        Ok(()) => Ok(Acquire::Held(file)),
        Err(TryLockError::WouldBlock) => Ok(Acquire::Busy(file)),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

fn open_lock_file(path: &Path) -> io::Result<File> {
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
