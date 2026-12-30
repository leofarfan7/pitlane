//! FIFO order for the waiters of a lane.
//!
//! The kernel does not order `flock` waiters: Linux wakes them all to race,
//! and a newcomer can take a lane that was just released before any of them
//! runs. Waiters therefore register in `<state>/<lane>.queue/`:
//!
//! - `lock` is the queue lock. It is held only briefly, never while waiting,
//!   and every read or change of the queue happens under it.
//! - Each waiter creates `<seq>.ticket`, holding its display record (see
//!   `record`), and keeps it locked until it holds the lane. `seq` is one more than the highest sequence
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
//!
//! `status` reads the queue under the queue lock too, but changes nothing:
//! it creates no directory and leaves abandoned tickets to the next waiter.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::lane;
use crate::record::Record;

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
    fn open_guard(state_dir: &Path, lane: &str) -> io::Result<(PathBuf, File)> {
        let dir = state_dir.join(format!("{lane}.queue"));
        lane::prepare_state_dir(&dir).map_err(|err| context(&dir, err))?;
        let guard = lane::open_lock_file(&dir.join("lock")).map_err(|err| context(&dir, err))?;
        Ok((dir, guard))
    }

    fn lock(state_dir: &Path, lane: &str) -> io::Result<Self> {
        let (dir, guard) = Self::open_guard(state_dir, lane)?;
        guard.lock()?;
        Ok(Self { dir, _guard: guard })
    }

    /// Locks the queue only if its directory already exists.
    fn lock_existing(state_dir: &Path, lane: &str) -> io::Result<Option<Self>> {
        let dir = state_dir.join(format!("{lane}.queue"));
        match lane::check_dir(&dir) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(context(&dir, err)),
            Ok(()) => {
                let guard = match lane::open_existing(&dir.join("lock")) {
                    Ok(file) => file,
                    Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
                    Err(err) => return Err(context(&dir, err)),
                };
                guard.lock()?;
                Ok(Some(Self { dir, _guard: guard }))
            }
        }
    }

    /// Returns the live tickets in order, along with the highest sequence
    /// number in use by any entry. Abandoned tickets are deleted if `clean`.
    fn read(&self, clean: bool) -> io::Result<(Vec<Entry>, u64)> {
        let mut live = Vec::new();
        let mut highest = 0;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let Some(seq) = parse_ticket_name(&entry.file_name()) else {
                continue;
            };
            highest = highest.max(seq);
            let path = entry.path();
            let Ok(file) = lane::open_existing(&path) else {
                continue;
            };
            match file.try_lock() {
                Ok(()) if clean => remove(&path)?,
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => live.push(Entry { seq, file }),
                Err(TryLockError::Error(err)) => return Err(err),
            }
        }
        live.sort_by_key(|entry| entry.seq);
        Ok((live, highest))
    }
}

/// Only skip registration if we can immediately prove the queue empty.
/// A busy guard sends us through the same deadline as a busy lane.
pub fn immediately_clear(state_dir: &Path, lane: &str) -> io::Result<bool> {
    let (dir, guard) = Queue::open_guard(state_dir, lane)?;
    match guard.try_lock() {
        Ok(()) => Ok(Queue { dir, _guard: guard }.read(true)?.0.is_empty()),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// The records of the live waiters, in order, without changing the queue.
pub fn waiters(state_dir: &Path, lane: &str) -> io::Result<Vec<Record>> {
    let Some(queue) = Queue::lock_existing(state_dir, lane)? else {
        return Ok(Vec::new());
    };
    let (live, _) = queue.read(false)?;
    Ok(live
        .iter()
        .map(|entry| Record::read_from(&entry.file))
        .collect())
}

/// The place in line of the live waiter with ticket `seq`, 1 being next.
/// For display only. It counts the tickets ahead without taking any lock, so
/// refreshing it never disturbs the queue. An abandoned ticket counts until
/// the waiter behind it deletes it, which happens as soon as that one wakes.
pub fn position(state_dir: &Path, lane: &str, seq: u64) -> io::Result<usize> {
    let mut position = 1;
    for entry in fs::read_dir(state_dir.join(format!("{lane}.queue")))? {
        if parse_ticket_name(&entry?.file_name()).is_some_and(|other| other < seq) {
            position += 1;
        }
    }
    Ok(position)
}

/// Queues behind the current waiters and returns once `lane_lock` is locked.
/// `announce` runs once with the ticket's sequence number, after registration
/// and before the first wait.
pub fn wait(
    state_dir: &Path,
    lane: &str,
    lane_lock: &File,
    record: &Record,
    announce: impl FnOnce(u64),
) -> io::Result<()> {
    let queue = Queue::lock(state_dir, lane)?;
    let (mut live, highest) = queue.read(true)?;
    let seq = highest
        .checked_add(1)
        .ok_or_else(|| io::Error::other("queue sequence exhausted"))?;
    let path = queue.dir.join(format!("{seq:020}.ticket"));
    let ticket = create_ticket(&path, record)?;
    let mut queue = Some(queue);
    let mut announce = Some(announce);
    loop {
        let ahead = live.into_iter().rfind(|entry| entry.seq < seq);
        drop(queue.take());
        if let Some(announce) = announce.take() {
            announce(seq);
        }
        match ahead {
            // Returns when the waiter ahead takes the lane or exits. Its lock
            // is held here only until the entry is dropped.
            Some(entry) => entry.file.lock()?,
            None => break,
        }
        let reread = Queue::lock(state_dir, lane)?;
        live = reread.read(true)?.0;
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

/// Creates and locks a ticket. Readers hold the queue lock, so they never
/// see it before its record is complete.
fn create_ticket(path: &Path, record: &Record) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(io::Error::other("new ticket is already locked"));
        }
        Err(TryLockError::Error(err)) => return Err(err),
    }
    file.write_all(record.encode().as_bytes())?;
    Ok(file)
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
