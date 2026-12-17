mod lane;
mod supervise;
mod sys;

use std::ffi::OsString;
use std::process::ExitCode;

const HELP: &str = "Pitlane (development preview)

Usage: pitlane run [--no-wait] [--] <command> [args...]
       pitlane -- <command> [args...]
       pitlane [--help | --version]

Runs a command once the default lane is free, so participating commands
take turns. The command's arguments, working directory, environment,
streams and exit status are passed through unchanged.

Options:
  --no-wait   Exit 75 without running the command if the lane is busy

Exit status: the command's own status, or 2 for usage errors, 70 when the
lane cannot be used, 75 when busy with --no-wait, 126 when the command
cannot be executed and 127 when it is not found.";

const USAGE_ERROR: u8 = 2;
const COORDINATION_ERROR: u8 = 70;
const BUSY: u8 = 75;

#[derive(Debug, PartialEq)]
enum Cli {
    Help,
    Version,
    Run(RunArgs),
}

#[derive(Debug, PartialEq)]
struct RunArgs {
    no_wait: bool,
    program: OsString,
    args: Vec<OsString>,
}

fn parse(args: Vec<OsString>) -> Result<Cli, String> {
    let Some(first) = args.first() else {
        return Ok(Cli::Help);
    };
    match first.to_str() {
        Some("--help" | "-h") if args.len() == 1 => Ok(Cli::Help),
        Some("--version" | "-V") if args.len() == 1 => Ok(Cli::Version),
        Some("run") => parse_run(args.into_iter().skip(1)),
        Some("--") => parse_run(args.into_iter()),
        _ => Err(format!(
            "unsupported arguments: {}",
            first.to_string_lossy()
        )),
    }
}

fn parse_run(mut args: impl Iterator<Item = OsString>) -> Result<Cli, String> {
    let mut no_wait = false;
    let program = loop {
        let Some(arg) = args.next() else {
            return Err("missing command to run".into());
        };
        match arg.to_str() {
            Some("--") => match args.next() {
                Some(program) => break program,
                None => return Err("missing command to run".into()),
            },
            Some("--no-wait") => no_wait = true,
            Some("--help" | "-h") => return Ok(Cli::Help),
            _ if arg.as_encoded_bytes().starts_with(b"-") => {
                return Err(format!("unknown option: {}", arg.to_string_lossy()));
            }
            _ => break arg,
        }
    };
    Ok(Cli::Run(RunArgs {
        no_wait,
        program,
        args: args.collect(),
    }))
}

fn acquire(lane: &str) -> std::io::Result<lane::Acquire> {
    let dir = lane::state_dir()?;
    lane::prepare_state_dir(&dir).map_err(|err| {
        std::io::Error::new(
            err.kind(),
            format!("state directory {}: {err}", dir.display()),
        )
    })?;
    lane::try_acquire(&dir, lane)
}

fn run(args: RunArgs) -> ExitCode {
    let lane = lane::DEFAULT_LANE;
    // Held until the process exits; the kernel then releases the lane.
    let _lock = match acquire(lane) {
        Ok(lane::Acquire::Held(file)) => file,
        Ok(lane::Acquire::Busy(_)) if args.no_wait => {
            eprintln!("pitlane: the {lane} lane is busy");
            return ExitCode::from(BUSY);
        }
        Ok(lane::Acquire::Busy(file)) => {
            eprintln!("pitlane: waiting for the {lane} lane");
            if let Err(err) = file.lock() {
                eprintln!("pitlane: cannot lock the {lane} lane: {err}");
                return ExitCode::from(COORDINATION_ERROR);
            }
            eprintln!("pitlane: acquired the {lane} lane");
            file
        }
        Err(err) => {
            eprintln!("pitlane: cannot use the {lane} lane: {err}");
            return ExitCode::from(COORDINATION_ERROR);
        }
    };
    match supervise::run(&args.program, &args.args) {
        supervise::Outcome::Exited(status) => ExitCode::from(supervise::exit_like(status)),
        supervise::Outcome::NotStarted(code) => ExitCode::from(code),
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

    fn run_args(no_wait: bool, program: &str, args: &[&str]) -> Cli {
        Cli::Run(RunArgs {
            no_wait,
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
        })
    }

    #[test]
    fn parses_run_forms() {
        assert_eq!(
            parse_strs(&["run", "--", "cargo", "test", "--", "-q"]),
            Ok(run_args(false, "cargo", &["test", "--", "-q"]))
        );
        assert_eq!(
            parse_strs(&["run", "--no-wait", "cargo", "--no-wait"]),
            Ok(run_args(true, "cargo", &["--no-wait"]))
        );
        assert_eq!(
            parse_strs(&["--", "pytest", "-n", "auto"]),
            Ok(run_args(false, "pytest", &["-n", "auto"]))
        );
    }

    #[test]
    fn rejects_incomplete_or_unknown_input() {
        for args in [
            &["run"][..],
            &["run", "--"],
            &["run", "--no-wait"],
            &["run", "--bogus", "--", "x"],
            &["--"],
            &["--version", "extra"],
            &["status"],
        ] {
            assert!(parse_strs(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn keeps_non_utf8_arguments() {
        use std::os::unix::ffi::OsStringExt;
        let raw = OsString::from_vec(b"\xff".to_vec());
        let parsed = parse(vec!["run".into(), "--".into(), "x".into(), raw.clone()]);
        assert_eq!(
            parsed,
            Ok(Cli::Run(RunArgs {
                no_wait: false,
                program: "x".into(),
                args: vec![raw],
            }))
        );
    }
}
