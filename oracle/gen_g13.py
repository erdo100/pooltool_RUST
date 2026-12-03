"""Reference data of work package G13 (aim, view, stroke, cue avoidance) -> fixtures/g13/.

``g13/min_theta.json``: ``cue_avoid.min_theta`` of the real game for cue poses in which other balls stand
in the way of the cue stick. ``fixtures/g10/cue_render.json`` already holds ``min_theta`` for random poses of
four scenes, but with only two states in which a ball other than the cue ball blocks the stick; here every
scene is built for blocking: the cue ball stands in the open and the other balls are placed on a ring around
it (distance 0.07 to 0.75 m, so they lie under the stick of 1.47 m), and each pose aims away from one of
them (the stick lies over it) with a few degrees of noise, at elevations from 0 to 35 degrees and with
side and top/bottom spin.

Each scene is made like ``Interface.create_scene`` + ``cue_avoid.init_collisions()`` (as in ``gen_g10.py``);
for each pose the state of the cue nodes is set (``set_render_state_as_object_state``), the segment is laid
flat, the scene is traversed and ``cue_avoid.collision_task`` runs, exactly as the game's frame does it.

    .\\oracle\\run.ps1 oracle\\gen_g13.py                 -> fixtures/g13/
    .\\oracle\\run.ps1 oracle\\gen_g13.py --out some\\dir  -> some\\dir/g13/
"""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import common as c
import numpy as np

SUB = "g13"

POSES_PER_SCENE = 70


def f3(v: Any) -> list[float]:
    return [float(x) for x in v]


def _blocking_scene(rng: np.random.Generator, game: Any, n_balls: int) -> Any:
    """A system whose cue ball is in the open and whose other balls lie on a ring around it."""
    import attrs
    import pooltool as pt
    from pooltool.objects.ball.params import BallParams
    from pooltool.objects.cue.datatypes import Cue
    from pooltool.system.datatypes import System

    tname = c.GAME_TABLE[game]
    table = c.table_by_name(tname)
    params = BallParams.default(game)
    R = params.R
    cx = float(rng.uniform(0.35 * table.w, 0.65 * table.w))
    cy = float(rng.uniform(0.35 * table.l, 0.65 * table.l))
    xy = [(cx, cy)]
    attempts = 0
    while len(xy) < n_balls:
        attempts += 1
        assert attempts < 10000
        d = float(rng.uniform(0.07, 0.75))
        ang = float(rng.uniform(0, 2 * math.pi))
        p = (cx + d * math.cos(ang), cy + d * math.sin(ang))
        if not (R + 0.02 < p[0] < table.w - R - 0.02 and R + 0.02 < p[1] < table.l - R - 0.02):
            continue
        if any(math.hypot(p[0] - q[0], p[1] - q[1]) < 2 * R + 0.002 for q in xy):
            continue
        xy.append(p)
    ids = ["cue"] + [str(i) for i in range(1, n_balls)]
    balls = {i: pt.Ball.create(i, xy=tuple(p), **attrs.asdict(params)) for i, p in zip(ids, xy)}
    cue = Cue.from_game_type(game)
    cue.cue_ball_id = "cue"
    return System(cue=cue, table=table, balls=balls), tname.value


