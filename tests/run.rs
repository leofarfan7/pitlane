//! Process-level tests for `pitlane run` on the default lane.
//!
//! Each test owns a temporary state root and marker directory. Commands under
//! test are either `/bin/sh` or this test binary re-invoked in helper mode
//! (see `helper_child`), which records entry, overlap and exit as marker files
//! and can hold the lane until the test creates a release gate. Every wait is
//! bounded and every process the test spawns is reaped by the test.

use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEADLINE: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(5);
const BUSY: i32 = 75;
const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

const HELPER_DIR: &str = "PITLANE_TEST_HELPER_DIR";
const HELPER_NAME: &str = "PITLANE_TEST_HELPER_NAME";
const HELPER_HOLD: &str = "PITLANE_TEST_HELPER_HOLD";
const HELPER_DWELL_MS: &str = "PITLANE_TEST_HELPER_DWELL_MS";

/// Helper mode: inert in normal test runs, active when a test launches this
/// binary with `HELPER_DIR` set.
#[test]
fn helper_child() {
    let Some(dir) = std::env::var_os(HELPER_DIR) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let name = std::env::var(HELPER_NAME).expect("helper name");
    let active = dir.join("active");
    if fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&active)
        .is_err()
    {
        let mut overlap = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(dir.join("overlap"))
            .expect("record overlap");
        writeln!(overlap, "{name}").expect("record overlap");
    }
    fs::write(dir.join(format!("{name}.entered")), b"").expect("record entry");
    if std::env::var_os(HELPER_HOLD).is_some() {
        wait_for_path(&dir.join(format!("{name}.release")));
    }
    if let Some(ms) = std::env::var_os(HELPER_DWELL_MS) {
        let ms = ms.to_str().and_then(|ms| ms.parse().ok()).expect("dwell");
        thread::sleep(Duration::from_millis(ms));
    }
    let _ = fs::remove_file(&active);
    fs::write(dir.join(format!("{name}.exited")), b"").expect("record exit");
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        // The space exercises paths with spaces for cwd and state.
        let path = std::env::temp_dir().join(format!(
            "pitlane test-{}-{}-{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create temporary directory");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A spawned process owned by the test. Killed and reaped if still running
/// when dropped, so a failed assertion never leaks it.
struct Proc {
    child: Child,
    stderr: Option<Receiver<String>>,
}

impl Proc {
    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn wait(&mut self) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().expect("poll child") {
                return status;
            }
            assert!(start.elapsed() < DEADLINE, "timed out waiting for exit");
            thread::sleep(POLL);
        }
    }

    fn wait_for_stderr(&self, needle: &str) {
        let rx = self.stderr.as_ref().expect("stderr is captured");
        let start = Instant::now();
        loop {
            let remaining = DEADLINE.saturating_sub(start.elapsed());
            match rx.recv_timeout(remaining) {
                Ok(line) if line.contains(needle) => return,
                Ok(_) => {}
                Err(err) => panic!("no stderr line containing {needle:?}: {err}"),
            }
        }
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn spawn(mut command: Command) -> Proc {
    command.stdin(Stdio::null()).stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn pitlane");
    let stderr = child.stderr.take().expect("stderr pipe");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Proc {
        child,
        stderr: Some(rx),
    }
}

fn wait_for_path(path: &Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(
            start.elapsed() < DEADLINE,
            "timed out waiting for {}",
            path.display()
        );
        thread::sleep(POLL);
    }
}

fn send_signal(pid: u32, signal: &str) {
    // The shell builtin, because minimal Linux images lack a kill executable.
    let status = Command::new("/bin/sh")
        .args(["-c", r#"kill -"$1" "$2""#, "sh", signal, &pid.to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill -{signal} {pid} failed");
}

struct Fixture {
    root: TempDir,
    state: PathBuf,
    markers: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = TempDir::new();
        let state = root.0.join("state");
        let markers = root.0.join("markers");
        fs::create_dir(&markers).expect("create marker directory");
        Self {
            root,
            state,
            markers,
        }
    }

    /// A fresh working directory unrelated to the other participants.
    fn workdir(&self, name: &str) -> PathBuf {
        let dir = self.root.0.join(name);
        fs::create_dir_all(&dir).expect("create working directory");
        dir
    }

    fn marker(&self, name: &str) -> PathBuf {
        self.markers.join(name)
    }

    fn pitlane(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pitlane"));
        command.env("PITLANE_STATE_DIR", &self.state);
        command
    }

    /// `pitlane run [options] -- <this test binary in helper mode>`.
    fn run_helper(&self, options: &[&str], name: &str, hold: bool) -> Command {
        let mut command = self.pitlane();
        command
            .arg("run")
            .args(options)
            .arg("--")
            .arg(std::env::current_exe().expect("test binary path"))
            .args(["--exact", "helper_child", "--nocapture", "--quiet"])
            .current_dir(self.workdir(name))
            .env(HELPER_DIR, &self.markers)
            .env(HELPER_NAME, name)
            .stdout(Stdio::null());
        if hold {
            command.env(HELPER_HOLD, "1");
        }
        command
    }

    fn release(&self, name: &str) {
        fs::write(self.marker(&format!("{name}.release")), b"").expect("release helper");
    }

    /// Run a trivial command with `--no-wait` to observe whether the lane is free.
    fn probe(&self) -> Output {
        self.pitlane()
            .args(["run", "--no-wait", "--", "/bin/sh", "-c", "exit 0"])
            .stdin(Stdio::null())
            .output()
            .expect("run probe")
    }

    fn assert_no_overlap(&self) {
        let overlap = self.marker("overlap");
        assert!(
            !overlap.exists(),
            "commands overlapped: {}",
            fs::read_to_string(&overlap).unwrap_or_default()
        );
    }
}

fn sh(fixture: &Fixture, script: &str) -> Command {
    let mut command = fixture.pitlane();
    command.args(["run", "--", "/bin/sh", "-c", script, "sh"]);
    command
}

#[test]
fn contenders_serialize_and_no_wait_reports_busy() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));

    let busy = fx
        .run_helper(&["--no-wait"], "skipped", false)
        .stdin(Stdio::null())
        .output()
        .expect("run --no-wait");
    assert_eq!(busy.status.code(), Some(BUSY));
    assert!(String::from_utf8_lossy(&busy.stderr).contains("busy"));
    assert!(!fx.marker("skipped.entered").exists());

    let mut contender = spawn(fx.run_helper(&[], "contender", true));
    contender.wait_for_stderr("waiting");
    assert!(!fx.marker("contender.entered").exists());

    fx.release("holder");
    assert!(holder.wait().success());
    wait_for_path(&fx.marker("contender.entered"));
    fx.release("contender");
    assert!(contender.wait().success());

    assert!(fx.marker("holder.exited").exists());
    assert!(fx.marker("contender.exited").exists());
    fx.assert_no_overlap();
}

