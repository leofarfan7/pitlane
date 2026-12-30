mod doctor;
mod lane;
mod queue;
mod record;
mod status;
mod supervise;
mod sys;
mod title;

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use record::Record;

const HELP: &str = "Pitlane (development preview)

Usage: pitlane run [options] [--] <command> [args...]
       pitlane -- <command> [args...]
       pitlane status [--lane <name>] [--json]
       pitlane watch [--lane <name>] [--interval <duration>]
       pitlane doctor
       pitlane [--help | --version]

Runs a command once its lane is free, so participating commands take
turns. The command's arguments, working directory, environment, streams
and exit status are passed through unchanged. Waiters start in the order
they arrived.

Run options:
  --lane <name>         Use this lane instead of \"default\"
  --label <text>        Name shown by status (default: the program name)
  --no-wait             Exit 75 without running the command if the lane is busy
  --timeout <duration>  Exit 75 if the lane is not acquired in time

Durations are a whole number with an optional unit: ms, s (default), m, h.

Commands:
  status   Show the lane's owner and its waiters in order
  watch    Refresh the status view until interrupted
  doctor   Check PATH, the state directory and lanes without changing them

Exit status: the command's own status, or 2 for usage errors, 70 when the
lane cannot be used, 75 when busy with --no-wait or after --timeout, 126
when the command cannot be executed and 127 when it is not found. doctor
exits 1 when it finds a problem.";

const USAGE_ERROR: u8 = 2;
const COORDINATION_ERROR: u8 = 70;
const BUSY: u8 = 75;

#[derive(Debug, PartialEq)]
enum Cli {
    Help,
    Version,
    Run(RunArgs),
    Status { lane: String, json: bool },
    Watch { lane: String, interval: Duration },
    Doctor,
}

#[derive(Debug, PartialEq)]
struct RunArgs {
    lane: String,
    no_wait: bool,
    timeout: Option<Duration>,
    label: Option<String>,
    program: OsString,
    args: Vec<OsString>,
}

fn parse(args: Vec<OsString>) -> Result<Cli, String> {
    let Some(first) = args.first() else {
        return Ok(Cli::Help);
    };
    let rest = || args.iter().skip(1).cloned();
    match first.to_str() {
        Some("--help" | "-h") if args.len() == 1 => Ok(Cli::Help),
        Some("--version" | "-V") if args.len() == 1 => Ok(Cli::Version),
        Some("run") => parse_run(rest()),
        Some("--") => parse_run(args.iter().cloned()),
        Some("status") => parse_view(rest(), false),
        Some("watch") => parse_view(rest(), true),
        Some("doctor") => match args.get(1).and_then(|arg| arg.to_str()) {
            None if args.len() == 1 => Ok(Cli::Doctor),
            Some("--help" | "-h") if args.len() == 2 => Ok(Cli::Help),
            _ => Err(format!(
                "unexpected argument: {}",
                args[1].to_string_lossy()
            )),
        },
        _ => Err(format!(
            "unsupported arguments: {}",
            first.to_string_lossy()
        )),
    }
}

/// Reads options in `--name value` and `--name=value` form.
struct Options<I> {
    args: I,
}

impl<I: Iterator<Item = OsString>> Options<I> {
    /// The next argument as an option name and its inline value, or the raw
    /// argument if it does not look like an option.
    fn next(&mut self) -> Option<Result<(String, Option<String>), OsString>> {
        let arg = self.args.next()?;
        let Some(text) = arg.to_str() else {
            return Some(Err(arg));
        };
        if !text.starts_with('-') || text == "-" {
            return Some(Err(arg));
        }
        Some(Ok(match text.split_once('=') {
            Some((name, value)) if name.starts_with("--") => {
                (name.to_string(), Some(value.to_string()))
            }
            _ => (text.to_string(), None),
        }))
    }

