//! `pitlane status` and `pitlane watch`: a read-only view of one lane.
//!
//! Reading never takes the lane and never changes the queue. It takes the
//! queue lock for a moment, and the lock of a record file only when that
//! record is stale, so running commands and waiters are not disturbed. The
//! view is a snapshot: right after a handoff the new owner can be missing
//! for an instant, before it has published its record.

use std::io;
use std::path::Path;

use crate::record::Record;
use crate::{lane, queue};

pub struct Snapshot {
    pub lane: String,
    pub running: Option<Record>,
    pub waiting: Vec<Record>,
}

/// Reads a lane. Creates nothing: a missing state directory reads as an
/// idle lane.
pub fn snapshot(state_dir: &Path, lane: &str) -> io::Result<Snapshot> {
    let mut snapshot = Snapshot {
        lane: lane.to_string(),
        running: None,
        waiting: Vec::new(),
    };
    match lane::check_dir(state_dir) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(snapshot),
        Err(err) => {
            return Err(io::Error::new(
                err.kind(),
                format!("state directory {}: {err}", state_dir.display()),
            ));
        }
        Ok(()) => {}
    }
    snapshot.running = lane::read_owner(state_dir, lane)?;
    snapshot.waiting = queue::waiters(state_dir, lane)?;
    Ok(snapshot)
}

/// The terminal view. `now` is the current Unix time in seconds.
pub fn text(snapshot: &Snapshot, now: u64) -> String {
    let running: Vec<[String; 4]> = snapshot
        .running
        .iter()
        .map(|record| row("●".into(), record, now))
        .collect();
    let waiting: Vec<[String; 4]> = snapshot
        .waiting
        .iter()
        .enumerate()
        .map(|(i, record)| row((i + 1).to_string(), record, now))
        .collect();
    let mut widths = [0; 3];
    for cells in running.iter().chain(&waiting) {
        for (width, cell) in widths.iter_mut().zip(cells) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut out = format!("Pitlane • {}\n\nRUNNING\n", snapshot.lane);
    section(&mut out, &running, &widths);
    out.push_str("\nWAITING\n");
    section(&mut out, &waiting, &widths);
    out
}

fn row(marker: String, record: &Record, now: u64) -> [String; 4] {
    let or_dash = |value: &str| {
        if value.is_empty() {
            "-".to_string()
        } else {
            value.to_string()
        }
    };
    [
        marker,
        or_dash(&record.label),
        or_dash(&record.directory),
        record
            .since
            .map_or("--:--".into(), |since| clock(now.saturating_sub(since))),
    ]
}

fn section(out: &mut String, rows: &[[String; 4]], widths: &[usize; 3]) {
    if rows.is_empty() {
        out.push_str("none\n");
    }
    for [marker, label, directory, elapsed] in rows {
        let [mw, lw, dw] = *widths;
        out.push_str(&format!(
            "{marker:<mw$} {label:<lw$}   {directory:<dw$}   {elapsed}\n"
        ));
    }
}

/// Elapsed time as MM:SS, or H:MM:SS from one hour.
pub(super) fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// The documented JSON view, on one line. See docs/cli.md.
pub fn json(snapshot: &Snapshot, now: u64) -> String {
    let running = snapshot
        .running
        .as_ref()
        .map_or("null".into(), |record| object(None, record, now));
    let waiting: Vec<String> = snapshot
        .waiting
        .iter()
        .enumerate()
        .map(|(i, record)| object(Some(i + 1), record, now))
        .collect();
    format!(
        r#"{{"schema":1,"lane":{},"running":{running},"waiting":[{}]}}"#,
        string(&snapshot.lane),
        waiting.join(",")
    )
}

fn object(position: Option<usize>, record: &Record, now: u64) -> String {
    let number = |value: Option<u64>| value.map_or("null".into(), |v| v.to_string());
    let position = position.map_or(String::new(), |p| format!(r#""position":{p},"#));
    format!(
        r#"{{{position}"label":{},"directory":{},"pid":{},"since":{},"elapsed_seconds":{}}}"#,
        string(&record.label),
        string(&record.directory),
        number(record.pid.map(u64::from)),
        number(record.since),
        number(record.since.map(|since| now.saturating_sub(since))),
    )
}

fn string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(label: &str, directory: &str, since: u64) -> Record {
        Record {
            label: label.into(),
            directory: directory.into(),
            pid: Some(7),
            since: Some(since),
        }
    }

    fn busy() -> Snapshot {
        Snapshot {
            lane: "default".into(),
            running: Some(record("pytest", "backend-api", 1000)),
            waiting: vec![
                record("pnpm", "dashboard", 1064),
                record("cargo test", "", 1100),
            ],
        }
    }

    #[test]
    fn text_view_aligns_owner_and_waiters() {
        assert_eq!(
            text(&busy(), 1102),
            "Pitlane • default\n\nRUNNING\n\
             ● pytest       backend-api   01:42\n\nWAITING\n\
             1 pnpm         dashboard     00:38\n\
             2 cargo test   -             00:02\n"
        );
        let idle = Snapshot {
            lane: "cpu".into(),
            running: None,
            waiting: Vec::new(),
        };
        assert_eq!(
            text(&idle, 0),
            "Pitlane • cpu\n\nRUNNING\nnone\n\nWAITING\nnone\n"
        );
        assert_eq!(clock(3 * 3600 + 5), "3:00:05");
    }

    #[test]
    fn json_view_is_stable() {
        let mut snapshot = busy();
        snapshot.waiting.truncate(1);
        snapshot.waiting[0].label = "a \"quoted\" \\ label\u{1}".into();
        snapshot.waiting[0].pid = None;
        assert_eq!(
            json(&snapshot, 1102),
            concat!(
                r#"{"schema":1,"lane":"default","#,
                r#""running":{"label":"pytest","directory":"backend-api","pid":7,"since":1000,"elapsed_seconds":102},"#,
                r#""waiting":[{"position":1,"label":"a \"quoted\" \\ label\u0001","directory":"dashboard","pid":null,"since":1064,"elapsed_seconds":38}]}"#
            )
        );
    }
}