#[test]
fn run_preserves_arguments_cwd_environment_and_streams() {
    let fx = Fixture::new();
    let cwd = fx.workdir("dir with spaces");
    let mut command = sh(
        &fx,
        r#"printf '%s\n' "$@"; pwd -P; printf '%s' "$PITLANE_TEST_VALUE" >&2; cat"#,
    );
    command
        .args([
            OsStr::new("two words"),
            OsStr::new(""),
            OsStr::from_bytes(b"non-utf8 \xff\xfe"),
            OsStr::new("--"),
            OsStr::new("--no-wait"),
            OsStr::new("$HOME;*"),
        ])
        .current_dir(&cwd)
        .env("PITLANE_TEST_VALUE", "value from env")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn pitlane");
    child
        .stdin
        .take()
        .expect("stdin pipe")
        .write_all(b"from stdin\n")
        .expect("write stdin");
    let output = child.wait_with_output().expect("wait for pitlane");

    let mut expected = b"two words\n\nnon-utf8 \xff\xfe\n--\n--no-wait\n$HOME;*\n".to_vec();
    expected.extend_from_slice(fs::canonicalize(&cwd).unwrap().as_os_str().as_bytes());
    expected.extend_from_slice(b"\nfrom stdin\n");
    assert_eq!(output.stdout, expected);
    assert_eq!(output.stderr, b"value from env");
    assert!(output.status.success());
}

#[test]
fn short_form_runs_the_command() {
    let fx = Fixture::new();
    let output = fx
        .pitlane()
        .args(["--", "/bin/sh", "-c", "echo short"])
        .output()
        .expect("run short form");
    assert!(output.status.success());
    assert_eq!(output.stdout, b"short\n");
}

#[test]
fn child_exit_status_is_propagated() {
    let fx = Fixture::new();
    for code in [1, 7, BUSY, 127] {
        let status = sh(&fx, &format!("exit {code}")).status().expect("run");
        assert_eq!(status.code(), Some(code));
    }
    let status = sh(&fx, "kill -TERM $$").status().expect("run");
    assert_eq!(status.signal(), Some(SIGTERM));
}

#[test]
fn startup_failures_are_reported_and_release_the_lane() {
    let fx = Fixture::new();
    let script = fx.workdir("bin").join("not-executable");
    fs::write(&script, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();

    let cases: [(&OsStr, i32); 3] = [
        (OsStr::new("/nonexistent/pitlane-test-command"), 127),
        (OsStr::new("pitlane-test-command-not-on-path"), 127),
        (script.as_os_str(), 126),
    ];
    for (program, code) in cases {
        let output = fx
            .pitlane()
            .args([OsStr::new("run"), OsStr::new("--"), program])
            .output()
            .expect("run");
        assert_eq!(output.status.code(), Some(code), "{program:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).starts_with("pitlane: "));
    }
    assert!(fx.probe().status.success());
}

#[test]
fn usage_errors_do_not_start_a_command() {
    let fx = Fixture::new();
    let marker = fx.marker("started");
    let script = format!("touch '{}'", marker.display());
    for args in [
        vec!["run"],
        vec!["run", "--"],
        vec!["run", "--bogus", "--", "/bin/sh", "-c", &script],
        vec!["--no-wait", "--", "/bin/sh", "-c", &script],
        vec!["run", "--timeout", "soon", "--", "/bin/sh", "-c", &script],
        vec!["run", "--lane", "../up", "--", "/bin/sh", "-c", &script],
        vec![
            "run",
            "--no-wait",
            "--timeout",
            "1",
            "--",
            "/bin/sh",
            "-c",
            &script,
        ],
        vec!["status", "--bogus"],
    ] {
        let output = fx.pitlane().args(&args).output().expect("run");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    assert!(!marker.exists());
}

#[test]
fn state_directory_is_private() {
    let fx = Fixture::new();
    assert!(fx.probe().status.success());
    let mode = fs::metadata(&fx.state).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);

    let shared = Fixture::new();
    fs::create_dir(&shared.state).unwrap();
    fs::set_permissions(&shared.state, fs::Permissions::from_mode(0o777)).unwrap();
    let output = shared.probe();
    assert_eq!(output.status.code(), Some(70));
    assert!(String::from_utf8_lossy(&output.stderr).contains("state directory"));

    let linked = Fixture::new();
    std::os::unix::fs::symlink(&fx.state, &linked.state).unwrap();
    assert_eq!(linked.probe().status.code(), Some(70));
}

#[test]
fn cancelled_waiters_never_start() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));

    for (name, signal, number) in [
        ("int", "INT", SIGINT),
        ("term", "TERM", SIGTERM),
        ("kill", "KILL", SIGKILL),
    ] {
        let mut waiter = spawn(fx.run_helper(&[], name, false));
        waiter.wait_for_stderr("waiting");
        send_signal(waiter.pid(), signal);
        assert_eq!(waiter.wait().signal(), Some(number));
    }

    fx.release("holder");
    assert!(holder.wait().success());
    assert!(fx.probe().status.success());
    for name in ["int", "term", "kill"] {
        assert!(!fx.marker(&format!("{name}.entered")).exists());
    }
}

