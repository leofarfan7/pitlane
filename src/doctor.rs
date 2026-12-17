//! `pitlane doctor`: checks the installation and the state directory without
//! disturbing anyone. It never runs another executable, never takes a lane
//! and creates nothing. Lane summaries come from the same read-only view as
//! `status`.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::{lane, status, sys};

#[derive(Default)]
pub struct Report {
    lines: Vec<String>,
    problems: usize,
}

impl Report {
    fn info(&mut self, line: String) {
        self.lines.push(line);
    }

    fn ok(&mut self, line: String) {
        self.lines.push(format!("ok: {line}"));
    }

    fn warning(&mut self, line: String) {
        self.lines.push(format!("warning: {line}"));
    }

    fn problem(&mut self, line: String) {
        self.problems += 1;
        self.lines.push(format!("problem: {line}"));
    }

    pub fn text(&self) -> String {
        let mut out = self.lines.join("\n");
        out.push('\n');
        out
    }

    pub fn has_problems(&self) -> bool {
        self.problems > 0
    }
}

pub fn diagnose() -> Report {
    let mut report = Report::default();
    report.info(format!("pitlane {}", env!("CARGO_PKG_VERSION")));
    check_path(&mut report);
    match lane::state_dir() {
        Ok(dir) => check_state(&mut report, &dir),
        Err(err) => report.problem(format!("cannot resolve the state directory: {err}")),
    }
    report
}

/// Reports which `pitlane` each shell would run. Another tool with the same
/// name would wrap nothing, so the first match should be this executable.
fn check_path(report: &mut Report) {
    let this = std::env::current_exe().ok();
    match &this {
        Some(path) => report.info(format!("executable: {}", path.display())),
        None => report.warning("cannot determine this executable".into()),
    }
    let this = this.and_then(|path| fs::canonicalize(path).ok());
    let found = on_path();
    match found.first() {
        None => report.warning("no pitlane executable on PATH".into()),
        Some((_, real)) if this.as_ref() == Some(real) => {
            report.ok("PATH resolves pitlane to this executable".into())
        }
        Some((path, _)) => report.warning(format!(
            "PATH resolves pitlane to {}, which is not this executable",
            path.display()
        )),
    }
    for (path, _) in found.iter().skip(1) {
        report.info(format!("also on PATH: {}", path.display()));
    }
}

/// Executable files named `pitlane` on PATH, in order, without duplicates.
fn on_path() -> Vec<(PathBuf, PathBuf)> {
    let mut found: Vec<(PathBuf, PathBuf)> = Vec::new();
    let Some(path) = std::env::var_os("PATH") else {
        return found;
    };
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join("pitlane");
        let executable = fs::metadata(&candidate)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0);
        if !executable {
            continue;
        }
        let real = fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
        if !found.iter().any(|(_, seen)| *seen == real) {
            found.push((candidate, real));
        }
    }
    found
}

fn check_state(report: &mut Report, dir: &Path) {
    let source = if std::env::var_os("PITLANE_STATE_DIR").is_some() {
        "PITLANE_STATE_DIR"
    } else {
        "HOME"
    };
    report.info(format!(
        "state directory: {} (from {source})",
        dir.display()
    ));
    match lane::check_dir(dir) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            report.ok("the state directory is created by the first run".into());
            return;
        }
        Err(err) => {
            report.problem(format!("state directory: {err}"));
            return;
        }
        Ok(()) => report.ok("the state directory is private".into()),
    }
    let lanes = match lanes(dir) {
        Ok(lanes) => lanes,
        Err(err) => {
            report.problem(format!("cannot list lanes: {err}"));
            return;
        }
    };
    if lanes.is_empty() {
        report.ok("no lanes used yet".into());
    }
    for name in lanes {
        check_lane(report, dir, &name);
    }
}

/// Lane names with a lock file in the state directory, sorted.
fn lanes(dir: &Path) -> io::Result<Vec<String>> {
    let mut lanes = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str().and_then(|name| name.strip_suffix(".lock")) else {
            continue;
        };
        if lane::validate_name(name).is_ok() {
            lanes.push(name.to_string());
        }
    }
    lanes.sort();
    Ok(lanes)
}

fn check_lane(report: &mut Report, dir: &Path, name: &str) {
    let lock = dir.join(format!("{name}.lock"));
    match fs::symlink_metadata(&lock) {
        Ok(meta) if !meta.file_type().is_file() => {
            report.problem(format!("lane {name}: lock file is not a regular file"));
            return;
        }
        Ok(meta) if meta.uid() != sys::current_uid() => {
            report.problem(format!("lane {name}: lock file is owned by another user"));
            return;
        }
        Ok(meta) if meta.mode() & 0o077 != 0 => {
            report.warning(format!("lane {name}: lock file is readable by other users"));
        }
        Ok(_) => {}
        Err(err) => {
            report.problem(format!("lane {name}: {err}"));
            return;
        }
    }
    match status::snapshot(dir, name) {
        Ok(snapshot) => {
            let running = match &snapshot.running {
                Some(owner) => format!("running {:?}", owner.label),
                None => "free".into(),
            };
            report.info(format!(
                "lane {name}: {running}, {} waiting",
                snapshot.waiting.len()
            ));
        }
        Err(err) => report.problem(format!("lane {name}: {err}")),
    }
}
