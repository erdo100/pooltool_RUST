#!/usr/bin/env bash
# Run a Python script of the oracle with the isolated home (Linux, macOS).
#
#   oracle/run.sh oracle/gen_all.py
#   oracle/run.sh oracle/check.py
#
# pooltool writes its settings to Path.home()/.config/pooltool at import time
# (pooltool/config/paths.py). This runner points the home directory, and every
# other per-user directory a library might write to, at oracle/.home before
# Python starts, and pins all thread pools to one thread. oracle/oracle_env.py
# checks the redirect again inside Python before pooltool is imported.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ORACLE_HOME="$HERE/.home"
VPY="$HERE/.venv/bin/python"
if [ ! -x "$VPY" ]; then
    echo "$VPY not found. Run oracle/setup.sh first." >&2
    exit 1
fi
if [ "$#" -lt 1 ]; then
    echo "usage: oracle/run.sh <script.py> [args...]" >&2
    exit 2
fi

mkdir -p "$ORACLE_HOME"

export HOME="$ORACLE_HOME"
export USERPROFILE="$ORACLE_HOME"
export XDG_CONFIG_HOME="$ORACLE_HOME/.config"
export XDG_CACHE_HOME="$ORACLE_HOME/.cache"
export XDG_DATA_HOME="$ORACLE_HOME/.local/share"
export NUMBA_CACHE_DIR="$ORACLE_HOME/.numba_cache"
export ORACLE_HOME
export OPENBLAS_NUM_THREADS=1
export OMP_NUM_THREADS=1
export MKL_NUM_THREADS=1
export NUMBA_NUM_THREADS=1
export VECLIB_MAXIMUM_THREADS=1
export PYTHONHASHSEED=0
export PYTHONUTF8=1
export PYTHONNOUSERSITE=1

exec "$VPY" "$@"