/// A command that records its start, then exits with `code` on `signal`.
fn trapping_command(fx: &Fixture, signal: &str, code: i32) -> Command {
    let script = format!(r#"trap 'exit {code}' {signal}; : > "$1"; while :; do sleep 0.05; done"#);
    let mut command = sh(fx, &script);
    command
        .arg(fx.marker("trapper.entered"))
        .stdout(Stdio::null());
    command
}

#[test]
fn terminating_the_supervisor_forwards_to_the_command() {
    let fx = Fixture::new();
    let mut holder = spawn(trapping_command(&fx, "TERM", 4));
    wait_for_path(&fx.marker("trapper.entered"));

    send_signal(holder.pid(), "TERM");
    // Exit 4 shows the command received SIGTERM and the supervisor waited.
    assert_eq!(holder.wait().code(), Some(4));
    assert!(fx.probe().status.success());
}

#[test]
fn interrupting_the_process_group_waits_for_the_command() {
    let fx = Fixture::new();
    let mut command = trapping_command(&fx, "INT", 3);
    command.process_group(0);
    let mut holder = spawn(command);
    wait_for_path(&fx.marker("trapper.entered"));

    // Ctrl-C reaches the whole foreground group. The supervisor survives,
    // waits for the command and reports the command's own exit status.
    let status = Command::new("/bin/sh")
        .args([
            "-c",
            r#"kill -s INT -- "-$1""#,
            "sh",
            &holder.pid().to_string(),
        ])
        .status()
        .expect("signal process group");
    assert!(status.success());
    assert_eq!(holder.wait().code(), Some(3));
    assert!(fx.probe().status.success());
}

#[test]
fn command_killed_by_a_signal_is_reported_the_same_way() {
    let fx = Fixture::new();
    let mut command = sh(&fx, r#": > "$1"; kill -INT $$; sleep 5"#);
    command.arg(fx.marker("self.entered"));
    assert_eq!(command.status().unwrap().signal(), Some(SIGINT));
}

#[test]
fn ignored_hangup_stays_ignored_for_the_command() {
    let fx = Fixture::new();
    let script = r#"trap '' HUP; exec "$0" run -- /bin/sh -c 'kill -HUP $$; echo survived'"#;
    let output = Command::new("/bin/sh")
        .args(["-c", script, env!("CARGO_BIN_EXE_pitlane")])
        .env("PITLANE_STATE_DIR", &fx.state)
        .output()
        .expect("run under ignored SIGHUP");
    assert_eq!(output.stdout, b"survived\n");
    assert!(output.status.success());
    assert_ne!(output.status.signal(), Some(SIGHUP));
}

/// The command inherits the lane, so a supervisor that dies abruptly does not
/// let a waiter start alongside the orphaned command.
#[test]
fn killed_supervisor_keeps_the_lane_until_its_command_exits() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));

    send_signal(holder.pid(), "KILL");
    assert_eq!(holder.wait().signal(), Some(SIGKILL));
    assert_eq!(fx.probe().status.code(), Some(BUSY));
    // The command inherited the owner record too, so status still shows it.
    let status = fx.status(&["--json"]);
    assert!(status.contains(r#""running":{"label":"#), "{status}");

    let mut waiter = spawn(fx.run_helper(&[], "waiter", false));
    waiter.wait_for_stderr("waiting for the default lane");
    assert!(!fx.marker("waiter.entered").exists());

    fx.release("holder");
    assert!(waiter.wait().success());
    assert!(fx.marker("holder.exited").exists());
    fx.assert_no_overlap();
}

/// A background process started by the command inherits the lane descriptor
/// too, but must not keep the lane once the command itself has exited.
#[test]
fn background_process_does_not_keep_the_lane() {
    let fx = Fixture::new();
    let script = r#""$1" --exact helper_child --nocapture --quiet </dev/null >/dev/null 2>&1 &"#;
    let mut command = sh(&fx, script);
    command
        .arg(std::env::current_exe().expect("test binary path"))
        .env(HELPER_DIR, &fx.markers)
        .env(HELPER_NAME, "daemon")
        .env(HELPER_HOLD, "1")
        .stdout(Stdio::null());
    let mut supervisor = spawn(command);
    assert!(supervisor.wait().success());
    wait_for_path(&fx.marker("daemon.entered"));

    assert!(fx.probe().status.success());
    assert!(!fx.marker("daemon.exited").exists());

    // Let the background helper finish so the test leaves nothing behind.
    fx.release("daemon");
    wait_for_path(&fx.marker("daemon.exited"));
}

/// Runs `script` under an owning `pitlane run`, with `$1` set to the pitlane
/// binary, `$2` to this test binary and `$3` to the marker directory.
fn owner_script(fx: &Fixture, script: &str) -> Command {
    let mut command = sh(fx, script);
    command
        .arg(env!("CARGO_BIN_EXE_pitlane"))
        .arg(std::env::current_exe().expect("test binary path"))
        .arg(&fx.markers)
        .env(HELPER_DIR, &fx.markers)
        .stdout(Stdio::null());
    command
}

/// Shell function that waits for a file with a bounded deadline.
const SH_WAIT_FOR: &str = r#"wait_for() {
    i=0
    while [ ! -e "$1" ]; do
        i=$((i + 1)); [ "$i" -gt 600 ] && exit 1; sleep 0.05
    done
}"#;

