"""Exercise the local release binary with synthetic state and real launchers."""

import fcntl
import json
import os
import pty
import select
import signal
import termios
import struct
import time
from pathlib import Path
import subprocess as sp
import tempfile
import unittest

CLI = str(Path(__file__).resolve().parents[1] / "target/release/pitlane")


def read_until(stream, marker):
    deadline = time.monotonic() + 5
    data = b""
    while marker not in data:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([stream], [], [], remaining)[0]:
            raise TimeoutError("watch frame")
        chunk = os.read(stream.fileno(), 4096)
        if not chunk:
            raise EOFError("watch stopped")
        data += chunk
    return data


def title(text):
    return f"\x1b]0;▞▞ {text}\x07".encode()


class Contract(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="pitlane contract ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.state = self.root / "state"
        self.env = dict(os.environ, PITLANE_STATE_DIR=str(self.state),
                        SECRET="synthetic-secret", CLI=CLI)
        for key in ("PITLANE_LANE_FD", "PITLANE_HELD_LANES", "PITLANE_NO_TITLE"):
            self.env.pop(key, None)

    def cli(self, *args, code=0, **kwargs):
        proc = sp.Popen([CLI, *args], cwd=self.root, env=self.env, text=True,
                        start_new_session=True, stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE)
        try:
            out, err = proc.communicate(timeout=5, **kwargs)
        except sp.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.communicate(timeout=5)
            raise
        result = sp.CompletedProcess(args, proc.returncode, out, err)
        self.assertEqual(result.returncode, code, result.stderr)
        return result

    def test_watch_screen(self):
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        stream = os.fdopen(master, "rb", closefd=False)
        def settings():
            attrs = termios.tcgetattr(slave)
            # macOS sets PENDIN when returning to canonical input.
            attrs[3] &= ~getattr(termios, "PENDIN", 0)
            return attrs

        original = settings()
        for sig in (None, signal.SIGINT, signal.SIGTERM):
            with self.subTest(sig=sig):
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 16, 65, 0, 0))
                with sp.Popen([CLI, "watch", "--interval=30s"], env=dict(
                        self.env, TERM="xterm-256color", NO_COLOR="1", PITLANE_MOUSE="1"),
                        stdin=slave, stdout=slave, stderr=slave) as proc:
                    try:
                        frame = read_until(stream, b"Pitlane")
                        self.assertIn(b"\x1b[?1049h", frame)
                        self.assertNotIn(b"\n", frame)
                        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 5, 28, 0, 0))
                        resized = read_until(stream, b"Pitlane")
                        self.assertNotIn(b"\n", resized)
                        if sig:
                            proc.send_signal(sig)
                        else:
                            os.write(master, b"q")
                        self.assertEqual(proc.wait(timeout=3), -sig if sig else 0)
                        restored = read_until(stream, b"\x1b[?1049l")
                        self.assertIn(b"\x1b[?25h", restored)
                        self.assertIn(b"\x1b[?1000l", restored)
                        self.assertIn(b"\x1b[?1006l", restored)
                        self.assertEqual(settings(), original)
                    finally:
                        if proc.poll() is None:
                            proc.kill()

    def test_watch_queue(self):
        for i, label in enumerate(["build", "first", "second"]):
            self.start(self.root, "run", "--label", label, "--", "sleep", "20")
            self.until(lambda: self.snapshot()["running"] and
                       len(self.snapshot()["waiting"]) == i)
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        stream = os.fdopen(master, "rb", closefd=False)
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 5, 50, 0, 0))
        with sp.Popen([CLI, "watch", "--interval=50ms"], stdin=slave, stdout=slave,
                      stderr=slave, env=dict(self.env, TERM="xterm", PITLANE_MOUSE="1")) as proc:
            try:
                frame = read_until(stream, b"quit")
                self.assertIn(b"build", frame)
                self.assertIn(b"first", frame)
                self.assertNotIn(b"second", frame)
                self.assertIn(b"\x1b[?1006h", frame)
                os.write(master, b"\x1b[B")
                delta = read_until(stream, b"second")
                os.write(master, b"k")
                delta += read_until(stream, b"first")
                self.assertNotIn(b"\x1b[2J", delta)
                self.assertNotIn(b"\n", frame + delta)
                os.write(master, b"\x1b[<65;6;4M")
                read_until(stream, b"second")
                os.write(master, b"\x1b[<0;6;4M\x1b[<0;6;4m")
                detail = read_until(stream, b"PID")
                self.assertIn(b"second", detail)
                os.write(master, b"\r")
                read_until(stream, b"build")
                os.write(master, b"\x1b[<0;4;5M")
                self.assertEqual(proc.wait(timeout=3), 0)
            finally:
                if proc.poll() is None:
                    proc.kill()

    def test_launchers(self):
        self.cli("run", "--", "sh", "-c", '"$CLI" run --no-wait -- true')
        python = """
import os, subprocess, sys
fds = tuple(map(int, os.environ["PITLANE_LANE_FD"].split(",")))
sys.exit(subprocess.call([os.environ["CLI"], "run", "--", "true"],
                         pass_fds=fds if sys.argv[1] == "pass" else ()))
"""
        node = """
const stdio = ['inherit', 'inherit', 'inherit'];
if (process.argv[1] === 'pass') {
  for (const fd of process.env.PITLANE_LANE_FD.split(',').map(Number))
    stdio[fd] = fd;
}
require('child_process').spawn(process.env.CLI, ['run', '--', 'true'], {stdio})
  .on('exit', code => process.exit(code ?? 1));
"""
        for launcher in [("python3", "-c", python), ("node", "-e", node)]:
            with self.subTest(launcher[0]):
                self.cli("run", "--", *launcher, "pass")
                lost = self.cli("run", "--", *launcher, "drop", code=75)
                self.assertIn("descriptor", lost.stderr)
                self.assertNotIn("waiting for", lost.stderr)

    def test_queue_guard(self):
        self.cli("run", "--", "true")
        queue = self.state / "default.queue"
        for flag in ("--timeout=50ms", "--timeout=0", "--no-wait"):
            with self.subTest(flag), (queue / "lock").open() as guard:
                fcntl.flock(guard, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.cli("run", flag, "--", "touch", "started", code=75)
                self.assertFalse((self.root / "started").exists())
        self.cli("run", "--no-wait", "--", "true")
        self.assertFalse(list(queue.glob("*.ticket")))


    def start(self, cwd, *args, **kwargs):
        proc = sp.Popen(["/bin/sh", "-c", 'exec "$CLI" "$@"', "sh", *args],
                        cwd=cwd, env=self.env, start_new_session=True,
                        stdout=sp.PIPE, stderr=sp.PIPE, **kwargs)

        def cleanup():
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.communicate(timeout=5)

        self.addCleanup(cleanup)
        return proc

    def snapshot(self):
        data = json.loads(self.cli("status", "--json").stdout)
        self.assertEqual((data["schema"], data["lane"]), (1, "default"))
        return data

    def until(self, ready):
        deadline = time.monotonic() + 5
        while not ready():
            if time.monotonic() >= deadline:
                self.fail("barrier deadline exceeded")
            time.sleep(.01)

    def test_projects(self):
        a, b, linked, plain = [self.root / name for name in
                               ("api", "web", "linked", "no git")]
        plain.mkdir()

        def git(*args):
            sp.run(["git", *args], cwd=self.root, timeout=5, capture_output=True,
                   check=True, env=dict(self.env, GIT_CONFIG_GLOBAL=os.devnull,
                                        GIT_CONFIG_NOSYSTEM="1"))

        for repo in (a, b):
            git("init", repo)
        git("-C", a, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
            "commit", "--allow-empty", "-m", "fixture")
        git("-C", a, "worktree", "add", "--detach", linked)

        gate = """
import pathlib, time
root = pathlib.Path.cwd().parent
(root / "active").mkdir()
with (root / "order").open("a") as log:
    print(pathlib.Path.cwd().name, file=log)
end = time.monotonic() + 12
while not pathlib.Path("release").exists():
    if time.monotonic() >= end:
        raise SystemExit(1)
    time.sleep(.01)
(root / "active").rmdir()
"""
        dirs = [a, b, linked, plain]
        procs = []
        order = self.root / "order"
        for i, cwd in enumerate(dirs):
            proc = self.start(cwd, "run", "--label", cwd.name, "--", "python3",
                              "-c", gate, "private-argument")
            procs.append(proc)
            if i == 0:
                self.until(lambda: order.exists() and order.read_text() == "api\n")
            else:
                self.until(lambda: len(self.snapshot()["waiting"]) == i)
        self.cli("run", "--no-wait", "--", "false", code=75)
        self.cli("run", "--lane=cpu", "--no-wait", "--", "true")
        data = self.snapshot()
        rows = [data["running"], *data["waiting"]]
        for i, (row, cwd, proc) in enumerate(zip(rows, dirs, procs)):
            self.assertEqual((row["label"], row["directory"], row["pid"]),
                             (cwd.name, cwd.name, proc.pid))
            self.assertIsInstance(row["since"], int)
            self.assertGreaterEqual(row["elapsed_seconds"], 0)
            if i:
                self.assertEqual(row["position"], i)

        status = self.cli("status").stdout
        doctor = self.cli("doctor").stdout
        self.assertIn('lane default: running "api", 3 waiting', doctor)
        watch = self.start(plain, "watch", "--interval=50ms")
        frame = read_until(watch.stdout, b"no git").decode()
        for cwd in dirs:
            self.assertIn(cwd.name, status)
            self.assertIn(cwd.name, frame)
        self.assertNotIn("\x1b", frame)
        watch.terminate()
        watch.communicate(timeout=5)
        for text in (frame, status, doctor, json.dumps(data)):
            for secret in ("synthetic-secret", "private-argument", "PITLANE_LANE_FD"):
                self.assertNotIn(secret, text)

        for i, (cwd, proc) in enumerate(zip(dirs, procs)):
            self.until(lambda: len(order.read_text().splitlines()) >= i + 1)
            self.assertEqual(order.read_text().splitlines(), [d.name for d in dirs[:i+1]])
            (cwd / "release").touch()
            out, err = proc.communicate(timeout=5)
            self.assertEqual((proc.returncode, out), (0, b""))
            self.assertEqual(err, b"pitlane: waiting for the default lane\n"
                             b"pitlane: acquired the default lane\n" if i else b"")
        self.assertIsNone(self.snapshot()["running"])
        self.assertEqual(self.snapshot()["waiting"], [])

    def test_streams(self):
        script = 'printf "%s|%s|%s|%s|" "$PWD" "$SECRET" "$1" "$2"; cat; echo err >&2; exit 42'
        result = self.cli("run", "--", "sh", "-c", script, "sh", "a b", "",
                          input="stdin", code=42)
        self.assertEqual(result.stdout, f"{self.root}|synthetic-secret|a b||stdin")
        self.assertEqual(result.stderr, "err\n")
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        sp.run([CLI, "run", "--", "sh", "-c", "test -t 0 && test -t 1 && test -t 2"],
               env=self.env, cwd=self.root, stdin=slave, stdout=slave, stderr=slave,
               timeout=5, check=True)

    def terminal(self, *command, cwd=None, **env):
        """Start a command as the foreground job of its own terminal."""
        master, slave = pty.openpty()
        self.addCleanup(os.close, slave)
        stream = os.fdopen(master, "rb", buffering=0)
        self.addCleanup(stream.close)
        proc = sp.Popen(command, cwd=cwd or self.root,
                        env={**self.env, "TERM": "xterm-256color", **env},
                        stdin=slave, stdout=slave, stderr=slave, start_new_session=True,
                        preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0))
        self.addCleanup(self.finish, proc, stream)
        self.addCleanup(proc.kill)
        return proc, stream

    def hold(self, name, label):
        """Hold the lane, or queue for it, from a directory called name."""
        cwd = self.root / name
        cwd.mkdir()
        return self.start(cwd, "run", "--label", label, "--", "sleep", "30")

    def stop(self, proc):
        os.killpg(proc.pid, signal.SIGKILL)
        proc.communicate(timeout=5)

    def drain(self, stream):
        data = b""
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and select.select([stream], [], [], 0.1)[0]:
            chunk = os.read(stream.fileno(), 4096)
            if not chunk:  # macOS revokes the terminal when its leader exits.
                break
            data += chunk
        return data

    def finish(self, proc, stream):
        """Wait for exit while reading, because macOS holds an exiting terminal
        leader until its output is read. Returns that output."""
        data = b""
        deadline = time.monotonic() + 5
        while proc.poll() is None:
            self.assertLess(time.monotonic(), deadline, "terminal command still running")
            if select.select([stream], [], [], 0.01)[0]:
                data += os.read(stream.fileno(), 4096)
        return data + self.drain(stream)

    def test_watch_title(self):
        _, idle = self.terminal(CLI, "watch")
        read_until(idle, title("Pitlane"))
        _, cpu = self.terminal(CLI, "watch", "--lane", "cpu")
        read_until(cpu, title("Pitlane · cpu"))
        self.hold("a-very-long-project-name", "build")
        self.until(lambda: self.snapshot()["running"])
        read_until(idle, "\x1b]0;▞▞ A-very-long-pro… › Build 00:0".encode())
        self.hold("web", "tests")
        self.until(lambda: self.snapshot()["waiting"])
        read_until(idle, " +1\x07".encode())
        # The dashboard draws its footer last. Without it, snapshots are plain.
        for env, end in (({"PITLANE_NO_TITLE": "1"}, b"UTC"), ({"TERM": "dumb"}, b"WAITING")):
            with self.subTest(env):
                _, quiet = self.terminal(CLI, "watch", "--interval", "1s", **env)
                frames = read_until(quiet, end) + read_until(quiet, b"00:0")
                self.assertNotIn(b"\x1b]0;", frames)

    def test_run_title(self):
        proc, free = self.terminal(CLI, "run", "--", "true")
        self.assertEqual(self.finish(proc, free), b"")
        self.assertEqual(proc.returncode, 0)

        owner = self.hold("api", "build")
        self.until(lambda: self.snapshot()["running"])
        ahead = self.hold("lib", "lint")
        self.until(lambda: len(self.snapshot()["waiting"]) == 1)
        web = self.root / "web"
        web.mkdir()
        # The command sets its own title and outlives several refreshes.
        proc, stream = self.terminal(
            CLI, "run", "--label", "te\x1bsts", "--", "sh", "-c",
            "printf '\\033]0;own\\007'; sleep 1.5; exit 3", cwd=web)
        read_until(stream, title("Web › Te?sts #2"))
        self.stop(ahead)
        read_until(stream, title("Web › Te?sts #1"))
        self.stop(owner)
        tail = read_until(stream, b"\x1b]0;own\x07")
        self.assertIn(title("Web › Te?sts"), tail)
        self.assertNotIn(b"\x1b]0;", self.finish(proc, stream))
        self.assertEqual(proc.returncode, 3)

    def test_run_title_stays_silent(self):
        owner = self.hold("api", "build")
        self.until(lambda: self.snapshot()["running"])
        run = [CLI, "run", "--", "true"]
        # Job control puts the run in a background process group.
        background = ["sh", "-c", 'set -m; "$CLI" run -- true & wait']
        jobs = [self.terminal(*run, PITLANE_NO_TITLE="1"),
                self.terminal(*run, TERM="dumb"),
                self.terminal(*background)]
        self.until(lambda: len(self.snapshot()["waiting"]) == len(jobs))
        time.sleep(1.2)  # Past the first refresh.
        self.stop(owner)
        for proc, stream in jobs:
            output = self.finish(proc, stream)
            self.assertEqual(proc.returncode, 0)
            self.assertIn(b"acquired", output)
            self.assertNotIn(b"\x1b]0;", output)

    def test_opposite_order(self):
        script = """
import os, pathlib, subprocess, sys, time
other = sys.argv[1]
def barrier(stage):
    pathlib.Path(stage + sys.argv[2]).touch()
    end = time.monotonic() + 5
    while not pathlib.Path(stage + other).exists():
        if time.monotonic() >= end:
            raise SystemExit(1)
        time.sleep(.01)
barrier("held")
code = subprocess.call([os.environ["CLI"], "run", "--lane", other,
                        "--timeout=150ms", "--", "false"], timeout=3,
                       pass_fds=(int(os.environ["PITLANE_LANE_FD"]),))
barrier("done")
sys.exit(code)
"""
        procs = [self.start(self.root, "run", "--lane", lane, "--", "python3",
                            "-c", script, other, lane) for lane, other in ("ab", "ba")]
        for proc in procs:
            _, err = proc.communicate(timeout=8)
            self.assertEqual(proc.returncode, 75)
            self.assertIn(b"timed out", err)

    def test_records(self):
        self.assertIsNone(self.snapshot()["running"])
        self.assertFalse(self.state.exists())
        queue = self.state / "default.queue"
        queue.mkdir(parents=True)
        owner = self.state / "default.owner"
        owner.write_text("pitlane-record 1\nlabel stale\n")
        self.assertIsNone(self.snapshot()["running"])
        self.assertFalse((queue / "lock").exists())
        owner.write_text("malformed synthetic-secret")
        with owner.open() as file:
            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.assertEqual(self.snapshot()["running"]["label"], "")
            self.assertNotIn("synthetic-secret", self.cli("status").stdout)
        self.cli("run", "--", "true")
        self.state.chmod(0o777)
        self.cli("status", code=70)
        self.cli("doctor", code=1)
        self.cli("run", "--", "false", code=70)
        self.state.chmod(0o700)
        link = self.root / "link"
        link.symlink_to(self.state)
        self.env["PITLANE_STATE_DIR"] = str(link)
        self.cli("status", code=70)
        self.cli("run", "--", "false", code=70)
        self.env["PITLANE_STATE_DIR"] = str(self.state)
        target = self.root / "absent"
        (self.state / "other.lock").symlink_to(target)
        self.cli("run", "--lane=other", "--", "false", code=70)
        self.assertFalse(target.exists())


if __name__ == "__main__":
    unittest.main()
