"""Reference data of work package C28 (full-shot tests of the simulation).

Two outputs, both about the 194 shots of ``fixtures/simulation``:

* ``fixtures/c28/chaos.json`` (``generate(out)``, deterministic, part of ``gen_all.py``): the
  ``"chaotic"`` flag that CONTRACT.md 5.6 asks for. Every shot is simulated again with its engine
  after a perturbation of one input value by one unit in the last place, and the event sequence
  (event type and agent ids, per event index) is compared with the unperturbed run. A shot is
  ``chaotic`` when one perturbation changes the sequence; ``first_divergence`` is the smallest event
  index at which a perturbed run differs from the original (a difference in length counts as a
  difference at the index where the shorter run ends), ``null`` for a stable shot. A Rust test that
  runs on another platform (libm differences) compares a chaotic shot only up to that index.

  The perturbations are ``cue_ball_x`` and ``cue_ball_y`` (the cue ball's position moves by one
  ulp towards +inf) and ``cue_phi`` (the cue's azimuth). A perturbed run that raises counts as a
  difference at index 0 (``"error"`` names the exception).

* ``oracle/timing/c28_python.json`` (``python gen_c28.py --timing``, NOT part of ``gen_all.py`` and
  not under ``fixtures/``, because wall-clock times are not reproducible and ``check.py`` compares
  ``fixtures/`` byte for byte): the time pooltool needs for ``simulate`` on every shot, best of
  ``REPEATS`` runs after a warm-up run, with the engine of the shot. It is the "recorded Python time"
  of the timing table in the C28 handoff. Run it on a machine on mains power.

Run it with the oracle's runner:
``.\\oracle\\run.ps1 oracle\\gen_c28.py [--timing] [--out DIR]``.
"""

from __future__ import annotations

import argparse
import json
import time
from pathlib import Path
from typing import Any

import common as c  # isolation check first
import msgpack
import numpy as np
from verify_stepwise import build_engine, build_system

import pooltool as pt
from pooltool.system.datatypes import System

SUB = "c28"
MAX_EVENTS = 4000
REPEATS = 5
TIMING_PATH = Path(__file__).resolve().parent / "timing" / "c28_python.json"


def signature(shot: System) -> list[tuple[str, tuple[str, ...]]]:
    return [(e.event_type.value, tuple(e.ids)) for e in shot.events]


def first_difference(a: list, b: list) -> int | None:
    for k, (x, y) in enumerate(zip(a, b)):
        if x != y:
            return k
    if len(a) != len(b):
        return min(len(a), len(b))
    return None


def up(x: float) -> float:
    return float(np.nextafter(x, np.inf))


def perturbed(system: System, name: str) -> System:
    other = system.copy()
    cue_ball = other.balls[other.cue.cue_ball_id]
    if name == "cue_ball_x":
        cue_ball.state.rvw[0, 0] = up(cue_ball.state.rvw[0, 0])
    elif name == "cue_ball_y":
        cue_ball.state.rvw[0, 1] = up(cue_ball.state.rvw[0, 1])
    elif name == "cue_phi":
        other.cue.phi = up(other.cue.phi)
    else:
        raise ValueError(name)
    return other


PERTURBATIONS = ("cue_ball_x", "cue_ball_y", "cue_phi")


def shots(root: Path):
    index = json.loads((root / "simulation/index.json").read_text(encoding="utf-8"))["shots"]
    for ent in index:
        rec = msgpack.unpackb((root / "simulation" / ent["file"]).read_bytes(), raw=False)
        yield ent, rec


def chaos_of(rec: dict) -> dict[str, Any]:
    engine = build_engine(rec)
    system = build_system(rec)
    base = signature(pt.simulate(system, engine=engine, max_events=MAX_EVENTS))
    # the recorded run is the same run: check it, so the flag is about the recorded sequence
    recorded = [(e["event_type"], tuple(a["id"] for a in e["agents"])) for e in rec["events"]]
    assert base == recorded, rec["meta"]["id"]
    results: dict[str, Any] = {}
    errors: dict[str, str] = {}
    for name in PERTURBATIONS:
        try:
            other = pt.simulate(perturbed(system, name), engine=engine, max_events=MAX_EVENTS)
        except Exception as e:  # noqa: BLE001
            results[name] = 0
            errors[name] = type(e).__name__
            continue
        results[name] = first_difference(base, signature(other))
    found = [k for k in results.values() if k is not None]
    out: dict[str, Any] = {
        "chaotic": bool(found),
        "first_divergence": min(found) if found else None,
        "perturbations": results,
    }
    if errors:
        out["error"] = errors
    return out


def generate(out: Path) -> None:
    root = c.FIXTURES_DIR
    shots_out: dict[str, Any] = {}
    for ent, rec in shots(root):
        shots_out[ent["id"]] = chaos_of(rec) | {"n_events": ent["n_events"]}
    n_chaotic = sum(1 for v in shots_out.values() if v["chaotic"])
    c.write_json(
        out / SUB / "chaos.json",
        {
            "meta": {
                "note": "event sequence (type, agent ids) of every simulation shot under a one-ulp "
                "perturbation of the cue ball x, cue ball y or cue phi; see oracle/gen_c28.py",
                "perturbations": list(PERTURBATIONS),
                "n_shots": len(shots_out),
                "n_chaotic": n_chaotic,
            },
            "shots": shots_out,
        },
    )
    c.say(f"c28: {n_chaotic} of {len(shots_out)} shots are chaotic")


def timing() -> None:
    rows = []
    total = 0.0
    for ent, rec in shots(c.FIXTURES_DIR):
        engine = build_engine(rec)
        system = build_system(rec)
        pt.simulate(system, engine=engine, max_events=MAX_EVENTS)  # warm-up (numba, caches)
        best = float("inf")
        for _ in range(REPEATS):
            t = time.perf_counter()
            pt.simulate(system, engine=engine, max_events=MAX_EVENTS)
            best = min(best, time.perf_counter() - t)
        rows.append({"id": ent["id"], "n_events": ent["n_events"], "seconds": best})
        total += best
    TIMING_PATH.parent.mkdir(parents=True, exist_ok=True)
    c.write_json(
        TIMING_PATH,
        {
            "meta": {
                "note": "best of %d runs of pooltool.simulate(system, engine=engine, max_events=%d) "
                "per shot after one warm-up run; wall-clock, machine dependent" % (REPEATS, MAX_EVENTS),
                "environment": c.environment(),
                "total_seconds": total,
            },
            "shots": rows,
        },
    )
    c.say(f"c28 timing: {len(rows)} shots, {total:.2f} s in total -> {TIMING_PATH}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--timing", action="store_true")
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    if args.timing:
        timing()
    else:
        generate(args.out)
