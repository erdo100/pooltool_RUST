"""Copy every non-python file under upstream tests/ unchanged -> fixtures/upstream_tests/<path>."""

from __future__ import annotations

import shutil
from pathlib import Path

import common as c

SKIP_SUFFIXES = {".py", ".pyc"}
SKIP_DIRS = {"__pycache__"}


def generate(out: Path) -> None:
    src = c.UPSTREAM_TESTS
    if not (src / "_helpers.py").exists():
        raise SystemExit(f"{src} not found: run oracle/fetch_upstream.py or set ORACLE_UPSTREAM_TESTS")
    n = 0
    total = 0
    for path in sorted(src.rglob("*")):
        if not path.is_file() or path.suffix in SKIP_SUFFIXES or any(p in SKIP_DIRS for p in path.parts):
            continue
        rel = path.relative_to(src)
        dst = out / "upstream_tests" / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, dst)
        n += 1
        total += path.stat().st_size
    c.say(f"  upstream_tests: {n} files, {total} bytes")
