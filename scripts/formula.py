"""Verify a complete candidate and emit the Pitlane formula to stdout."""

import argparse
import hashlib
from pathlib import Path
import re


def formula(directory, version, source, local):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.]+)?", version):
        raise ValueError("invalid version")
    if not re.fullmatch("[0-9a-f]{40}", source):
        raise ValueError("expected full source SHA")
    manifest = (directory / "MANIFEST.txt").read_text()
    sums = (directory / "SHA256SUMS").read_text()
    if not manifest.startswith(f"pitlane {version}\nsource: {source}\n"):
        raise ValueError("manifest version or source mismatch")
    if manifest.partition("\nSHA256SUMS:\n")[2] != sums:
        raise ValueError("manifest checksums differ from SHA256SUMS")

    platforms = {"darwin": "macos", "linux": "linux"}
    arches = {"arm64": "arm", "amd64": "intel"}
    files = [f"pitlane-{version}-{os}-{arch}.tar.gz" for os in platforms for arch in arches]
    expected = set(files) | {"install.sh", "SHA256SUMS", "MANIFEST.txt"}
    if {entry.name for entry in directory.iterdir()} != expected:
        raise ValueError("unexpected or incomplete release asset set")
    hashes = {}
    for name in files + ["install.sh"]:
        digest = hashlib.sha256((directory / name).read_bytes()).hexdigest()
        hashes[name] = digest
    if sorted(sums.splitlines()) != sorted(f"{digest}  {name}" for name, digest in hashes.items()):
        raise ValueError("missing, duplicate or incorrect asset checksum")

    base = f"https://github.com/leofarfan7/pitlane/releases/download/v{version}"
    if local:
        base = directory.resolve().as_uri()
    elif "-" in version:
        raise ValueError("use --local for development and prerelease builds")

    lines = [
        "class Pitlane < Formula",
        '  desc "Serialize foreground commands across local projects"',
        '  homepage "https://github.com/leofarfan7/pitlane"',
        f'  version "{version}"',
        '  license "MIT"',
    ]
    for os, system in platforms.items():
        lines.extend(["", f"  on_{system} do"])
        for arch, cpu in arches.items():
            name = f"pitlane-{version}-{os}-{arch}.tar.gz"
            lines.extend([
                f"    on_{cpu} do",
                f'      url "{base}/{name}"',
                f'      sha256 "{hashes[name]}"',
                "    end",
                "",
            ])
        lines[-1] = "  end"
    lines.extend([
        "",
        "  on_arm do",
        "    depends_on arch: :arm64",
        "  end",
        "",
        "  on_intel do",
        "    depends_on arch: :x86_64",
        "  end",
        "",
        "  def install",
        '    bin.install "pitlane"',
        "  end",
        "",
        "  test do",
        '    ENV["PITLANE_STATE_DIR"] = (testpath/"state").to_s',
        '    assert_equal "pitlane #{version}", shell_output("#{bin}/pitlane --version").strip',
        '    system bin/"pitlane", "doctor"',
        '    assert_equal "ok", shell_output("#{bin}/pitlane run -- echo ok").strip',
        "  end",
        "end",
    ])
    return "\n".join(lines)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("version")
    parser.add_argument("source")
    parser.add_argument("--local", action="store_true", help="use file URLs for disposable tests")
    args = parser.parse_args()
    try:
        print(formula(args.directory, args.version, args.source, args.local))
    except (OSError, ValueError) as error:
        parser.error(str(error))
