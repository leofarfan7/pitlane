//! The terminal title: a glance at the lane from the tab bar.
//!
//! `watch` titles its terminal with the lane's state. `run` does so only
//! after it had to wait, and never once its command has started, so the
//! command can set its own title. Titles are display only: every failure is
//! ignored. Nothing is written unless the stream is a terminal and this
//! process is in its foreground, because a background job would otherwise
//! rename the tab of the prompt it was started from.

use std::io::{self, IsTerminal, Write};
use std::os::fd::AsFd;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::record::Record;
use crate::status::{self, Snapshot};
use crate::{lane, queue, sys};

const LOGO: &str = "▞▞";
/// Longest project name shown, in characters.
const MAX_PROJECT: usize = 16;
const REFRESH: Duration = Duration::from_secs(1);

/// Whether titles may be written to `stream` right now.
pub fn enabled(stream: &(impl IsTerminal + AsFd)) -> bool {
    std::env::var_os("PITLANE_NO_TITLE").is_none_or(|value| value.is_empty())
        && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
        && stream.is_terminal()
        && sys::in_foreground(stream.as_fd())
}

/// The escape sequence (OSC 0) that sets the title. Records and lane names
/// never hold control characters, so the text cannot end it early.
pub fn sequence(title: &str) -> String {
    format!("\x1b]0;{title}\x07")
}

/// The title for `watch`. `now` is the current Unix time in seconds.
pub fn watching(snapshot: &Snapshot, now: u64) -> String {
    let mut text = match &snapshot.running {
        Some(record) => job(record),
        None => "Pitlane".into(),
    };
    if let Some(since) = snapshot.running.as_ref().and_then(|record| record.since) {
        text.push(' ');
        text.push_str(&status::clock(now.saturating_sub(since)));
    }
    if !snapshot.waiting.is_empty() {
        text.push_str(&format!(" +{}", snapshot.waiting.len()));
    }
    finish(&text, &snapshot.lane)
}

/// The title for `run`, with its place in the queue while it waits.
fn running(record: &Record, position: Option<usize>, lane: &str) -> String {
    let mut text = job(record);
    if let Some(position) = position {
        text.push_str(&format!(" #{position}"));
    }
    finish(&text, lane)
}

fn finish(text: &str, lane: &str) -> String {
    if lane == lane::DEFAULT_LANE {
        format!("{LOGO} {text}")
    } else {
        format!("{LOGO} {text} · {lane}")
    }
}

fn job(record: &Record) -> String {
    let label = if record.label.is_empty() {
        "-".into()
    } else {
        capitalized(&record.label)
    };
    if record.directory.is_empty() {
        return label;
    }
    let mut project = capitalized(&record.directory);
    if project.chars().count() > MAX_PROJECT {
        project = project.chars().take(MAX_PROJECT - 1).collect();
        project.push('…');
    }
    format!("{project} › {label}")
}

/// Capitalizes an all-lowercase name. Any other name keeps its spelling.
fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if !name.chars().any(char::is_uppercase) => {
            first.to_uppercase().chain(chars).collect()
        }
        _ => name.to_string(),
    }
}

/// Keeps the title of a waiting run current until it is stopped.
#[derive(Clone, Default)]
pub struct Waiting {
    /// Held while writing, so nothing is written after `stop` returns.
    stopped: Arc<Mutex<bool>>,
}

impl Waiting {
    /// Starts refreshing the title for the waiter with ticket `seq`.
    pub fn start(&self, state_dir: &Path, lane: &str, seq: u64, record: &Record) {
        if !io::stderr().is_terminal() {
            return;
        }
        let stopped = Arc::clone(&self.stopped);
        let (dir, lane, record) = (state_dir.to_path_buf(), lane.to_string(), record.clone());
        let refresh = move || {
            let mut shown = None;
            loop {
                let position = queue::position(&dir, &lane, seq).ok();
                let stopped = stopped.lock().unwrap_or_else(PoisonError::into_inner);
                if *stopped {
                    return;
                }
                // Checked every time: the job can move to the background.
                if position != shown && enabled(&io::stderr()) {
                    write(&running(&record, position, &lane));
                    shown = position;
                }
                drop(stopped);
                thread::sleep(REFRESH);
            }
        };
        let _ = thread::Builder::new().spawn(refresh);
    }

    /// Stops refreshing. No title is written once this returns.
    pub fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }
}

/// Titles a run that waited and now holds its lane.
pub fn acquired(record: &Record, lane: &str) {
    if enabled(&io::stderr()) {
        write(&running(record, None, lane));
    }
}

fn write(title: &str) {
    let _ = io::stderr().write_all(sequence(title).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(directory: &str, label: &str) -> Record {
        Record {
            label: label.into(),
            directory: directory.into(),
            pid: None,
            since: Some(1000),
        }
    }

    fn watch(lane: &str, running: Option<Record>, waiting: usize) -> String {
        let snapshot = Snapshot {
            lane: lane.into(),
            running,
            waiting: vec![Record::default(); waiting],
        };
        watching(&snapshot, 1102)
    }

    #[test]
    fn watch_titles_show_the_lane() {
        let build = || Some(record("api", "build"));
        assert_eq!(watch("default", None, 0), "▞▞ Pitlane");
        assert_eq!(watch("cpu", None, 0), "▞▞ Pitlane · cpu");
        // Between a release and the next owner's record.
        assert_eq!(watch("default", None, 2), "▞▞ Pitlane +2");
        assert_eq!(watch("default", build(), 0), "▞▞ Api › Build 01:42");
        assert_eq!(watch("cpu", build(), 2), "▞▞ Api › Build 01:42 +2 · cpu");
        assert_eq!(watch("default", Some(Record::default()), 0), "▞▞ -");
    }

    #[test]
    fn run_titles_show_the_position() {
        let tests = record("web", "tests");
        assert_eq!(running(&tests, Some(2), "default"), "▞▞ Web › Tests #2");
        assert_eq!(running(&tests, None, "cpu"), "▞▞ Web › Tests · cpu");
    }

    #[test]
    fn names_are_capitalized_and_projects_shortened() {
        assert_eq!(
            job(&record("pitlane-rs", "Back end")),
            "Pitlane-rs › Back end"
        );
        assert_eq!(job(&record("iOS", "éclair")), "iOS › Éclair");
        assert_eq!(
            job(&record("exactly-16-chars", "x")),
            "Exactly-16-chars › X"
        );
        assert_eq!(
            job(&record("exactly-17-chars-", "x")),
            "Exactly-17-char… › X"
        );
    }
}
