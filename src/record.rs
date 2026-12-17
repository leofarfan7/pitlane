//! Display records for `pitlane status`: who holds a lane and who waits.
//!
//! A record holds a label, the base name of the working directory, a process
//! ID and a start time. Command arguments and the nesting variable are never
//! written. Records are display data only: whether one is current is decided
//! by the lock on its file, never by its contents or its process ID.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const HEADER: &str = "pitlane-record 1";
/// Longest label or directory name kept, in characters.
pub const MAX_FIELD: usize = 64;
const MAX_SIZE: u64 = 4096;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Record {
    pub label: String,
    pub directory: String,
    pub pid: Option<u32>,
    /// Unix time in seconds when the run started waiting or took the lane.
    pub since: Option<u64>,
}

impl Record {
    pub fn for_this_process(label: &str) -> Self {
        let directory = std::env::current_dir()
            .ok()
            .and_then(|dir| {
                dir.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        Self {
            label: clean(label),
            directory: clean(&directory),
            pid: Some(std::process::id()),
            since: Some(now()),
        }
    }

    /// The same record starting now.
    pub fn restarted(&self) -> Self {
        Self {
            since: Some(now()),
            ..self.clone()
        }
    }

    pub fn encode(&self) -> String {
        let mut text = format!(
            "{HEADER}\nlabel {}\ndirectory {}\n",
            self.label, self.directory
        );
        if let Some(pid) = self.pid {
            text.push_str(&format!("pid {pid}\n"));
        }
        if let Some(since) = self.since {
            text.push_str(&format!("since {since}\n"));
        }
        text
    }

    /// Parses leniently. Unknown keys are ignored, and anything unreadable
    /// leaves the field empty, so a damaged record never stops `status`.
    pub fn decode(text: &str) -> Self {
        let mut lines = text.lines();
        let mut record = Self::default();
        if lines.next() != Some(HEADER) {
            return record;
        }
        for line in lines {
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            match key {
                "label" => record.label = clean(value),
                "directory" => record.directory = clean(value),
                "pid" => record.pid = value.parse().ok(),
                "since" => record.since = value.parse().ok(),
                _ => {}
            }
        }
        record
    }

    pub fn read_from(file: &File) -> Self {
        let mut bytes = Vec::new();
        match file.take(MAX_SIZE).read_to_end(&mut bytes) {
            Ok(_) => Self::decode(&String::from_utf8_lossy(&bytes)),
            Err(_) => Self::default(),
        }
    }
}

/// The label used without `--label`: the program's base name, without its
/// directory or arguments.
pub fn default_label(program: &OsStr) -> String {
    let name = Path::new(program).file_name().unwrap_or(program);
    clean(&name.to_string_lossy())
}

/// Replaces control characters, which could break the record format or
/// drive a terminal, and caps the length.
pub fn clean(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .take(MAX_FIELD)
        .collect()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_and_stay_on_one_line_per_field() {
        let record = Record {
            label: clean("two\nlines\x1b[31m"),
            directory: "dir with spaces".into(),
            pid: Some(42),
            since: Some(1_700_000_000),
        };
        assert_eq!(record.label, "two?lines?[31m");
        assert_eq!(Record::decode(&record.encode()), record);
    }

    #[test]
    fn damaged_records_decode_to_empty_fields() {
        assert_eq!(Record::decode(""), Record::default());
        assert_eq!(Record::decode("label x\n"), Record::default());
        let partial = Record::decode("pitlane-record 1\npid nope\nlabel \u{7}x\nextra\n");
        assert_eq!(partial.label, "?x");
        assert_eq!(partial.pid, None);
    }

    #[test]
    fn default_label_is_the_program_base_name() {
        assert_eq!(default_label(OsStr::new("/usr/bin/cargo")), "cargo");
        assert_eq!(default_label(OsStr::new("pytest")), "pytest");
        assert_eq!(clean(&"x".repeat(100)).len(), MAX_FIELD);
    }
}