/// The issue #6 reproduction: a nested run on the lane its own owner holds
/// runs at once instead of deadlocking, and leaves the lane with the owner.
#[test]
fn nested_runs_share_the_owner_turn() {
    let fx = Fixture::new();
    let script = r#"
        "$1" run -- /bin/sh -c ': > "$1"' sh "$3/first.entered" &&
        "$1" run --no-wait -- /bin/sh -c ': > "$1"' sh "$3/second.entered" &&
        "$1" run -- "$1" run -- /bin/sh -c ': > "$1"' sh "$3/deep.entered" &&
        PITLANE_TEST_HELPER_NAME=owner exec "$2" --exact helper_child --nocapture --quiet
    "#;
    let mut command = owner_script(&fx, script);
    command.env(HELPER_HOLD, "1");
    let mut owner = spawn(command);
    wait_for_path(&fx.marker("owner.entered"));
    for name in ["first", "second", "deep"] {
        assert!(fx.marker(&format!("{name}.entered")).exists(), "{name}");
    }

    // The nested runs finished without releasing the owner's lane.
    assert_eq!(fx.probe().status.code(), Some(BUSY));
    fx.release("owner");
    assert!(owner.wait().success());
    assert!(fx.probe().status.success());
}

/// Nested runs started in parallel by one owner share its turn: they do not
/// wait for each other, and nobody else enters meanwhile.
#[test]
fn concurrent_nested_runs_share_the_owner_turn() {
    let fx = Fixture::new();
    let script = r#"
        for name in left right; do
            PITLANE_TEST_HELPER_NAME=$name "$1" run --no-wait -- \
                "$2" --exact helper_child --nocapture --quiet &
        done
        wait
    "#;
    let mut command = owner_script(&fx, script);
    command.env(HELPER_HOLD, "1");
    let mut owner = spawn(command);
    wait_for_path(&fx.marker("left.entered"));
    wait_for_path(&fx.marker("right.entered"));
    assert_eq!(fx.probe().status.code(), Some(BUSY));

    fx.release("left");
    fx.release("right");
    assert!(owner.wait().success());
    assert!(fx.marker("left.exited").exists());
    assert!(fx.marker("right.exited").exists());
    assert!(fx.probe().status.success());
}

/// A background process keeps the old owner's descriptor and variable after
/// that owner finished. It must queue behind a new owner like anyone else,
/// and acquire the lane normally once it is free.
#[test]
fn stale_lane_descriptor_does_not_bypass_a_new_owner() {
    let fx = Fixture::new();
    let script = format!(
        r#"(
            {SH_WAIT_FOR}
            pitlane=$1 markers=$3
            attempt() {{
                wait_for "$markers/$1.go"
                "$pitlane" run --no-wait -- /bin/sh -c ': > "$1"' sh "$markers/$1.entered"
                echo $? > "$markers/$1.tmp" && mv "$markers/$1.tmp" "$markers/$1.code"
            }}
            attempt busy
            attempt free
        ) </dev/null >/dev/null 2>&1 &"#
    );
    let mut first = spawn(owner_script(&fx, &script));
    assert!(first.wait().success());

    let mut second = spawn(fx.run_helper(&[], "second", true));
    wait_for_path(&fx.marker("second.entered"));
    fs::write(fx.marker("busy.go"), b"").unwrap();
    wait_for_path(&fx.marker("busy.code"));
    assert_eq!(fs::read_to_string(fx.marker("busy.code")).unwrap(), "75\n");
    assert!(!fx.marker("busy.entered").exists());

    fx.release("second");
    assert!(second.wait().success());
    fs::write(fx.marker("free.go"), b"").unwrap();
    wait_for_path(&fx.marker("free.code"));
    assert_eq!(fs::read_to_string(fx.marker("free.code")).unwrap(), "0\n");
    assert!(fx.marker("free.entered").exists());
    assert!(fx.probe().status.success());
}

