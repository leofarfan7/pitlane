//! FIFO order for the waiters of a lane.
//!
//! The kernel does not order `flock` waiters: Linux wakes them all to race,
//! and a newcomer can take a lane that was just released before any of them
//! runs. Waiters therefore register in `<state>/<lane>.queue/`:
//!
//! - `lock` is the queue lock. It is held only briefly, never while waiting,
//!   and every read or change of the queue happens under it.
//! - Each waiter creates `<seq>.ticket`, an empty file, and keeps it locked
//!   until it holds the lane. `seq` is one more than the highest sequence
//!   number present, so order is fixed by completed registration and creating
//!   the file publishes it atomically.
//!
//! A ticket is live while its lock is held. The kernel drops the lock when
//! the waiter exits for any reason, so liveness needs no PID and survives PID
//! reuse. Tickets whose lock can be taken are abandoned and deleted when the
//! queue is next read. Entries that are not regular files named `<digits>.ticket`
//! are ignored and left alone.
//!
//! A waiter blocks on the lock of the live ticket just ahead of it. When that
//! one is released, it reads the queue again. With nobody ahead it blocks on
//! the lane, then deletes its ticket. A newcomer that finds the lane free
//! while live tickets exist gives the lane back and queues instead. The lane
//! lock stays authoritative: tickets only decide who asks for it next.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::lane;

struct Queue {
    dir: PathBuf,
    /// Held while the queue is read or changed.
    _guard: File,
}

struct Entry {
    seq: u64,
    file: File,
}

impl Queue {
    fn lock(state_dir: &Path, lane: &str) -> io::Result<Self> {
        let dir = state_dir.join(format!("{lane}.queue"));
        lane::prepare_state_dir(&dir).map_err(|err| context(&dir, err))?;
        let guard = lane::open_lock_file(&dir.join("lock")).map_err(|err| context(&dir, err))?;
        guard.lock()?;
        Ok(Self { dir, _guard: guard })
    }

    /// Deletes abandoned tickets and returns the live ones in order, along
    /// with the highest sequence number in use by any entry.
    fn read(&self) -> io::Result<(Vec<Entry>, u64)> {
        let mut live = Vec::new();
        let mut highest = 0;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let Some(seq) = parse_ticket_name(&entry.file_name()) else {
                continue;
            };
            highest = highest.max(seq);
            let path = entry.path();
            let Ok(file) = open_ticket(&path) else {
                continue;
            };
            match file.try_lock() {
                Ok(()) => remove(&path)?,
                Err(TryLockError::WouldBlock) => live.push(Entry { seq, file }),
                Err(TryLockError::Error(err)) => return Err(err),
            }
        }
        live.sort_by_key(|entry| entry.seq);
        Ok((live, highest))
    }
}

/// Whether live waiters are queued on the lane. Abandoned tickets are
/// cleaned up on the way.
pub fn has_waiters(state_dir: &Path, lane: &str) -> io::Result<bool> {
    let queue = Queue::lock(state_dir, lane)?;
    Ok(!queue.read()?.0.is_empty())
}

/// Queues behind the current waiters and returns once `lane_lock` is locked.
/// `announce` runs once, after registration and before the first wait.
pub fn wait(
    state_dir: &Path,
    lane: &str,
    lane_lock: &File,
    announce: impl FnOnce(),
) -> io::Result<()> {
    let queue = Queue::lock(state_dir, lane)?;
    let (mut live, highest) = queue.read()?;
    let seq = highest
        .checked_add(1)
        .ok_or_else(|| io::Error::other("queue sequence exhausted"))?;
    let path = queue.dir.join(format!("{seq:020}.ticket"));
    let ticket = create_ticket(&path)?;
    let mut queue = Some(queue);
    let mut announce = Some(announce);
    loop {
        let ahead = live.into_iter().rfind(|entry| entry.seq < seq);
        drop(queue.take());
        if let Some(announce) = announce.take() {
            announce();
        }
        match ahead {
            // Returns when the waiter ahead takes the lane or exits. Its lock
            // is held here only until the entry is dropped.
            Some(entry) => entry.file.lock()?,
            None => break,
        }
        let reread = Queue::lock(state_dir, lane)?;
        live = reread.read()?.0;
        queue = Some(reread);
    }
    lane_lock.lock()?;
    // The lane is held, so the ticket's last purpose is done. If deleting it
    // fails, dropping it leaves it abandoned for the next reader.
    if let Ok(_queue) = Queue::lock(state_dir, lane) {
        let _ = remove(&path);
    }
    drop(ticket);
    Ok(())
}

fn parse_ticket_name(name: &std::ffi::OsStr) -> Option<u64> {
    let digits = name.to_str()?.strip_suffix(".ticket")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Opens an existing ticket. Anything but a regular file is refused.
fn open_ticket(path: &Path) -> io::Result<File> {
    let entry = fs::symlink_metadata(path)?;
    if !entry.file_type().is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let file = File::open(path)?;
    let opened = file.metadata()?;
    if (opened.dev(), opened.ino()) != (entry.dev(), entry.ino()) {
        return Err(io::Error::other("ticket was replaced"));
    }
    Ok(file)
}

fn create_ticket(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(io::Error::other("new ticket is already locked")),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn context(dir: &Path, err: io::Error) -> io::Error {
    io::Error::new(err.kind(), format!("queue {}: {err}", dir.display()))
}