    fn value(&mut self, name: &str, inline: Option<String>) -> Result<String, String> {
        match inline {
            Some(value) => Ok(value),
            None => self
                .args
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| format!("{name} needs a value")),
        }
    }
}

fn flag(name: &str, inline: Option<String>) -> Result<(), String> {
    match inline {
        None => Ok(()),
        Some(_) => Err(format!("{name} takes no value")),
    }
}

fn parse_run(args: impl Iterator<Item = OsString>) -> Result<Cli, String> {
    let mut options = Options { args };
    let mut run = RunArgs {
        lane: lane::DEFAULT_LANE.into(),
        no_wait: false,
        timeout: None,
        label: None,
        program: OsString::new(),
        args: Vec::new(),
    };
    let program = loop {
        let (name, inline) = match options.next() {
            None => return Err("missing command to run".into()),
            Some(Err(arg)) if arg.as_encoded_bytes().starts_with(b"-") => {
                return Err(format!("unknown option: {}", arg.to_string_lossy()));
            }
            Some(Err(program)) => break program,
            Some(Ok(option)) => option,
        };
        match name.as_str() {
            "--" if inline.is_none() => match options.args.next() {
                Some(program) => break program,
                None => return Err("missing command to run".into()),
            },
            "--help" | "-h" => return Ok(Cli::Help),
            "--no-wait" => {
                flag(&name, inline)?;
                run.no_wait = true;
            }
            "--timeout" => run.timeout = Some(parse_duration(&options.value(&name, inline)?)?),
            "--label" => {
                let label = options.value(&name, inline)?;
                if label.trim().is_empty() {
                    return Err("--label must not be empty".into());
                }
                run.label = Some(label);
            }
            "--lane" => run.lane = parse_lane(options.value(&name, inline)?)?,
            _ => return Err(format!("unknown option: {name}")),
        }
    };
    if run.no_wait && run.timeout.is_some() {
        return Err("--no-wait and --timeout cannot be combined".into());
    }
    run.program = program;
    run.args = options.args.collect();
    Ok(Cli::Run(run))
}

fn parse_view(args: impl Iterator<Item = OsString>, watch: bool) -> Result<Cli, String> {
    let mut options = Options { args };
    let mut lane = lane::DEFAULT_LANE.to_string();
    let mut json = false;
    let mut interval = Duration::from_secs(1);
    while let Some(next) = options.next() {
        let (name, inline) =
            next.map_err(|arg| format!("unexpected argument: {}", arg.to_string_lossy()))?;
        match name.as_str() {
            "--help" | "-h" => return Ok(Cli::Help),
            "--lane" => lane = parse_lane(options.value(&name, inline)?)?,
            "--json" if !watch => {
                flag(&name, inline)?;
                json = true;
            }
            "--interval" if watch => {
                interval = parse_duration(&options.value(&name, inline)?)?;
                if interval.is_zero() {
                    return Err("--interval must be greater than zero".into());
                }
            }
            _ => return Err(format!("unknown option: {name}")),
        }
    }
    Ok(if watch {
        Cli::Watch { lane, interval }
    } else {
        Cli::Status { lane, json }
    })
}

fn parse_lane(name: String) -> Result<String, String> {
    lane::validate_name(&name)?;
    Ok(name)
}

/// A whole number with an optional unit: ms, s (the default), m or h.
fn parse_duration(text: &str) -> Result<Duration, String> {
    let invalid = || format!("invalid duration {text:?}: use a whole number with ms, s, m or h");
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, unit) = text.split_at(split);
    let value: u64 = digits.parse().map_err(|_| invalid())?;
    let millis = match unit {
        "ms" => Some(value),
        "" | "s" => value.checked_mul(1000),
        "m" => value.checked_mul(60_000),
        "h" => value.checked_mul(3_600_000),
        _ => None,
    };
    millis.map(Duration::from_millis).ok_or_else(invalid)
}

