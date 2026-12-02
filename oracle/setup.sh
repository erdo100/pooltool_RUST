#!/usr/bin/env bash
# Create oracle/.venv with pooltool at the pinned upstream commit (Linux, macOS).
#
#   oracle/setup.sh                    install from requirements.lock.txt
#   oracle/setup.sh --unlocked         resolve afresh and rewrite the lock
#   PYTHON=python3.12 oracle/setup.sh
#
# Python 3.10 to 3.13 is required (pooltool 0.6.0: requires-python >=3.10,<3.14).
# Nothing here imports pooltool; the first import happens through run.sh, which
# redirects the home directory to oracle/.home first.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SHA="05297116b4972486ee3faa72eecb47891231554f"
VENV="$HERE/.venv"
LOCK="$HERE/requirements.lock.txt"
PACKAGE="pooltool-billiards @ git+https://github.com/ekiefl/pooltool@$SHA"

UNLOCKED=0
if [ "${1:-}" = "--unlocked" ]; then
    UNLOCKED=1
fi

# panda3d comes from archive.panda3d.org on Linux (a shaderpipeline build that
# is not on PyPI); on macOS pooltool takes a 1.10 release from PyPI.
INDEX_ARGS=()
if [ "$(uname -s)" != "Darwin" ]; then
    INDEX_ARGS=(--extra-index-url https://archive.panda3d.org/simple/)
fi

find_python() {
    if [ -n "${PYTHON:-}" ]; then
        echo "$PYTHON"
        return
    fi
    for candidate in python3.13 python3.12 python3.11 python3.10 python3; do
        if command -v "$candidate" >/dev/null 2>&1 &&
            "$candidate" -c 'import sys; sys.exit(0 if (3, 10) <= sys.version_info[:2] <= (3, 13) else 1)'; then
            echo "$candidate"
            return
        fi
    done
    echo "No Python 3.10 to 3.13 found. Set PYTHON=<interpreter>." >&2
    exit 1
}

PY="$(find_python)"
"$PY" -c 'import sys; assert (3, 10) <= sys.version_info[:2] <= (3, 13), sys.version'

if [ ! -d "$VENV" ]; then
    echo "Creating $VENV"
    "$PY" -m venv "$VENV"
fi

VPY="$VENV/bin/python"
"$VPY" -m pip install --disable-pip-version-check --upgrade pip

if [ -f "$LOCK" ] && [ "$UNLOCKED" -eq 0 ]; then
    echo "Installing from $LOCK"
    "$VPY" -m pip install --disable-pip-version-check "${INDEX_ARGS[@]}" -r "$LOCK"
else
    echo "Resolving $PACKAGE"
    "$VPY" -m pip install --disable-pip-version-check "${INDEX_ARGS[@]}" "$PACKAGE"
    "$VPY" "$HERE/make_lock.py" "$LOCK"
    echo "Wrote $LOCK"
fi

# The upstream tests/ directory (data files for fixtures/upstream_tests/ and the quartic test sets)
"$VPY" "$HERE/fetch_upstream.py"

# Check the isolation and the installed versions (imports pooltool once, which
# also compiles the numba functions into the cache).
"$HERE/run.sh" "$HERE/verify_env.py"
