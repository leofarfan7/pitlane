"""Check the guide's controller hook in a disposable project."""
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

guide = (Path(__file__).resolve().parents[1] / "docs/integration.md").read_text()
hook = guide.split("```python\n", 1)[1].split("```", 1)[0]
binary = str(Path(sys.argv[1]).resolve())


def run(*args, expected=0, **extra):
    with subprocess.Popen(args, cwd=root, env={**env, **extra},
                          stdout=subprocess.PIPE if expected else None,
                          start_new_session=True) as proc:
        try:
            output, _ = proc.communicate(timeout=60)
            code = proc.returncode
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait(timeout=5)
            raise
        if code != expected:
            raise RuntimeError(f"{args} returned {code}, expected {expected}: {output}")


with tempfile.TemporaryDirectory(prefix="pytest recipe ") as tmp:
    root = Path(tmp)
    (root / "pitlane").symlink_to(binary)
    env = dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"],
               PITLANE_STATE_DIR=str(root / "state"), CI="")
    for key in ("DIRECT", "PITLANE_LANE_FD", "PITLANE_HELD_LANES", "PYTEST_ADDOPTS",
                "PYTEST_XDIST_WORKER", "PROJECT_PYTEST_RESTART"):
        env.pop(key, None)
    script = Path(__file__).resolve().parents[1] / "scripts/test-recipes.sh"
    run(str(script), binary, TMPDIR=tmp)
    (root / "conftest.py").write_text(hook)
    (root / "test_direct.py").write_text("""
import json, os, subprocess
from pathlib import Path

def test_controller():
    if os.getenv("DIRECT"):
        assert "PITLANE_HELD_LANES" not in os.environ
        return
    state = json.loads(subprocess.check_output(
        ["pitlane", "status", "--json"], timeout=5))
    assert not state["waiting"]
    assert state["running"]["label"] == "pytest"
    Path(os.getenv("PYTEST_XDIST_WORKER", "single")).write_text(
        str(state["running"]["pid"]))

def test_failure():
    assert False
""")
    selection = ["-q", "-k", "controller and not failure"]
    run("pytest", *selection)
    assert (root / "single").exists()
    run(sys.executable, "-m", "pytest", "-n", "2", "--dist=each", *selection)
    assert (root / "gw0").read_text() == (root / "gw1").read_text()
    run("pytest", "-q", "-k", "failure", expected=1)
    run("pytest", *selection, CI="1", DIRECT="1")
    run(sys.executable, "-m", "pytest", *selection, PATH=tmp + "/empty", DIRECT="1")
    run(binary, "run", "--no-wait", "--", "/usr/bin/true")