/// The variable alone grants nothing. Copied into a process without the
/// owner's descriptor, it must not let that process skip the queue, even when
/// the named descriptor is open on the lock file itself.
#[test]
fn copied_lane_variable_does_not_grant_the_lane() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let lock_file = fx.state.join("default.lock");

    let cases = [
        ("3", "exec 3<&-"),
        ("3", "exec 3</dev/null"),
        ("3", r#"exec 3<"$2""#),
        ("3", r#"exec 3<>"$2""#),
        ("not-a-number", ":"),
        ("-1", ":"),
        ("", ":"),
    ];
    for (value, setup) in cases {
        let script =
            format!(r#"{setup}; exec "$1" run --no-wait -- /bin/sh -c ': > "$1"' sh "$3""#);
        let output = Command::new("/bin/sh")
            .args([OsStr::new("-c"), OsStr::new(&script), OsStr::new("sh")])
            .arg(env!("CARGO_BIN_EXE_pitlane"))
            .arg(&lock_file)
            .arg(fx.marker("bypass.entered"))
            .env("PITLANE_STATE_DIR", &fx.state)
            .env("PITLANE_LANE_FD", value)
            .stdin(Stdio::null())
            .output()
            .expect("run with a copied variable");
        assert_eq!(output.status.code(), Some(BUSY), "{value:?} after {setup}");
        assert!(!fx.marker("bypass.entered").exists(), "{setup}");
    }

    fx.release("holder");
    assert!(holder.wait().success());
}

/// Spawns holding helpers one at a time, each queued before the next starts.
fn queue_waiters(fx: &Fixture, names: &[&str]) -> Vec<Proc> {
    names
        .iter()
        .map(|name| {
            let waiter = spawn(fx.run_helper(&[], name, true));
            waiter.wait_for_stderr("waiting");
            waiter
        })
        .collect()
}

/// Waits until one of `names` enters and returns it. Every helper holds the
/// lane, so at most one of them can have entered.
fn next_entered(fx: &Fixture, names: &[&str]) -> String {
    let start = Instant::now();
    loop {
        let entered: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| fx.marker(&format!("{name}.entered")).exists())
            .collect();
        match entered[..] {
            [] => {}
            [name] => return name.to_string(),
            _ => panic!("several entered at once: {entered:?}"),
        }
        assert!(start.elapsed() < DEADLINE, "none of {names:?} entered");
        thread::sleep(POLL);
    }
}

fn queue_dir(fx: &Fixture) -> PathBuf {
    fx.state.join("default.queue")
}

fn tickets(fx: &Fixture) -> Vec<PathBuf> {
    let mut tickets: Vec<PathBuf> = fs::read_dir(queue_dir(fx))
        .expect("read queue directory")
        .map(|entry| entry.expect("queue entry").path())
        .filter(|path| path.extension() == Some(OsStr::new("ticket")))
        .collect();
    tickets.sort();
    tickets
}

#[test]
fn waiters_start_in_registration_order() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let names = ["w0", "w1", "w2", "w3", "w4"];
    let mut waiters = queue_waiters(&fx, &names);

    fx.release("holder");
    assert!(holder.wait().success());
    for (i, name) in names.iter().enumerate() {
        assert_eq!(next_entered(&fx, &names[i..]), *name);
        fx.release(name);
        assert!(waiters[i].wait().success());
    }
    fx.assert_no_overlap();
}

#[test]
fn newcomers_do_not_overtake_a_waiter_at_handoff() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let mut first = spawn(fx.run_helper(&[], "first", true));
    first.wait_for_stderr("waiting");

    // A stopped waiter cannot take the lane, so the handoff stays open: the
    // lane is free while a waiter is still first in line.
    send_signal(first.pid(), "STOP");
    fx.release("holder");
    assert!(holder.wait().success());
    let busy = fx.probe();
    assert_eq!(busy.status.code(), Some(BUSY));
    assert!(String::from_utf8_lossy(&busy.stderr).contains("busy"));
    let mut second = spawn(fx.run_helper(&[], "second", true));
    second.wait_for_stderr("waiting");

    send_signal(first.pid(), "CONT");
    assert_eq!(next_entered(&fx, &["first", "second"]), "first");
    fx.release("first");
    assert!(first.wait().success());
    wait_for_path(&fx.marker("second.entered"));
    fx.release("second");
    assert!(second.wait().success());
    fx.assert_no_overlap();
}

#[test]
fn killed_waiters_are_skipped_in_order() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let mut waiters = queue_waiters(&fx, &["a", "b", "c", "d"]);

    // b dies while waiting behind a.
    send_signal(waiters[1].pid(), "KILL");
    assert_eq!(waiters[1].wait().signal(), Some(SIGKILL));
    // a dies at the handoff: the lane is free and a is first in line.
    send_signal(waiters[0].pid(), "STOP");
    fx.release("holder");
    assert!(holder.wait().success());
    send_signal(waiters[0].pid(), "KILL");
    assert_eq!(waiters[0].wait().signal(), Some(SIGKILL));

    assert_eq!(next_entered(&fx, &["c", "d"]), "c");
    fx.release("c");
    assert!(waiters[2].wait().success());
    wait_for_path(&fx.marker("d.entered"));
    fx.release("d");
    assert!(waiters[3].wait().success());
    assert!(!fx.marker("a.entered").exists());
    assert!(!fx.marker("b.entered").exists());
    assert!(tickets(&fx).is_empty());
    fx.assert_no_overlap();
}

/// Tickets and the owner record hold display data only: never arguments.
#[test]
fn queue_and_owner_records_are_private_and_hold_no_arguments() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let mut waiters = queue_waiters(&fx, &["q0", "q1"]);

    let mode = fs::metadata(queue_dir(&fx)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    let queued = tickets(&fx);
    assert_eq!(queued.len(), 2);
    for record in queued.iter().chain([&fx.state.join("default.owner")]) {
        let meta = fs::symlink_metadata(record).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        let text = fs::read_to_string(record).unwrap();
        assert!(text.starts_with("pitlane-record 1\n"), "{text}");
        assert!(!text.contains("helper_child"), "{text}");
        assert!(!text.contains("PITLANE"), "{text}");
    }

    fx.release("holder");
    assert!(holder.wait().success());
    for (waiter, name) in waiters.iter_mut().zip(["q0", "q1"]) {
        wait_for_path(&fx.marker(&format!("{name}.entered")));
        fx.release(name);
        assert!(waiter.wait().success());
    }
    assert!(tickets(&fx).is_empty());
}

