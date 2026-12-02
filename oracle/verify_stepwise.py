r"""Replay the stepwise data of simulation fixtures with pooltool itself.

This is both a check that the data is sufficient (start from the stored state after event k, detect,
evolve, resolve, compare with event k+1) and the reference for how a Rust test uses it.

    .\oracle\run.ps1 oracle\verify_stepwise.py [fixtures_dir] [shot-id-prefix ...]

Prints, per shot, how many steps reproduce the stored data bit for bit.
"""

from __future__ import annotations

import sys
from pathlib import Path

import common as c
import msgpack
import numpy as np

import pooltool as pt
from pooltool.evolution.engine import SimulationEngine
from pooltool.evolution.event_based.cache import CollisionCache, TransitionCache
from pooltool.evolution.event_based.simulate import _SimulationState
from pooltool.objects import Ball, Cue, CueSpecs
from pooltool.objects.ball.datatypes import BallState
from pooltool.physics.resolve.resolver import Resolver
from pooltool.serialize import SerializeFormat, conversion
from pooltool.system.datatypes import System
from gen_simulation import agent_object, slim_event
from gen_unit_resolve import mk


VERBOSE = bool(__import__("os").environ.get("VERIFY_VERBOSE"))


def build_system(rec: dict) -> System:
    inp = rec["input"]
    cue_d = dict(inp["cue"])
    specs = CueSpecs(**cue_d.pop("specs"))
    cue = Cue(specs=specs, **cue_d)
    table = c.table_by_name(c.TableName(inp["table"]["name"]))
    balls = {b["id"]: mk(b) for b in inp["balls"]}
    return System(cue=cue, table=table, balls=balls)


def build_engine(rec: dict) -> SimulationEngine:
    e = rec["meta"]["engine"]
    resolver = conversion[SerializeFormat.JSON].structure(e["resolver"], Resolver)
    return SimulationEngine(is_3d=e["is_3d"], resolver=resolver)


def main() -> None:
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else c.FIXTURES_DIR
    prefixes = sys.argv[2:]
    index = __import__("json").loads((root / "simulation/index.json").read_text())["shots"]
    tot = tot_ok = 0
    for ent in index:
        if prefixes and not any(ent["id"].startswith(p) for p in prefixes):
            continue
        rec = msgpack.unpackb((root / "simulation" / ent["file"]).read_bytes(), raw=False)
        engine = build_engine(rec)
        system = build_system(rec)
        ids = rec["meta"]["ball_order"]
        n = len(rec["events"])
        ok_detect = ok_evolve = ok_resolve = steps = 0
        for k in range(0, n - 2):
            steps += 1
            shot = system.copy()
            for bid, st in zip(ids, rec["states"][k]):
                shot.balls[bid].state = BallState(np.array(st["rvw"]), st["s"], st["t"])
            shot.t = rec["events"][k]["time"]
            # pocket contents are not part of the stored ball states: they are the ball ids of the
            # ball_pocket events up to event k
            for ev_old in rec["events"][: k + 1]:
                if ev_old["event_type"] == "ball_pocket":
                    shot.table.pockets[ev_old["agents"][1]["id"]].add(ev_old["agents"][0]["id"])
            ev = engine.detector.get_next_event(shot, transition_cache=TransitionCache.create(shot),
                                                collision_cache=CollisionCache.create())
            fresh = rec["fresh_next"][k]
            ok_detect += (c.dump_event_brief(ev) == fresh)
            want = rec["events"][k + 1]
            # evolve to the time of the *recorded* event, then resolve the recorded event type/agents
            dt = want["time"] - shot.t
            _SimulationState.evolve(shot, dt)
            from pooltool.events import Event
            from pooltool.events.factory import (ball_ball_collision, ball_circular_cushion_collision,
                                                 ball_linear_cushion_collision, ball_off_table_collision,
                                                 ball_pocket_collision, ball_table_collision,
                                                 rolling_spinning_transition, rolling_stationary_transition,
                                                 sliding_rolling_transition, spinning_stationary_transition,
                                                 stick_ball_collision)
            et = want["event_type"]
            a = [x["id"] for x in want["agents"]]
            t = want["time"]
            mk_ev = {
                "ball_ball": lambda: ball_ball_collision(shot.balls[a[0]], shot.balls[a[1]], t),
                "ball_linear_cushion": lambda: ball_linear_cushion_collision(shot.balls[a[0]], shot.table.cushion_segments.linear[a[1]], t),
                "ball_circular_cushion": lambda: ball_circular_cushion_collision(shot.balls[a[0]], shot.table.cushion_segments.circular[a[1]], t),
                "ball_pocket": lambda: ball_pocket_collision(shot.balls[a[0]], shot.table.pockets[a[1]], t),
                "stick_ball": lambda: stick_ball_collision(shot.cue, shot.balls[a[1]], t),
                "ball_table": lambda: ball_table_collision(shot.balls[a[0]], t),
                "ball_off_table": lambda: ball_off_table_collision(shot.balls[a[0]], t),
                "spinning_stationary": lambda: spinning_stationary_transition(shot.balls[a[0]], t),
                "rolling_stationary": lambda: rolling_stationary_transition(shot.balls[a[0]], t),
                "rolling_spinning": lambda: rolling_spinning_transition(shot.balls[a[0]], t),
                "sliding_rolling": lambda: sliding_rolling_transition(shot.balls[a[0]], t),
            }.get(et)
            if mk_ev is None:
                continue
            event = mk_ev()
            from pooltool.physics.resolve.resolver import _snapshot_initial
            _snapshot_initial(shot, event)
            got_initial = [agent_object(x, x.initial) for x in event.agents]
            same_initial = got_initial == [x["initial"] for x in want["agents"]]
            if not same_initial and VERBOSE:
                print("  evolve mismatch at event", k + 1, et, a, "got", got_initial, "want", [x["initial"] for x in want["agents"]])
            ok_evolve += same_initial
            engine.resolver.resolve(shot, event)
            got = slim_event(event)
            same_final = got["agents"] == want["agents"]
            if not same_final and VERBOSE:
                print("  resolve mismatch at event", k + 1, et, a, "got", got["agents"], "want", want["agents"])
            ok_resolve += same_final
        tot += 3 * steps
        tot_ok += ok_detect + ok_evolve + ok_resolve
        print(f"{ent['id']:70s} steps={steps:3d} detect={ok_detect:3d} evolve={ok_evolve:3d} resolve={ok_resolve:3d}")
    print(f"exact replay: {tot_ok}/{tot}")


if __name__ == "__main__":
    main()
