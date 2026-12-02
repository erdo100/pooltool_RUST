r"""Determinism and consistency check of the oracle.

    .\oracle\run.ps1 oracle\check.py                 two fresh runs must be identical, byte for byte,
                                                       and identical to the committed fixtures/
    .\oracle\run.ps1 oracle\check.py --approx        compare numbers with a relative tolerance instead of
                                                       bytes (use on another OS or numpy/numba build)
    .\oracle\run.ps1 oracle\check.py --no-committed  only run-vs-run
    .\oracle\run.ps1 oracle\check.py --only ptmath rules

Each run is a separate Python process (hash seeds, numba caches and RNG state cannot leak between them).
The runs go to oracle/out/check_1 and oracle/out/check_2 (git-ignored). Exit code 0 means identical.
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

import oracle_env  # noqa: F401

import msgpack
import numpy as np

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"
FIXTURES = oracle_env.FIXTURES_DIR


def run_once(dest: Path, only: list[str] | None) -> None:
    if dest.exists():
        shutil.rmtree(dest)
    cmd = [sys.executable, str(HERE / "gen_all.py"), "--out", str(dest)]
    if only:
        cmd += ["--only", *only]
    print(f"running: {' '.join(cmd)}", flush=True)
    r = subprocess.run(cmd, cwd=HERE, stderr=subprocess.DEVNULL)
    if r.returncode != 0:
        raise SystemExit(f"generator failed with exit code {r.returncode}")


def files(root: Path) -> dict[str, Path]:
    return {p.relative_to(root).as_posix(): p for p in sorted(root.rglob("*")) if p.is_file()}


def close(a: Any, b: Any, rtol: float, atol: float) -> bool:
    if isinstance(a, float) and isinstance(b, float):
        if math.isnan(a) and math.isnan(b):
            return True
        if a == b:
            return True
        return abs(a - b) <= atol + rtol * max(abs(a), abs(b))
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool):
        return close(float(a), float(b), rtol, atol)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(close(x, y, rtol, atol) for x, y in zip(a, b))
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(close(a[k], b[k], rtol, atol) for k in a)
    return a == b


def load(path: Path) -> Any:
    if path.suffix == ".json":
        return json.loads(path.read_text(encoding="utf-8"))
    if path.suffix == ".msgpack":
        return msgpack.unpackb(path.read_bytes(), raw=False, strict_map_key=False)
    if path.suffix == ".npy":
        return np.load(path).tolist()
    raise ValueError(path)


def same(pa: Path, pb: Path, approx: bool, rtol: float, atol: float) -> bool:
    if not approx:
        return pa.read_bytes() == pb.read_bytes()
    if pa.suffix in (".json", ".msgpack", ".npy"):
        if pa.name == "meta.json":
            a, b = load(pa), load(pb)
            a["environment"].pop("platform", None)
            b["environment"].pop("platform", None)
            return a == b
        return close(load(pa), load(pb), rtol, atol)
    return pa.read_bytes().replace(b"\r\n", b"\n") == pb.read_bytes().replace(b"\r\n", b"\n")


def compare(a: Path, b: Path, approx: bool, rtol: float, atol: float, label: str) -> int:
    fa, fb = files(a), files(b)
    bad = 0
    for name in sorted(set(fa) | set(fb)):
        if name not in fa:
            print(f"  only in {label[1]}: {name}")
            bad += 1
        elif name not in fb:
            print(f"  only in {label[0]}: {name}")
            bad += 1
        elif not same(fa[name], fb[name], approx, rtol, atol):
            print(f"  differs: {name}")
            bad += 1
    print(f"{label[0]} vs {label[1]}: {len(set(fa) | set(fb))} files compared, {bad} differences"
          f" ({'tolerance rtol=%g atol=%g' % (rtol, atol) if approx else 'byte for byte'})")
    return bad


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--approx", action="store_true")
    ap.add_argument("--rtol", type=float, default=1e-12)
    ap.add_argument("--atol", type=float, default=1e-300)
    ap.add_argument("--no-committed", action="store_true")
    ap.add_argument("--only", nargs="*", default=None)
    args = ap.parse_args()

    OUT.mkdir(exist_ok=True)
    a, b = OUT / "check_1", OUT / "check_2"
    run_once(a, args.only)
    run_once(b, args.only)
    bad = compare(a, b, args.approx, args.rtol, args.atol, ("run 1", "run 2"))
    if not args.no_committed and args.only is None:
        bad += compare(a, FIXTURES, args.approx, args.rtol, args.atol, ("run 1", "fixtures/"))
    print("OK" if bad == 0 else f"FAILED ({bad})")
    raise SystemExit(0 if bad == 0 else 1)


if __name__ == "__main__":
    main()
