use std::process::ExitCode;

const HELP: &str = "Pitlane (development preview)

Usage: pitlane [--help | --version]

Workload coordination is under development.";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if args.next().is_none() {
        match first.as_deref().and_then(|arg| arg.to_str()) {
            Some("--version" | "-V") => {
                println!("pitlane {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some("--help" | "-h") => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            _ if first.is_none() => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }
    eprintln!("Unsupported arguments. See pitlane --help");
    ExitCode::from(2)
}