fn state_dir() -> io::Result<PathBuf> {
    let dir = lane::state_dir()?;
    lane::prepare_state_dir(&dir).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("state directory {}: {err}", dir.display()),
        )
    })?;
    Ok(dir)
}

enum Waited {
    Acquired(File),
    TimedOut,
}

/// Waits in the queue. With a deadline, the wait runs on a thread and the
/// process simply exits when time is up: the kernel then drops the ticket
/// and any lock the thread may just have taken, exactly as for a waiter
/// that is killed, so the queue needs no separate cancellation path.
fn wait_in_queue(
    dir: &Path,
    lane: &str,
    lock: File,
    record: &Record,
    deadline: Option<Instant>,
    title: &title::Waiting,
) -> io::Result<Waited> {
    let name = lane.to_string();
    let (title, title_dir, title_record) = (title.clone(), dir.to_path_buf(), record.clone());
    let announce = move |seq| {
        eprintln!("pitlane: waiting for the {name} lane");
        title.start(&title_dir, &name, seq, &title_record);
    };
    let Some(deadline) = deadline else {
        queue::wait(dir, lane, &lock, record, announce)?;
        return Ok(Waited::Acquired(lock));
    };
    let (tx, rx) = mpsc::channel();
    let (dir, lane, record) = (dir.to_path_buf(), lane.to_string(), record.clone());
    thread::spawn(move || {
        let result = queue::wait(&dir, &lane, &lock, &record, announce).map(|()| lock);
        let _ = tx.send(result);
    });
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(result) => result.map(Waited::Acquired),
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(Waited::TimedOut),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other("waiter stopped")),
    }
}

fn run(args: RunArgs) -> ExitCode {
    // Monotonic, and counted from the start, so it bounds queue time only.
    let deadline = args
        .timeout
        .filter(|t| !t.is_zero())
        .map(|timeout| Instant::now() + timeout);
    let lane = args.lane.as_str();
    let no_wait = args.no_wait || args.timeout == Some(Duration::ZERO);
    let label = match &args.label {
        Some(label) => record::clean(label),
        None => record::default_label(&args.program),
    };
    let record = Record::for_this_process(&label);
    let acquired = state_dir().and_then(|dir| Ok((lane::try_acquire(&dir, lane)?, dir)));
    let (lock, dir) = match acquired {
        Ok(_) if deadline.is_some_and(|end| Instant::now() >= end) => {
            eprintln!("pitlane: timed out waiting for the {lane} lane");
            return ExitCode::from(BUSY);
        }
        Ok((lane::Acquire::Held(file), dir)) => (Some(file), dir),
        Ok((lane::Acquire::Nested, dir)) => (None, dir),
        Ok((lane::Acquire::Busy(_), _)) if lane::enclosing_lanes().contains(&args.lane) => {
            eprintln!(
                "pitlane: cannot verify the enclosing {lane} lane descriptor; forward it or wrap only the outer command"
            );
            return ExitCode::from(BUSY);
        }
        Ok((lane::Acquire::Busy(_), _)) if no_wait => {
            eprintln!("pitlane: the {lane} lane is busy");
            return ExitCode::from(BUSY);
        }
        Ok((lane::Acquire::Busy(file), dir)) => {
            let title = title::Waiting::default();
            let waited = wait_in_queue(&dir, lane, file, &record, deadline, &title);
            title.stop();
            match waited {
                Ok(Waited::Acquired(file)) if deadline.is_none_or(|end| Instant::now() < end) => {
                    eprintln!("pitlane: acquired the {lane} lane");
                    title::acquired(&record, lane);
                    (Some(file), dir)
                }
                Ok(_) => {
                    eprintln!("pitlane: timed out waiting for the {lane} lane");
                    return ExitCode::from(BUSY);
                }
                Err(err) => {
                    eprintln!("pitlane: cannot wait for the {lane} lane: {err}");
                    return ExitCode::from(COORDINATION_ERROR);
                }
            }
        }
        Err(err) => {
            eprintln!("pitlane: cannot use the {lane} lane: {err}");
            return ExitCode::from(COORDINATION_ERROR);
        }
    };
    // The record is for display only, so failing to write it does not stop
    // the run.
    let owner = lock.map(|lock| {
        let record = lane::publish_owner(&dir, lane, &record.restarted())
            .inspect_err(|err| eprintln!("pitlane: cannot record the {lane} lane owner: {err}"))
            .ok();
        lane::Owner {
            lane: lane.to_owned(),
            lock,
            record,
        }
    });
    match supervise::run(owner.as_ref(), &args.program, &args.args) {
        supervise::Outcome::Exited(status) => ExitCode::from(supervise::exit_like(status)),
        supervise::Outcome::NotStarted(code) => ExitCode::from(code),
    }
}