def min_theta_scenes(out: Path) -> None:
    import gen_gui_layout as L
    from gen_g10 import _entry_record
    from pooltool.ani.collision import cue_avoid
    from pooltool.ani.globals import Global
    from pooltool.ani.scene import visual
    from pooltool.game.datatypes import GameType
    from pooltool.system.datatypes import multisystem

    game = L.boot()
    L.MenuRegistry_hide()

    scenarios = [
        ("eightball", GameType.EIGHTBALL, 7),
        ("nineball", GameType.NINEBALL, 6),
        ("snooker", GameType.SNOOKER, 7),
        ("threecushion", GameType.THREECUSHION, 4),
    ]
    scenes: list[dict[str, Any]] = []
    for name, gt, n_balls in scenarios:
        rng = c.rng_for(f"g13/{name}")
        c.seed_globals(c.seed_for(f"g13/{name}"))
        system, tname = _blocking_scene(rng, gt, n_balls)
        game.attach_system(system)
        game.attach_ruleset(L.make_ruleset(gt))
        game.create_scene()
        visual.cue.hide()
        cue_avoid.init_collisions()

        cue = visual.cue
        scene = Global.render.find("scene")
        cue_id = system.cue.cue_ball_id
        others = [b for b in system.balls if b != cue_id]
        ct = system.balls[cue_id].state.rvw[0]

        record: dict[str, Any] = {
            "name": name,
            "game": gt.value,
            "table": tname,
            "cue_ball_id": cue_id,
            "balls": [
                {"id": b.id, "xy": f3(b.state.rvw[0][:2]), "R": b.params.R}
                for b in system.balls.values()
            ],
            "shaft_radius_at_tip": system.cue.specs.shaft_radius_at_tip,
            "shaft_radius_at_butt": system.cue.specs.shaft_radius_at_butt,
            "tip_radius": system.cue.specs.tip_radius,
            "states": [],
        }

        for k in range(POSES_PER_SCENE):
            target = str(rng.choice(others))
            tt = system.balls[target].state.rvw[0]
            # the stick lies behind the cue ball, opposite to phi: aim away from the target
            phi_away = math.degrees(math.atan2(tt[1] - ct[1], tt[0] - ct[0])) + 180.0
            phi = float((phi_away + rng.normal(0, 4.0)) % 360.0) if k % 5 else float(rng.uniform(0, 360))
            theta = float(rng.choice([0.0, 0.0, rng.uniform(0, 8), rng.uniform(0, 20), rng.uniform(5, 35)]))
            a = float(rng.uniform(-0.6, 0.6)) if k % 3 else 0.0
            b = float(rng.uniform(-0.6, 0.6)) if k % 3 != 1 else 0.0
            cue._cue.phi, cue._cue.theta, cue._cue.a, cue._cue.b = phi, theta, a, b
            cue.set_render_state_as_object_state()

            # cue_avoid.collision_task: lay the segment flat, then traverse
            cseg = cue.get_node("cue_cseg")
            cseg.setR(-cue.get_node("cue_stick_focus").getR())
            cue_avoid.collision_handler.clearEntries()
            Global.base.cTrav.traverse(Global.render)
            state: dict[str, Any] = {
                "phi": phi,
                "theta": theta,
                "a": a,
                "b": b,
                "target": target,
                "entries": [_entry_record(e, scene) for e in cue_avoid.collision_handler.entries],
                "min_theta": None,
            }
            try:
                cue_avoid.collision_task(type("T", (), {"cont": 0})())
                state["min_theta"] = float(cue_avoid.min_theta)
            except Exception as e:  # noqa: BLE001
                state["min_theta_error"] = type(e).__name__
            record["states"].append(state)
        scenes.append(record)
        game.close_scene()
    multisystem.reset()

    n_ball = sum(
        1
        for s in scenes
        for st in s["states"]
        if any(
            e["into"].startswith("ball_csphere_") and e["into"] != "ball_csphere_" + s["cue_ball_id"] and e["has_surface_point"]
            for e in st["entries"]
        )
    )
    meta = {
        "note": (
            "cue_avoid.min_theta (degrees) of cue poses with other balls in the way of the stick, scenes made like "
            "gen_g10.cue_render_scenes; entries are those of the traversal the min_theta was computed from."
        ),
        "n_scenes": len(scenes),
        "n_states": sum(len(s["states"]) for s in scenes),
        "n_states_with_blocking_ball": n_ball,
    }
    c.write_json(out / SUB / "min_theta.json", {"meta": meta, "scenes": c.to_data(scenes)})


def generate(out: Path) -> None:
    min_theta_scenes(out)


if __name__ == "__main__":
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    generate(ap.parse_args().out)
