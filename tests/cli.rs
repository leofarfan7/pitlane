use std::process::{Command, Output};

fn pitlane(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pitlane"))
        .args(args)
        .output()
        .expect("start the test binary")
}

#[test]
fn version_matches_manifest() {
    for flag in ["--version", "-V"] {
        let output = pitlane(&[flag]);
        assert!(output.status.success());
        assert_eq!(
            output.stdout,
            format!("pitlane {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
        );
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn help_is_available_without_arguments() {
    for args in [&[][..], &["--help"], &["-h"]] {
        let output = pitlane(args);
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: pitlane"));
    }
}

#[test]
fn invalid_arguments_fail_visibly() {
    for args in [&["--unknown"][..], &["--version", "unexpected"]] {
        let output = pitlane(args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}
