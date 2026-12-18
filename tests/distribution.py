"""Offline release checks with a synthetic repository and asset directory."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
SHA = "a" * 40


class Distribution(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def invoke(self, *args, **env):
        return subprocess.run(
            args, cwd=self.root, text=True, capture_output=True, timeout=10,
            env={"PATH": f"{self.root}:{os.environ['PATH']}", "HOME": str(self.root), **env},
        )

    def test_release_gates(self):
        (self.root / "scripts").mkdir()
        shutil.copy(ROOT / "scripts/release-notes.sh", self.root / "scripts")
        (self.root / "Cargo.toml").write_text('version = "1.2.3"\n')
        (self.root / "LICENSE").write_text("fixture")
        (self.root / "CHANGELOG.md").write_text("## 1.2.3\n\nApproved\n")
        for name, body in {
            "git": 'echo "$TAG"',
            "gh": """case "$*" in
                */git/ref/*) echo "$MAIN" ;;
                */check-runs*) echo "$RESULT" ;;
                */releases*) echo "$RELEASE" ;;
                *) exit 2 ;;
            esac""",
        }.items():
            program = self.root / name
            program.write_text("#!/bin/sh\n" + body + "\n")
            program.chmod(0o755)
        env = dict(GITHUB_REPOSITORY="demo/demo", GITHUB_REF="refs/heads/main",
                   GITHUB_SHA=SHA, SHA=SHA, MAIN=SHA, RESULT="success",
                   VERSION="1.2.3", PUBLISH="true",
                   NOTES_SHA256=hashlib.sha256(b"Approved\n").hexdigest())

        def validate(**changes):
            return self.invoke("bash", ROOT / "scripts/validate-release.sh", **(env | changes))

        for mode in ("true", "false"):
            result = validate(PUBLISH=mode)
            self.assertEqual(result.returncode, 0, result.stderr)
        for key, value in dict(GITHUB_REF="refs/heads/other", SHA="b" * 40, MAIN="b" * 40,
                               RESULT="failure", TAG="exists", RELEASE="v1.2.3",
                               VERSION="1.2.4", NOTES_SHA256="changed").items():
            with self.subTest(key=key):
                self.assertNotEqual(validate(**{key: value}).returncode, 0)
        self.assertNotEqual(validate(PUBLISH="false", TAG="exists").returncode, 0)

    def test_formula_requires_verified_assets(self):
        assets = ["install.sh"] + [
            f"pitlane-1.2.3-{system}-{cpu}.tar.gz"
            for system in ("darwin", "linux") for cpu in ("amd64", "arm64")
        ]
        sums = ""
        for name in assets:
            (self.root / name).write_bytes(name.encode())
            sums += f"{hashlib.sha256(name.encode()).hexdigest()}  {name}\n"
        (self.root / "SHA256SUMS").write_text(sums)
        (self.root / "MANIFEST.txt").write_text(f"pitlane 1.2.3\nsource: {SHA}\n\nSHA256SUMS:\n{sums}")
        command = ["python3", ROOT / "scripts/formula.py", ".", "1.2.3"]
        result = self.invoke(*command, SHA)
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in assets[1:]:
            self.assertIn(f"/releases/download/v1.2.3/{name}", result.stdout)
            self.assertIn(hashlib.sha256(name.encode()).hexdigest(), result.stdout)
        self.assertNotEqual(self.invoke(*command, "b" * 40).returncode, 0)
        extra = self.root / "unverified"
        extra.touch()
        self.assertNotEqual(self.invoke(*command, SHA).returncode, 0)
        extra.unlink()
        (self.root / assets[1]).write_bytes(b"corrupt")
        self.assertNotEqual(self.invoke(*command, SHA).returncode, 0)


if __name__ == "__main__":
    unittest.main()
