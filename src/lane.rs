//! Lane locks: one stable file per user and lane, held with a kernel advisory
//! lock (`flock` via `File::lock`). The kernel releases it when the holding
//! process exits for any reason, so no stale state needs cleaning up. Lock
//! files are never unlinked: removing one would let a newcomer lock a fresh
//! inode while the old holder still runs.
//!
//! Nested runs. The owner lends its lock descriptor to the command and adds
//! its number to `PITLANE_LANE_FD`, a comma-separated list that keeps the
//! descriptors of owners on other lanes further out. A `pitlane run` that
//! finds the lane busy checks whether one of those descriptors shares the
//! open file description of an active owner of the same lock file. If so, it runs inside the owner's turn
//! without locking. The descriptor itself is the credential: the variable
//! only names it, so a copied variable grants nothing to a process that did
//! not inherit the descriptor.
//!
//! "Active" is recorded in the open file description's file offset, which
//! every copy of the descriptor shares and no other open of the file sees.
//! The owner sets it before lending and resets it before unlocking, so a
//! descriptor kept by a background process after its owner finished is
//! recognized as stale. An enclosing lane hint can prevent a self-wait
//! if a launcher drops the descriptor, but never authorizes a nested run.
//!
//! The owner also publishes `<lane>.owner`, a display record for `status`.
//! The record file is locked through its own descriptor, which the command
//! inherits like the lane's, so the record counts as current exactly while
//! the owner or its command can still hold the lane. A record whose lock can
//! be taken is stale and is ignored.

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, BorrowedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::record::Record;
use crate::{queue, sys};

pub const DEFAULT_LANE: &str = "default";
const MAX_NAME: usize = 32;
/// Most descriptors kept in `LANE_FD_VAR`, which bounds the nesting depth
/// across lanes that is recognized.
const MAX_LENT: usize = 16;

/// Names the lock descriptor lent to the command. Internal to Pitlane.
pub const LANE_FD_VAR: &str = "PITLANE_LANE_FD";
pub const HELD_VAR: &str = "PITLANE_HELD_LANES";

// Hints can prevent a self-wait, but can never confer ownership.
pub fn enclosing_lanes() -> Vec<String> {
    std::env::var(HELD_VAR)
        .unwrap_or_default()
        .split(',')
        .filter(|name| validate_name(name).is_ok())
        .map(String::from)
        .collect()
}

/// File offset that marks an open file description as lent by an active
/// owner. Lock files stay empty, so no read or write moves it.
const LENT_OFFSET: u64 = 1;

/// A lane held by this process, and the record that shows it in `status`.
pub struct Owner {
    pub lane: String,
    pub lock: File,
    pub record: Option<File>,
}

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

/// Lane names are 1 to 32 lowercase ASCII letters, digits, `-` or `_`,
/// starting with a letter or digit. They never contain `.` or `/`, so a name
/// maps to exactly one set of files in the state directory.
pub fn validate_name(name: &str) -> Result<(), String> {
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME
        && name.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || (i > 0 && (b == b'-' || b == b'_'))
        });
    if valid {
        Ok(())
    } else {
        Err(format!(
            "invalid lane name {name:?}: use 1 to {MAX_NAME} lowercase letters, digits, - or _, starting with a letter or digit"
        ))
    }
}

/// Creates the state directory if needed and verifies it with `check_dir`.
pub fn prepare_state_dir(dir: &Path) -> io::Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
        _ => {}
    }
    check_dir(dir)
}

