"""Check the oracle environment: home redirect, pinned pooltool, versions.

Run through the runner: oracle/run.ps1 oracle/verify_env.py
"""

from __future__ import annotations

import json
import os
import platform
import sys
from importlib import metadata
from pathlib import Path

import oracle_env  # noqa: F401  (isolation check before pooltool)

print(f"Path.home()            = {Path.home()}")
print(f"pooltool config (pred) = {oracle_env.pooltool_config_dir()}")

import pooltool  # noqa: E402
import pooltool.config.paths as paths  # noqa: E402

config_dir = Path(paths.CONFIG_DIR).resolve()
print(f"pooltool CONFIG_DIR    = {config_dir}")
if oracle_env.EXPECTED_HOME.resolve() not in config_dir.parents:
    raise SystemExit(f"pooltool uses {config_dir}, outside oracle/.home")

dist = metadata.distribution("pooltool-billiards")
direct = json.loads(dist.read_text("direct_url.json") or "{}")
commit = direct.get("vcs_info", {}).get("commit_id")
print(f"pooltool               = {pooltool.__version__} @ {commit}")
if commit != oracle_env.UPSTREAM_SHA:
    raise SystemExit(f"pooltool is not installed at {oracle_env.UPSTREAM_SHA}")

for name in ("numpy", "numba", "llvmlite", "scipy", "attrs", "cattrs", "msgpack",
             "msgpack-numpy", "PyYAML"):
    print(f"{name:<22} = {metadata.version(name)}")
print(f"python                 = {platform.python_version()}")
print(f"platform               = {platform.platform()} {platform.machine()}")
for var in oracle_env.SINGLE_THREAD_VARS + ("PYTHONHASHSEED",):
    print(f"{var:<22} = {os.environ.get(var)}")
print("ok")
sys.exit(0)
