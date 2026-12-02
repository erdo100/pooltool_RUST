"""Isolation guard of the oracle. Import it before anything imports pooltool.

pooltool creates ``Path.home()/.config/pooltool`` and writes ``general.yaml``
and the resolver YAMLs there as a side effect of ``import pooltool``
(pooltool/config/paths.py, pooltool/config/__init__.py,
pooltool/physics/resolve/resolver.py). Other pooltool installations on the
same machine share that directory, so the oracle must never touch it.

The runners (run.ps1, run.sh) redirect the home directory to oracle/.home
before Python starts. Importing this module checks, still without pooltool
loaded, that the redirect took effect and that every thread pool is pinned to
one thread; otherwise it stops the process.
"""

from __future__ import annotations

import os
import sys
from pathlib import Path

ORACLE_DIR = Path(__file__).resolve().parent
REPO_DIR = ORACLE_DIR.parent
EXPECTED_HOME = ORACLE_DIR / ".home"
FIXTURES_DIR = REPO_DIR / "fixtures"
UPSTREAM_SHA = "05297116b4972486ee3faa72eecb47891231554f"

SINGLE_THREAD_VARS = (
    "OPENBLAS_NUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "NUMBA_NUM_THREADS",
)


def _fail(msg: str) -> None:
    sys.stderr.write(f"oracle_env: {msg}\n")
    sys.stderr.write("Run the oracle through oracle/run.ps1 or oracle/run.sh.\n")
    raise SystemExit(3)


def pooltool_config_dir() -> Path:
    """The directory pooltool/config/paths.py would use, computed the same way."""
    return Path.home() / ".config/pooltool"


def check() -> None:
    if "pooltool" in sys.modules:
        _fail("pooltool was imported before the isolation check")

    home = Path.home().resolve()
    if home != EXPECTED_HOME.resolve():
        _fail(f"Path.home() is {home}, expected {EXPECTED_HOME.resolve()}")

    config_dir = pooltool_config_dir().resolve()
    if EXPECTED_HOME.resolve() not in config_dir.parents:
        _fail(f"pooltool config dir {config_dir} is outside {EXPECTED_HOME}")

    for var in SINGLE_THREAD_VARS:
        if os.environ.get(var) != "1":
            _fail(f"{var} must be 1 (is {os.environ.get(var)!r})")

    if sys.flags.hash_randomization or os.environ.get("PYTHONHASHSEED") != "0":
        _fail("PYTHONHASHSEED must be 0")


check()
