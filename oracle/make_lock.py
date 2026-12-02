"""Write `pip freeze` of the running interpreter to oracle/requirements.lock.txt.

Usage: <venv python> oracle/make_lock.py <lock path>

The lock is the resolution on the machine that produced the reference data.
Two packages differ by platform and get environment markers so that the same
lock installs on Windows, Linux and macOS:

- panda3d: pooltool pins a shaderpipeline development build from
  archive.panda3d.org on Windows and Linux, and a 1.10 release on macOS. The
  oracle never renders, so the macOS build is left to pooltool's own
  requirement.
- colorama: a Windows-only dependency of click.

Does not import pooltool.
"""

from __future__ import annotations

import platform
import subprocess
import sys

MARKERS = {
    "panda3d": 'sys_platform != "darwin"',
    "colorama": 'sys_platform == "win32"',
}


def main() -> None:
    out_path = sys.argv[1]
    # pip freeze runs here rather than in a shell pipe: Windows PowerShell 5.1
    # re-encodes piped text and puts a byte order mark in front of it.
    frozen = subprocess.run(
        [sys.executable, "-m", "pip", "freeze", "--disable-pip-version-check"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    lines = [line.strip().lstrip(chr(0xFEFF)) for line in frozen.splitlines()]
    lines = [line for line in lines if line and not line.startswith("#")]

    body = []
    for line in sorted(lines, key=lambda s: s.lower()):
        name = line.split("==")[0].split(" @ ")[0].strip().lower()
        if name in MARKERS:
            line = f"{line} ; {MARKERS[name]}"
        body.append(line)

    header = [
        "# Resolved environment of the pooltool oracle (pip freeze, see make_lock.py).",
        f"# Produced with Python {platform.python_version()} on "
        f"{platform.system()} {platform.machine()}.",
        "# Install: oracle/setup.ps1 (Windows) or oracle/setup.sh (Linux, macOS).",
        "# panda3d needs --extra-index-url https://archive.panda3d.org/simple/",
    ]
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(header + body) + "\n")


if __name__ == "__main__":
    main()