/// Verifies that an existing directory is a real directory owned by this
/// user and not writable by anyone else. Creates nothing.
pub fn check_dir(dir: &Path) -> io::Result<()> {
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
        Ok(()) if !queue::immediately_clear(dir, lane)? => {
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

/// Prepares a held lane to be inherited by the command. Returns the value
/// for `LANE_FD_VAR`: the inherited list with this lane's descriptor added.
pub fn lend(owner: &Owner) -> io::Result<String> {
    let file = &owner.lock;
    sys::inherit_on_exec(file.as_raw_fd())?;
    if let Some(record) = &owner.record {
        sys::inherit_on_exec(record.as_raw_fd())?;
    }
    (&*file).seek(SeekFrom::Start(LENT_OFFSET))?;
    let mut fds = inherited_fds();
    fds.push(file.as_raw_fd());
    let keep = fds.len().saturating_sub(MAX_LENT);
    let fds: Vec<String> = fds[keep..].iter().map(RawFd::to_string).collect();
    Ok(fds.join(","))
}

/// Ends the owner's turn for every copy of the descriptors. Copies left in
/// background processes become stale before the lane is unlocked.
pub fn release(owner: &Owner) -> io::Result<()> {
    if let Some(record) = &owner.record {
        let _ = record.unlock();
    }
    let file = &owner.lock;
    let unmarked = (&*file).seek(SeekFrom::Start(0)).map(drop);
    let unlocked = file.unlock();
    unmarked.and(unlocked)
}

/// Writes the owner record for a held lane and returns its file, locked.
/// The record is written to a private temporary file and renamed into
/// place, so readers see either the previous record or the whole new one.
pub fn publish_owner(dir: &Path, lane: &str, record: &Record) -> io::Result<File> {
    let path = dir.join(format!("{lane}.owner"));
    let temp = dir.join(format!(".{lane}.owner.{}", std::process::id()));
    // Left over only if a process with the same PID died while publishing.
    match fs::remove_file(&temp) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.try_lock().map_err(io::Error::from)?;
        file.write_all(record.encode().as_bytes())?;
        fs::rename(&temp, &path)?;
        Ok(file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Reads the current owner record of a lane, if any. Missing, stale and
/// malformed records all read as no record.
pub fn read_owner(dir: &Path, lane: &str) -> io::Result<Option<Record>> {
    let Ok(file) = open_existing(&dir.join(format!("{lane}.owner"))) else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(None),
        Err(TryLockError::WouldBlock) => Ok(Some(Record::read_from(&file))),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// Opens an existing regular file for reading. Symlinks and other file types
/// are refused, and so is a file swapped between the check and the open.
pub fn open_existing(path: &Path) -> io::Result<File> {
    let entry = fs::symlink_metadata(path)?;
    if !entry.file_type().is_file() {
        return Err(invalid("not a regular file"));
    }
    let file = File::open(path)?;
    let opened = file.metadata()?;
    if opened.uid() != sys::current_uid() {
        return Err(invalid("file is owned by another user"));
    }
    if (opened.dev(), opened.ino()) != (entry.dev(), entry.ino()) {
        return Err(invalid("file was replaced"));
    }
    Ok(file)
}

/// The open descriptors listed in `LANE_FD_VAR`. Malformed entries are
/// skipped.
fn inherited_fds() -> Vec<RawFd> {
    let Some(value) = std::env::var_os(LANE_FD_VAR) else {
        return Vec::new();
    };
    let Some(value) = value.to_str() else {
        return Vec::new();
    };
    value
        .split(',')
        .filter_map(|fd| fd.parse::<RawFd>().ok())
        .filter(|fd| *fd >= 0 && sys::is_open(*fd))
        .collect()
}

/// Whether `LANE_FD_VAR` names a descriptor of this process that shares the
/// open file description of an active owner of `lock`'s file.
fn inherited_from_owner(lock: &File) -> bool {
    inherited_fds()
        .into_iter()
        .any(|fd| lent_by_owner(fd, lock))
}

fn lent_by_owner(fd: RawFd, lock: &File) -> bool {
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
    // Exclusive creation never follows a dangling symlink. Reopen an
    // existing regular file without create so a swap cannot create a target.
    let mut options = OpenOptions::new();
    options.read(true).write(true).mode(0o600);
    let file = match options.create_new(true).open(path) {
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            if !fs::symlink_metadata(path)?.is_file() {
                return Err(invalid("lock file is not a regular file"));
            }
            options.create_new(false).open(path)?
        }
        result => result?,
    };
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
