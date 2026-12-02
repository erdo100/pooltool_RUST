"""Fetch the upstream tests/ directory at the pinned commit into oracle/.upstream/ (git-ignored).

    python oracle/fetch_upstream.py            (called by setup.ps1 / setup.sh; needs git and network)

The oracle copies the data files under upstream tests/ into fixtures/upstream_tests/. The installed
pooltool package does not ship tests/, so they come from here. Set ORACLE_UPSTREAM_TESTS to the path of an
existing tests/ directory of the same commit to skip the download.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

SHA = "05297116b4972486ee3faa72eecb47891231554f"
URL = "https://github.com/ekiefl/pooltool"
DEST = Path(__file__).resolve().parent / ".upstream"


def run(*cmd: str, cwd: Path | None = None) -> None:
    subprocess.run(cmd, cwd=cwd, check=True)


def main() -> None:
    marker = DEST / "tests" / "_helpers.py"
    if marker.exists():
        print(f"{DEST / 'tests'} exists")
        return
    DEST.mkdir(exist_ok=True)
    if not (DEST / ".git").exists():
        run("git", "init", "-q", str(DEST))
    run("git", "fetch", "-q", "--depth", "1", URL, SHA, cwd=DEST)
    run("git", "checkout", "-q", "FETCH_HEAD", "--", "tests", cwd=DEST)
    print(f"fetched tests/ of {SHA[:8]} into {DEST}")


if __name__ == "__main__":
    sys.exit(main())
