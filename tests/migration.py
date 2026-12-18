"""Rehearse a coordinated switch. The legacy runner is a model, not a port."""

from contextlib import contextmanager
import os
from pathlib import Path
import select
import signal
import subprocess as sp
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / "target/release/pitlane"
PYTHON = sys.executable
LEGACY = """\
import fcntl, os, sys
lock = open(os.environ["HOME"] + "/legacy.lock", "a")
try:
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    print("waiting", file=sys.stderr, flush=True)
    fcntl.flock(lock, fcntl.LOCK_EX)
os.set_inheritable(lock.fileno(), True)
os.environ["LEGACY_FD"] = str(lock.fileno())
os.execv(sys.argv[1], sys.argv[1:])
"""

# Each project pins a runner. Admission stays closed while pins change.
LAUNCHER = """\
import os, sys
from pathlib import Path
pin = Path("runner").read_text()
if pin != Path("../admit").read_text():
    sys.exit(78)
if pin == "legacy":
    cmd = [sys.executable, "../legacy.py"]
elif pin == "rust":
    cmd = ["../pitlane", "run", "--"]
else:
    sys.exit(78)
os.execv(cmd[0], cmd + sys.argv[1:] + ["-n", "2"])
"""
HOLD = [PYTHON, "-c", "import sys; print('ready', flush=True); sys.stdin.read()"]
PROBE = [PYTHON, "-c", "import sys; print(*sys.argv[1:])", "entered"]


@contextmanager
def process(cmd, cwd, env):
    proc = sp.Popen(cmd, cwd=cwd, env=env, stdin=sp.PIPE, stdout=sp.PIPE,
                    stderr=sp.PIPE, start_new_session=True)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            os.killpg(proc.pid, signal.SIGKILL)
        proc.communicate(timeout=5)


def expect(stream, marker):
    if not select.select([stream], [], [], 5)[0] or marker not in os.read(stream.fileno(), 4096):
        raise AssertionError(f"missing {marker!r}")


class Migration(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="migration ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.env = dict(HOME=str(self.root), PITLANE_STATE_DIR=str(self.root / "state"),
                        PATH=os.defpath)
        (self.root / "legacy.py").write_text(LEGACY)
        (self.root / "pitlane").symlink_to(CLI)
        self.old = [PYTHON, str(self.root / "legacy.py")]
        self.new = [str(CLI), "run", "--"]

    def check_run(self, cmd, cwd, code, output):
        with process(cmd, cwd, self.env) as proc:
            out, err = proc.communicate(timeout=5)
            self.assertEqual(proc.returncode, code, err)
            self.assertEqual(out, output)

    def test_split_locks(self):
        for owner, other in [(self.old, self.new), (self.new, self.old)]:
            with self.subTest(owner=owner), process(owner + HOLD, self.root, self.env) as active:
                expect(active.stdout, b"ready")
                self.check_run(other + PROBE, self.root, 0, b"entered\n")
                # The inner call must still contend for its own lock.
                with process(other + owner + PROBE, self.root, self.env) as nested:
                    expect(nested.stderr, b"waiting")
                    os.killpg(nested.pid, signal.SIGTERM)
                    self.assertEqual(nested.communicate(timeout=5)[0], b"")
                    self.assertEqual(nested.returncode, -signal.SIGTERM)
                self.assertIsNone(active.poll())
                active.communicate(timeout=5)
                self.assertEqual(active.returncode, 0)

    def test_switch_and_restore(self):
        projects = [self.root / name for name in ("alpha", "beta", "gamma")]
        for project in projects:
            sp.run(["git", "init", "-q", str(project)], env=dict(self.env, TMPDIR=str(self.root)),
                   check=True, timeout=5)
            (project / "launch.py").write_text(LAUNCHER)
            (project / "runner").write_text("legacy")

        launch = [PYTHON, "launch.py"]
        gate = self.root / "admit"
        for version in ("legacy", "rust", "legacy"):
            gate.write_text("closed")
            for project in projects:
                (project / "runner").write_text(version)
                self.check_run(launch + PROBE, project, 78, b"")
            gate.write_text(version)
            stale = projects[1] / "runner"
            stale.write_text("legacy" if version == "rust" else "rust")
            self.check_run(launch + PROBE, projects[1], 78, b"")
            stale.write_text(version)
            with process(launch + HOLD, projects[0], self.env) as active:
                expect(active.stdout, b"ready")
                with process(launch + PROBE, projects[1], self.env) as waiter:
                    expect(waiter.stderr, b"waiting")
                    waiter.terminate()
                    self.assertEqual(waiter.wait(timeout=5), -signal.SIGTERM)
                    self.assertEqual(waiter.communicate(timeout=5)[0], b"")
                with process(launch + PROBE, projects[2], self.env) as next_job:
                    expect(next_job.stderr, b"waiting")
                    # Freeze new admissions before draining previously admitted jobs.
                    gate.write_text("closed")
                    self.check_run(launch + PROBE, projects[1], 78, b"")
                    active.communicate(timeout=5)
                    self.assertEqual(active.returncode, 0)
                    self.assertEqual(next_job.communicate(timeout=5)[0], b"entered -n 2\n")
                    self.assertEqual(next_job.returncode, 0)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--binary"]:
        CLI = Path(sys.argv[2]).resolve(strict=True)
        del sys.argv[1:3]
    unittest.main()