/// Writes to stdout and reports a closed pipe, as with `| head`, as an
/// error instead of panicking.
fn emit(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

fn snapshot(lane: &str) -> Result<status::Snapshot, ExitCode> {
    lane::state_dir()
        .and_then(|dir| status::snapshot(&dir, lane))
        .map_err(|err| {
            eprintln!("pitlane: cannot read the {lane} lane: {err}");
            ExitCode::from(COORDINATION_ERROR)
        })
}

fn show_status(lane: &str, json: bool) -> ExitCode {
    let snapshot = match snapshot(lane) {
        Ok(snapshot) => snapshot,
        Err(code) => return code,
    };
    let now = record::now();
    let text = if json {
        status::json(&snapshot, now) + "\n"
    } else {
        status::text(&snapshot, now)
    };
    let _ = emit(&text);
    ExitCode::SUCCESS
}

fn watch(lane: &str, interval: Duration) -> ExitCode {
    // On a terminal the view is redrawn in place. Redirected output gets
    // plain snapshots separated by blank lines.
    let terminal = io::stdout().is_terminal();
    let mut first = true;
    loop {
        let snapshot = match snapshot(lane) {
            Ok(snapshot) => snapshot,
            Err(code) => return code,
        };
        let now = record::now();
        let view = status::text(&snapshot, now);
        let title = if title::enabled(&io::stdout()) {
            title::sequence(&title::watching(&snapshot, now))
        } else {
            String::new()
        };
        let frame = match (terminal, first) {
            (true, _) => format!("{title}\x1b[H\x1b[2J{view}"),
            (false, true) => view,
            (false, false) => format!("\n{view}"),
        };
        if emit(&frame).is_err() {
            return ExitCode::SUCCESS;
        }
        first = false;
        thread::sleep(interval);
    }
}

fn main() -> ExitCode {
    match parse(std::env::args_os().skip(1).collect()) {
        Ok(Cli::Help) => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Version) => {
            println!("pitlane {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Cli::Run(args)) => run(args),
        Ok(Cli::Status { lane, json }) => show_status(&lane, json),
        Ok(Cli::Watch { lane, interval }) => watch(&lane, interval),
        Ok(Cli::Doctor) => {
            let report = doctor::diagnose();
            let _ = emit(&report.text());
            if report.has_problems() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(message) => {
            eprintln!("pitlane: {message}. See pitlane --help");
            ExitCode::from(USAGE_ERROR)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Cli, String> {
        parse(args.iter().map(OsString::from).collect())
    }

    fn run_args(no_wait: bool, program: &str, args: &[&str]) -> RunArgs {
        RunArgs {
            lane: "default".into(),
            no_wait,
            timeout: None,
            label: None,
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
        }
    }

    #[test]
    fn parses_run_forms() {
        assert_eq!(
            parse_strs(&["run", "--", "cargo", "test", "--", "-q"]),
            Ok(Cli::Run(run_args(false, "cargo", &["test", "--", "-q"])))
        );
        assert_eq!(
            parse_strs(&["run", "--no-wait", "cargo", "--no-wait"]),
            Ok(Cli::Run(run_args(true, "cargo", &["--no-wait"])))
        );
        assert_eq!(
            parse_strs(&["--", "pytest", "-n", "auto"]),
            Ok(Cli::Run(run_args(false, "pytest", &["-n", "auto"])))
        );
        let mut expected = run_args(false, "make", &["--lane", "x"]);
        expected.lane = "cpu".into();
        expected.timeout = Some(Duration::from_secs(300));
        expected.label = Some("Back end".into());
        assert_eq!(
            parse_strs(&[
                "run",
                "--lane",
                "cpu",
                "--timeout=5m",
                "--label",
                "Back end",
                "--",
                "make",
                "--lane",
                "x"
            ]),
            Ok(Cli::Run(expected))
        );
    }

    #[test]
    fn parses_views() {
        assert_eq!(
            parse_strs(&["status"]),
            Ok(Cli::Status {
                lane: "default".into(),
                json: false
            })
        );
        assert_eq!(
            parse_strs(&["status", "--json", "--lane=gpu-1"]),
            Ok(Cli::Status {
                lane: "gpu-1".into(),
                json: true
            })
        );
        assert_eq!(
            parse_strs(&["watch", "--interval", "250ms"]),
            Ok(Cli::Watch {
                lane: "default".into(),
                interval: Duration::from_millis(250)
            })
        );
        assert_eq!(parse_strs(&["doctor"]), Ok(Cli::Doctor));
    }

    #[test]
    fn rejects_incomplete_or_unknown_input() {
        for args in [
            &["run"][..],
            &["run", "--"],
            &["run", "--no-wait"],
            &["run", "--bogus", "--", "x"],
            &["run", "--no-wait=yes", "x"],
            &["run", "--timeout", "x"],
            &["run", "--timeout"],
            &["run", "--timeout", "5x", "x"],
            &["run", "--timeout", "-1", "x"],
            &["run", "--no-wait", "--timeout", "1", "x"],
            &["run", "--label", "", "x"],
            &["run", "--lane", "Upper", "x"],
            &["run", "--lane", "a.b", "x"],
            &["run", "--lane", "../x", "x"],
            &["run", "--lane", "-x", "x"],
            &["--"],
            &["--version", "extra"],
            &["status", "extra"],
            &["status", "--interval", "1"],
            &["watch", "--json"],
            &["watch", "--interval", "0"],
            &["doctor", "--json"],
            &["--lane", "cpu", "--", "x"],
        ] {
            assert!(parse_strs(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("0"), Ok(Duration::ZERO));
        assert_eq!(parse_duration("90"), Ok(Duration::from_secs(90)));
        assert_eq!(parse_duration("250ms"), Ok(Duration::from_millis(250)));
        assert_eq!(parse_duration("2h"), Ok(Duration::from_secs(7200)));
        for bad in ["", "m", "1.5s", "1 s", "1d", "99999999999999999999h"] {
            assert!(parse_duration(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn validates_lane_names() {
        let longest = "a".repeat(32);
        let too_long = "a".repeat(33);
        for good in ["default", "cpu", "gpu-1", "db_test", "0", &longest] {
            assert!(lane::validate_name(good).is_ok(), "{good:?}");
        }
        for bad in ["", "-x", "_x", "Cpu", "a.b", "a/b", "é", &too_long] {
            assert!(lane::validate_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn keeps_non_utf8_arguments() {
        use std::os::unix::ffi::OsStringExt;
        let raw = OsString::from_vec(b"\xff".to_vec());
        let parsed = parse(vec!["run".into(), "--".into(), "x".into(), raw.clone()]);
        let mut expected = run_args(false, "x", &[]);
        expected.args = vec![raw];
        assert_eq!(parsed, Ok(Cli::Run(expected)));
    }
}