#[test]
fn stale_and_malformed_queue_entries_are_skipped() {
    let fx = Fixture::new();
    let queue = queue_dir(&fx);
    fs::create_dir_all(&queue).unwrap();
    for dir in [&fx.state, &queue] {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let abandoned = queue.join("00000000000000000001.ticket");
    fs::write(&abandoned, b"").unwrap();
    fs::create_dir(queue.join("00000000000000000002.ticket")).unwrap();
    std::os::unix::fs::symlink(
        fx.marker("elsewhere"),
        queue.join("00000000000000000003.ticket"),
    )
    .unwrap();
    fs::write(queue.join("not-a-number.ticket"), b"").unwrap();
    fs::write(queue.join("unrelated"), b"junk").unwrap();

    assert!(fx.probe().status.success());
    assert!(!abandoned.exists());

    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let mut waiters = queue_waiters(&fx, &["x", "y"]);
    fx.release("holder");
    assert!(holder.wait().success());
    for (i, name) in ["x", "y"].iter().enumerate() {
        assert_eq!(next_entered(&fx, &["x", "y"][i..]), *name);
        fx.release(name);
        assert!(waiters[i].wait().success());
    }
    assert!(!fx.marker("elsewhere").exists());
    fx.assert_no_overlap();
}

impl Fixture {
    /// `pitlane status [args]`, which must succeed.
    fn status(&self, args: &[&str]) -> String {
        let output = self
            .pitlane()
            .arg("status")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run status");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("status is UTF-8")
    }

    fn doctor(&self, path: &OsStr) -> Output {
        self.pitlane()
            .arg("doctor")
            .env("PATH", path)
            .stdin(Stdio::null())
            .output()
            .expect("run doctor")
    }
}

const IDLE_STATUS: &str = "Pitlane • default\n\nRUNNING\nnone\n\nWAITING\nnone\n";

fn helper_label() -> String {
    let exe = std::env::current_exe().expect("test binary path");
    exe.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn timeout_bounds_queue_time_and_keeps_the_order() {
    let fx = Fixture::new();
    let free = fx
        .pitlane()
        .args(["run", "--timeout", "1s", "--", "/bin/sh", "-c", "exit 0"])
        .status()
        .expect("run with a timeout");
    assert!(free.success());

    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let start = Instant::now();
    let mut timed = spawn(fx.run_helper(&["--timeout", "500ms"], "timed", false));
    timed.wait_for_stderr("waiting");
    let mut behind = spawn(fx.run_helper(&[], "behind", true));
    behind.wait_for_stderr("waiting");

    assert_eq!(timed.wait().code(), Some(BUSY));
    assert!(start.elapsed() >= Duration::from_millis(500));
    timed.wait_for_stderr("timed out waiting for the default lane");

    let zero = fx
        .run_helper(&["--timeout", "0"], "zero", false)
        .stdin(Stdio::null())
        .output()
        .expect("run with a zero timeout");
    assert_eq!(zero.status.code(), Some(BUSY));
    assert!(String::from_utf8_lossy(&zero.stderr).contains("busy"));

    // The waiter behind the timed-out one keeps its place and gets the lane.
    fx.release("holder");
    assert!(holder.wait().success());
    wait_for_path(&fx.marker("behind.entered"));
    fx.release("behind");
    assert!(behind.wait().success());
    for name in ["timed", "zero"] {
        assert!(!fx.marker(&format!("{name}.entered")).exists(), "{name}");
    }
    assert!(tickets(&fx).is_empty());
    fx.assert_no_overlap();
}

#[test]
fn timeout_does_not_limit_the_command() {
    let fx = Fixture::new();
    let status = fx
        .pitlane()
        .args(["run", "--timeout", "50ms", "--"])
        .args(["/bin/sh", "-c", "sleep 0.3; exit 3"])
        .status()
        .expect("run");
    assert_eq!(status.code(), Some(3));
}

#[test]
fn status_shows_the_owner_and_waiters_in_order() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&["--label", "Back end"], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let mut first = spawn(fx.run_helper(&["--label=first"], "w1", true));
    first.wait_for_stderr("waiting");
    let mut second = spawn(fx.run_helper(&[], "w2", true));
    second.wait_for_stderr("waiting");

    let text = fx.status(&[]);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[..3], ["Pitlane • default", "", "RUNNING"], "{text}");
    let row = |line: &str, start: &str, dir: &str| {
        let fields: Vec<&str> = line.split("   ").map(str::trim).collect();
        assert!(line.starts_with(start), "{line:?}");
        assert!(fields.contains(&dir), "{line:?}");
    };
    row(lines[3], "● Back end", "holder");
    assert_eq!(lines[4..6], ["", "WAITING"], "{text}");
    row(lines[6], "1 first", "w1");
    row(lines[7], &format!("2 {}", helper_label()), "w2");
    assert_eq!(lines.len(), 8, "{text}");

    let json = fx.status(&["--json"]);
    let prefix = format!(
        r#"{{"schema":1,"lane":"default","running":{{"label":"Back end","directory":"holder","pid":{},"since":"#,
        holder.pid()
    );
    assert!(json.starts_with(&prefix), "{json}");
    let first_entry = format!(
        r#""waiting":[{{"position":1,"label":"first","directory":"w1","pid":{},"#,
        first.pid()
    );
    let second_entry = format!(
        r#"{{"position":2,"label":"{}","directory":"w2","pid":{},"#,
        helper_label(),
        second.pid()
    );
    assert!(json.contains(&first_entry), "{json}");
    assert!(json.contains(&second_entry), "{json}");
    assert!(json.ends_with("}]}\n"), "{json}");
    assert!(!json.contains("helper_child") && !text.contains("helper_child"));

    fx.release("holder");
    assert!(holder.wait().success());
    for (waiter, name) in [(&mut first, "w1"), (&mut second, "w2")] {
        wait_for_path(&fx.marker(&format!("{name}.entered")));
        fx.release(name);
        assert!(waiter.wait().success());
    }
    // The finished owner's record is stale and no longer shown.
    assert!(fx.state.join("default.owner").exists());
    assert_eq!(fx.status(&[]), IDLE_STATUS);
}

