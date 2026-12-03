"""Generate all reference data.

    .\\oracle\\run.ps1 oracle\\gen_all.py                 -> fixtures/
    .\\oracle\\run.ps1 oracle\\gen_all.py --out some\\dir  -> some\\dir
    .\\oracle\\run.ps1 oracle\\gen_all.py --only ptmath rules

Every generator module exposes ``generate(out: Path) -> None`` and is
deterministic: two runs produce identical bytes (see check.py).
"""

from __future__ import annotations

import argparse
import importlib
import time
from pathlib import Path

import common as c

GENERATORS = {
    "ptmath": "gen_unit_ptmath",
    "physics": "gen_unit_physics",
    "detect": "gen_unit_detect",
    "resolve": "gen_unit_resolve",
    "objects": "gen_unit_objects",
    "simulation": "gen_simulation",
    "rules": "gen_rules",
    "playback": "gen_playback",
    "layouts": "gen_layouts",
    "serialization": "gen_serialization",
    "gui_layout": "gen_gui_layout",
    "upstream_tests": "gen_upstream_tests",
    "c01": "gen_c01",
    "c02": "gen_c02",
    "c05": "gen_c05",
    "c06": "gen_c06",
    "c07": "gen_c07",
    "g01": "gen_g01",
    "g02": "gen_g02",
    "g04": "gen_g04",
    "g05": "gen_g05",
    "g06": "gen_g06",
    "g09": "gen_g09",
    "g10": "gen_g10",
    "g11": "gen_g11",
    "g13": "gen_g13",
    "g17": "gen_g17",
    "c08": "gen_c08",
    "c11": "gen_c11",
    "c14": "gen_c14",
    "c15": "gen_c15",
    "c16": "gen_c16",
    "c21": "gen_c21",
    "c26": "gen_c26",
    "c28": "gen_c28",
    "o03": "gen_mode_traces",
    "inventory": "gen_inventory",
}


def run(out: Path, only: list[str] | None = None) -> None:
    out = out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    names = only or list(GENERATORS)
    t0 = time.time()
    for name in names:
        t = time.time()
        c.say(f"[{name}]")
        mod = importlib.import_module(GENERATORS[name])
        mod.generate(out)
        c.say(f"[{name}] done in {time.time() - t:.1f}s")
    if only is None:
        c.write_json(out / "meta.json", {"environment": c.environment(), "generators": GENERATORS})
    c.say(f"all done in {time.time() - t0:.1f}s -> {out}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    ap.add_argument("--only", nargs="*", default=None, choices=sorted(GENERATORS))
    args = ap.parse_args()
    run(args.out, args.only)


if __name__ == "__main__":
    main()