#[test]
fn status_reads_without_creating_state() {
    let fx = Fixture::new();
    assert_eq!(fx.status(&[]), IDLE_STATUS);
    assert_eq!(
        fx.status(&["--json", "--lane", "cpu"]),
        "{\"schema\":1,\"lane\":\"cpu\",\"running\":null,\"waiting\":[]}\n"
    );
    assert!(!fx.state.exists());

    fs::create_dir(&fx.state).unwrap();
    fs::set_permissions(&fx.state, fs::Permissions::from_mode(0o777)).unwrap();
    let unsafe_state = fx.pitlane().arg("status").output().expect("run status");
    assert_eq!(unsafe_state.status.code(), Some(70));
    assert!(String::from_utf8_lossy(&unsafe_state.stderr).contains("state directory"));
}

#[test]
fn named_lanes_are_independent() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&["--lane", "cpu"], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));

    assert!(fx.probe().status.success());
    let busy = fx
        .pitlane()
        .args([
            "run",
            "--lane=cpu",
            "--no-wait",
            "--",
            "/bin/sh",
            "-c",
            "exit 0",
        ])
        .output()
        .expect("probe the cpu lane");
    assert_eq!(busy.status.code(), Some(BUSY));
    assert!(String::from_utf8_lossy(&busy.stderr).contains("the cpu lane is busy"));
    assert!(fx.status(&["--lane", "cpu"]).contains("holder"));
    assert_eq!(fx.status(&[]), IDLE_STATUS);
    assert!(fx.state.join("cpu.lock").is_file());

    fx.release("holder");
    assert!(holder.wait().success());
}

/// A run on another lane inside an owner's command keeps the outer lane's
/// descriptor, so a run nested further in on the outer lane still shares the
/// outer owner's turn instead of deadlocking.
#[test]
fn nested_runs_across_lanes_share_each_owner_turn() {
    let fx = Fixture::new();
    let script = r#"
        "$1" run --lane cpu --no-wait -- \
            "$1" run --no-wait -- /bin/sh -c ': > "$1"' sh "$3/inner.entered" &&
        PITLANE_TEST_HELPER_NAME=owner exec "$2" --exact helper_child --nocapture --quiet
    "#;
    let mut command = owner_script(&fx, script);
    command.env(HELPER_HOLD, "1");
    let mut owner = spawn(command);
    wait_for_path(&fx.marker("owner.entered"));
    assert!(fx.marker("inner.entered").exists());

    // The inner cpu run finished and released its lane; default is still held.
    assert_eq!(fx.probe().status.code(), Some(BUSY));
    let cpu = fx
        .pitlane()
        .args([
            "run",
            "--lane",
            "cpu",
            "--no-wait",
            "--",
            "/bin/sh",
            "-c",
            "exit 0",
        ])
        .status()
        .expect("probe the cpu lane");
    assert!(cpu.success());

    fx.release("owner");
    assert!(owner.wait().success());
}

#[test]
fn watch_prints_plain_snapshots_when_redirected() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&["--label", "watched"], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));

    let mut child = fx
        .pitlane()
        .args(["watch", "--interval", "50ms"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn watch");
    let stdout = child.stdout.take().expect("stdout pipe");
    let mut watch = Proc {
        child,
        stderr: None,
    };
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    let mut lines = Vec::new();
    while lines
        .iter()
        .filter(|l: &&String| l.starts_with("Pitlane"))
        .count()
        < 2
    {
        let remaining = DEADLINE.saturating_sub(start.elapsed());
        lines.push(rx.recv_timeout(remaining).expect("watch output"));
    }
    let second = lines
        .iter()
        .rposition(|l| l.starts_with("Pitlane"))
        .unwrap();
    assert_eq!(lines[second - 1], "", "{lines:?}");
    assert!(
        lines.iter().any(|l| l.starts_with("● watched")),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l.contains('\x1b')), "{lines:?}");

    send_signal(watch.pid(), "INT");
    assert_eq!(watch.wait().signal(), Some(SIGINT));
    fx.release("holder");
    assert!(holder.wait().success());
}

#[test]
fn doctor_diagnoses_without_changing_anything() {
    let fx = Fixture::new();
    // A different program named pitlane first on PATH. Doctor must report it
    // and never run it.
    let other = fx.workdir("other-bin");
    fs::write(
        other.join("pitlane"),
        format!("#!/bin/sh\n: > '{}'\n", fx.marker("other-ran").display()),
    )
    .unwrap();
    fs::set_permissions(other.join("pitlane"), fs::Permissions::from_mode(0o755)).unwrap();
    let ours = fx.workdir("our-bin");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_pitlane"), ours.join("pitlane")).unwrap();

    let shadowed = fx.doctor(&std::env::join_paths([&other, &ours]).unwrap());
    let text = String::from_utf8_lossy(&shadowed.stdout);
    assert!(shadowed.status.success(), "{text}");
    assert!(text.starts_with("pitlane "), "{text}");
    assert!(text.contains("warning: PATH resolves pitlane to"), "{text}");
    assert!(text.contains("also on PATH:"), "{text}");
    assert!(text.contains("created by the first run"), "{text}");
    assert!(!fx.state.exists());
    assert!(!fx.marker("other-ran").exists());

    assert!(fx.probe().status.success());
    let mut holder = spawn(fx.run_helper(&["--lane", "cpu", "--label", "busy"], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let healthy = fx.doctor(ours.as_os_str());
    let text = String::from_utf8_lossy(&healthy.stdout);
    assert!(healthy.status.success(), "{text}");
    assert!(
        text.contains("ok: PATH resolves pitlane to this executable"),
        "{text}"
    );
    assert!(
        text.contains("ok: the state directory is private"),
        "{text}"
    );
    assert!(
        text.contains("lane cpu: running \"busy\", 0 waiting"),
        "{text}"
    );
    assert!(text.contains("lane default: free, 0 waiting"), "{text}");
    fx.release("holder");
    assert!(holder.wait().success());

    fs::set_permissions(&fx.state, fs::Permissions::from_mode(0o777)).unwrap();
    let broken = fx.doctor(ours.as_os_str());
    let text = String::from_utf8_lossy(&broken.stdout);
    assert_eq!(broken.status.code(), Some(1), "{text}");
    assert!(text.contains("problem: state directory"), "{text}");
}

#[test]
fn deadline_covers_handoff_and_rechecks() {
    for with_predecessor in [false, true] {
        let fx = Fixture::new();
        let mut holder = spawn(fx.run_helper(&[], "holder", true));
        wait_for_path(&fx.marker("holder.entered"));
        let mut ahead = with_predecessor.then(|| queue_waiters(&fx, &["ahead"]).remove(0));
        let mut timed = spawn(fx.run_helper(&["--timeout=500ms"], "timed", false));
        timed.wait_for_stderr("waiting");
        let mut next = spawn(fx.run_helper(&["--timeout=10s"], "next", false));
        next.wait_for_stderr("waiting");

        // Block either the reread after cancellation or ticket removal
        // after acquiring the lane. The original deadline must still win.
        let guard = fs::File::open(queue_dir(&fx).join("lock")).unwrap();
        guard.try_lock().unwrap();
        if let Some(first) = ahead.as_mut() {
            send_signal(first.pid(), "TERM");
            assert_eq!(first.wait().signal(), Some(SIGTERM));
        }
        fx.release("holder");
        assert!(holder.wait().success());
        assert_eq!(timed.wait().code(), Some(BUSY));
        drop(guard);
        assert!(next.wait().success());
        assert!(!fx.marker("timed.entered").exists());
        assert!(!fx.marker("ahead.entered").exists());
        assert!(fx.marker("next.exited").exists());
        assert!(fx.probe().status.success());
        assert!(tickets(&fx).is_empty());
        assert!(
            fx.status(&["--json"])
                .contains(r#""running":null,"waiting":[]"#)
        );
        fx.assert_no_overlap();
    }
}

#[test]
fn closed_descriptors_protect_only_while_supervised() {
    let fx = Fixture::new();
    let script = format!(
        r#"
        {SH_WAIT_FOR}
        eval "exec $PITLANE_LANE_FD>&-"
        : > "$1/closed"
        wait_for "$1/release"
        : > "$1/done"
    "#
    );
    let mut command = sh(&fx, &script);
    command.arg(&fx.markers);
    let mut supervisor = spawn(command);
    wait_for_path(&fx.marker("closed"));
    assert_eq!(fx.probe().status.code(), Some(BUSY));
    send_signal(supervisor.pid(), "KILL");
    assert_eq!(supervisor.wait().signal(), Some(SIGKILL));
    assert!(fx.probe().status.success());
    assert!(!fx.marker("done").exists());
    fs::write(fx.marker("release"), b"").unwrap();
    wait_for_path(&fx.marker("done"));
}

#[test]
fn abrupt_child_death_at_handoff() {
    let fx = Fixture::new();
    let mut holder = spawn(fx.run_helper(&[], "holder", true));
    wait_for_path(&fx.marker("holder.entered"));
    let mut victim = spawn(sh(&fx, "kill -KILL $$"));
    victim.wait_for_stderr("waiting");
    let mut next = spawn(fx.run_helper(&[], "next", false));
    next.wait_for_stderr("waiting");
    fx.release("holder");
    assert!(holder.wait().success());
    assert_eq!(victim.wait().signal(), Some(SIGKILL));
    assert!(next.wait().success());
    assert!(fx.marker("next.exited").exists());
    assert!(
        fx.status(&["--json"])
            .contains(r#""running":null,"waiting":[]"#)
    );
    fx.assert_no_overlap();
}

/// Bounded stress run for `make test-race`.
#[test]
#[ignore = "stress test; run with make test-race"]
fn repeated_contention_never_overlaps() {
    const ROUNDS: usize = 20;
    const CONTENDERS: usize = 4;
    let fx = Fixture::new();
    for round in 0..ROUNDS {
        let mut procs: Vec<Proc> = (0..CONTENDERS)
            .map(|i| {
                let mut command = fx.run_helper(&[], &format!("r{round}-c{i}"), false);
                command.env(HELPER_DWELL_MS, "2");
                spawn(command)
            })
            .collect();
        for proc in &mut procs {
            assert!(proc.wait().success());
        }
        for i in 0..CONTENDERS {
            assert!(fx.marker(&format!("r{round}-c{i}.exited")).exists());
        }
        fx.assert_no_overlap();
    }
}
