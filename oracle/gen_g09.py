"""Reference data of work package G09 (ball and table render) -> fixtures/g09/.

Three tables, produced by the upstream code at the pinned commit and by Panda3D 1.11:

* ``g09/panda_quirks.json``: what Panda3D does that the render code depends on and that is
  not in the Python sources.
  - ``alpha_scale`` (``in = {"x"}``): ``setAlphaScale(x)`` then ``getColorScale()[3]``. Panda
    quantizes a color scale to steps of 1/1024.
  - ``quat_mul`` (``in = {"a", "b"}``, ``(r, i, j, k)``): ``Quat * Quat`` (single precision),
    which ``reset_angular_integration`` uses.
  - ``lerp`` (``in = {"pos0", "pos1", "quat0", "quat1", "duration", "t"}``): a
    ``LerpPosQuatInterval`` with explicit start values, stepped to ``t``; ``out`` is the node's
    ``pos`` and ``quat``. Panda does **not** slerp: the weights of the two quaternions are
    those of a slerp over the angle between the forward axes of the two orientations, and the
    result is not normalized (see ``objects/ball/render.rs``).
  - ``lerp_pos`` (``in = {"pos0", "pos1", "duration", "t"}``): a ``LerpPosInterval``.
* ``g09/ball_playback.json`` (scenarios): real ``BallRender`` objects of a scene created by
  ``Interface.create_scene`` for short simulated shots. ``set_history`` is called with the
  continuized history of each ball; the record holds the inputs (history, box,
  ``left_table_at``), ``quats`` and ``shadow_zs`` as ``set_history`` derived them, and for
  several ``(playback_speed, hold)`` the node states (``pos``, ``quat``, shadow ``pos``,
  alpha scale of ``pos``) after ``setT(t)`` of the sequence ``get_playback_sequence`` returned.
* ``g09/table_boxes.json`` (case table): ``TableRender(table).bounding_box()`` of each game's
  default table with ``settings.graphics.table`` on and off, no window needed.

    .\\oracle\\run.ps1 oracle\\gen_g09.py                 -> fixtures/g09/
    .\\oracle\\run.ps1 oracle\\gen_g09.py --out some\\dir  -> some\\dir/g09/
"""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import common as c
import numpy as np

SUB = "g09"
SEED = 0


# --------------------------------------------------------------------------------------
# Panda quirks
# --------------------------------------------------------------------------------------


def _random_unit(rng: np.random.Generator) -> list[float]:
    v = rng.normal(size=4)
    v /= np.linalg.norm(v)
    return [float(x) for x in v]


def _quat_about(axis: tuple[float, float, float], angle: float) -> list[float]:
    a = np.array(axis, dtype=float)
    a /= np.linalg.norm(a)
    return [math.cos(angle / 2.0), *(float(x) for x in a * math.sin(angle / 2.0))]


def _close_to(rng: np.random.Generator, q: list[float], spread: float) -> list[float]:
    v = np.array(q) + rng.normal(size=4) * spread
    v /= np.linalg.norm(v)
    return [float(x) for x in v]


def panda_quirks(out: Path) -> None:
    from direct.interval.IntervalGlobal import LerpPosInterval, LerpPosQuatInterval
    from panda3d.core import NodePath, Quat

    rng = c.rng_for("g09/panda_quirks")
    cases: list[dict[str, Any]] = []

    # 1. color scale quantization
    xs = [float(np.exp(-i / 20)) for i in range(20)]
    xs += [float(np.exp(-5 * f / 20) * a) for f in range(0, 21, 3) for a in (1.0, 0.7, 0.3)]
    xs += [float(x) for x in rng.uniform(0.0, 1.0, size=40)]
    xs += [0.0, 1.0, 0.5, 1e-4, 4.9e-4, 5.1e-4, 1.5, 2.0, 0.3]
    for x in xs:
        node = NodePath("a")
        node.setAlphaScale(x)
        cases.append({"kind": "alpha_scale", "in": {"x": x}, "out": float(node.getColorScale()[3])})

    # 2. Quat * Quat
    for _ in range(60):
        a, b = Quat(*_random_unit(rng)), Quat(*_random_unit(rng))
        cases.append({"kind": "quat_mul", "in": {"a": list(a), "b": list(b)}, "out": list(a * b)})

    # 3. the lerp intervals
    def f3(v: np.ndarray) -> list[float]:
        return [float(x) for x in v]

    pairs: list[tuple[list[float], list[float]]] = []
    for _ in range(40):
        pairs.append((_random_unit(rng), _random_unit(rng)))
    for spread in (0.002, 0.02, 0.1, 0.3):
        for _ in range(20):
            q = _random_unit(rng)
            pairs.append((q, _close_to(rng, q, spread)))
    ident = [1.0, 0.0, 0.0, 0.0]
    for angle in (0.3, 1.0, 2.5, 3.1):  # about the forward axis (+Y): the weights are linear
        pairs.append((ident, _quat_about((0, 1, 0), angle)))
        q = _random_unit(rng)
        pairs.append((q, q))
    pairs.append((ident, _quat_about((1, 0, 0), math.pi)))  # forward axes opposite
    pairs.append((ident, _quat_about((0, 0, 1), math.pi)))
    pairs.append((ident, [-1.0, 0.0, 0.0, 0.0]))  # same rotation, opposite sign
    pairs.append((_quat_about((1, 2, 3), 1.0), _quat_about((1, 2, 3), 1.0 + 1e-4)))

    duration = 0.01
    ds = [0.0, 0.13, 0.5, 0.77, 1.0]
    for q0, q1 in pairs:
        p0, p1 = f3(rng.uniform(-1, 3, size=3)), f3(rng.uniform(-1, 3, size=3))
        node = NodePath("n")
        qa, qb = Quat(*q0), Quat(*q1)
        iv = LerpPosQuatInterval(
            node, duration, pos=tuple(p1), quat=tuple(qb), startPos=tuple(p0), startQuat=tuple(qa)
        )
        for d in ds:
            t = d * duration
            iv.setT(t)
            cases.append(
                {
                    "kind": "lerp",
                    "in": {
                        "pos0": p0,
                        "pos1": p1,
                        "quat0": list(qa),
                        "quat1": list(qb),
                        "duration": duration,
                        "t": t,
                    },
                    "out": {"pos": [float(x) for x in node.getPos()], "quat": list(node.getQuat())},
                }
            )

    for _ in range(30):
        p0, p1 = f3(rng.uniform(-1, 3, size=3)), f3(rng.uniform(-1, 3, size=3))
        node = NodePath("n")
        iv = LerpPosInterval(node, duration, pos=tuple(p1), startPos=tuple(p0))
        for d in ds:
            t = d * duration
            iv.setT(t)
            cases.append(
                {
                    "kind": "lerp_pos",
                    "in": {"pos0": p0, "pos1": p1, "duration": duration, "t": t},
                    "out": [float(x) for x in node.getPos()],
                }
            )

    meta = {
        "function": "Panda3D 1.11: NodePath.setAlphaScale, Quat.__mul__, LerpPosQuatInterval, LerpPosInterval",
        "note": "case.kind selects the quirk; see the module docstring of oracle/gen_g09.py",
        "n_cases": len(cases),
        "n_errors": 0,
    }
    c.write_table(out / SUB / "panda_quirks.json", meta, [c.to_data(x) for x in cases])


# --------------------------------------------------------------------------------------
# Table boxes
# --------------------------------------------------------------------------------------


def table_boxes(out: Path) -> None:
    import attrs

    from pooltool.config import settings
    from pooltool.objects.table.render import TableRender

    rows = []
    saved = settings.graphics.table
    try:
        for gt in c.GAMES:
            tname = c.GAME_TABLE[gt]
            table = c.table_by_name(tname)
            for graphics_table in (True, False):
                settings.graphics.table = graphics_table
                box = TableRender(table).bounding_box()
                rows.append(
                    {
                        "in": {"game": gt.value, "table": tname.value, "graphics_table": graphics_table},
                        "out": {**attrs.asdict(box), "table_w": table.w, "table_l": table.l, "table_height": table.height},
                    }
                )
    finally:
        settings.graphics.table = saved
    meta = {
        "function": "pooltool.objects.table.render.TableRender.bounding_box",
        "note": (
            "the tight bounds of the table model in its own frame (f32 values widened to f64); the "
            "null plane scaled to (w, l, 1) for the billiard tables and with graphics.table off"
        ),
        "n_cases": len(rows),
        "n_errors": 0,
    }
    c.write_table(out / SUB / "table_boxes.json", meta, [c.to_data(r) for r in rows])


# --------------------------------------------------------------------------------------
# Ball playback
# --------------------------------------------------------------------------------------


def _hist_data(h) -> dict[str, Any]:
    rvws, ss, ts = h.vectorize()
    return {"rvws": rvws.tolist(), "ss": ss.tolist(), "ts": ts.tolist()}


def _sample_times(duration: float, hold: float, rng: np.random.Generator) -> list[float]:
    fractions = [0.0, 0.004, 0.0105, 0.03, 0.1, 0.22, 0.333, 0.5, 0.61, 0.77, 0.9, 0.99, 1.0]
    times = [duration * f for f in fractions]
    if hold > 0:
        times += [hold * 0.5, hold, hold + 0.0049, hold + 0.0101, hold + 0.0377]
    times += [float(x) for x in rng.uniform(0, duration, size=12)] if duration > 0 else []
    return sorted({round(min(max(t, 0.0), duration), 12) for t in times})


def _run_samples(br, speed: float, hold: float, rng: np.random.Generator) -> dict[str, Any]:
    pos_node = br.get_node("pos")
    pos_node.clearColorScale()
    pos_node.clearTransparency()
    br.base_alpha = 1.0
    seq = br.get_playback_sequence(speed, hold)
    duration = float(seq.getDuration())
    samples = []
    for t in _sample_times(duration, hold, rng):
        seq.setT(t)
        pos, shadow = br.get_node("pos"), br.get_node("shadow")
        samples.append(
            {
                "t": t,
                "pos": [float(x) for x in pos.getPos()],
                "quat": [float(x) for x in pos.getQuat()],
                "shadow": [float(x) for x in shadow.getPos()],
                "alpha": float(pos.getColorScale()[3]),
                "transparent": int(pos.getTransparency()),
            }
        )
    seq.pause()
    return {"speed": speed, "hold": hold, "duration": duration, "samples": samples}


def ball_playback(out: Path) -> None:
    import attrs

    import gen_gui_layout as L
    from gen_simulation import aim_random, small_scene
    from pooltool.ani.collision import cue_avoid
    from pooltool.ani.globals import Global
    from pooltool.ani.scene import visual
    from pooltool.evolution import continuize
    from pooltool.evolution.engine import SimulationEngine
    from pooltool.game.datatypes import GameType
    from pooltool.physics.resolve.resolver import default_resolver_3d
    from pooltool.system.datatypes import multisystem
    import pooltool as pt

    game = L.boot()
    L.MenuRegistry_hide()

    scenarios = [
        # name, game, is_3d, dt, [(speed, hold, left_table_at fraction of the longest ball)]
        ("eightball_small", GameType.EIGHTBALL, False, 0.01, [(1.0, 0.0), (0.5, 0.75), (2.0, 0.0)]),
        ("threecushion_small", GameType.THREECUSHION, False, 0.0333333333333333, [(1.0, 0.0), (1.0, 0.4)]),
        ("eightball_3d", GameType.EIGHTBALL, True, 0.01, [(1.0, 0.0)]),
    ]
    scenes: list[dict[str, Any]] = []
    for name, gt, is_3d, dt, runs in scenarios:
        rng = c.rng_for(f"g09/{name}")
        c.seed_globals(c.seed_for(f"g09/{name}"))
        system, tname = small_scene(rng, gt, 4)
        engine = SimulationEngine(is_3d=True, resolver=default_resolver_3d()) if is_3d else SimulationEngine()
        theta = float(rng.uniform(15, 40)) if is_3d else 0.0
        aim_random(system, rng, 2.5, 6.0, theta=theta)
        shot = pt.simulate(system, engine=engine)

        game.attach_system(shot)
        game.attach_ruleset(L.make_ruleset(gt))
        game.create_scene()
        visual.cue.hide()
        cue_avoid.init_collisions()
        box = visual.table.bounding_box()

        histories = {ball_id: continuize_ball(shot.balls[ball_id], dt) for ball_id in visual.balls}

        def moves(h) -> bool:
            rvws = h.vectorize()[0]
            return not ((rvws[:, 0, :] == rvws[0, 0, :]).all() and (rvws[:, 2, :] == rvws[0, 2, :]).all())

        moving = [ball_id for ball_id, h in histories.items() if moves(h)]
        fading = moving[-1] if moving else None
        balls = []
        for ball_id, br in visual.balls.items():
            ball = shot.balls[ball_id]
            history = histories[ball_id]
            ts_end = float(history.ts[-1])
            # the last ball that moves gets a synthetic exit time, to exercise the fade sequence
            left = float(history.ts[len(history.ts) // 3]) if ball_id == fading else None
            br.set_history(history, box, left)
            record = {
                "ball_id": ball_id,
                "R": ball.params.R,
                "history": _hist_data(history),
                "left_table_at": left,
                "quats": br.quats.tolist(),
                "shadow_zs": br.shadow_zs.tolist(),
                "runs": [],
            }
            for speed, hold in runs:
                record["runs"].append(_run_samples(br, speed, hold, rng))
            record["t_end"] = ts_end
            balls.append(record)

        scenes.append(
            {
                "name": name,
                "game": gt.value,
                "table": tname,
                "is_3d": is_3d,
                "dt": dt,
                "table_w": shot.table.w,
                "table_l": shot.table.l,
                "box": attrs.asdict(box),
                "balls": balls,
            }
        )
        game.close_scene()
    multisystem.reset()

    meta = {
        "note": (
            "BallRender.set_history + get_playback_sequence(speed, hold) of a real scene; samples are the node "
            "states after Sequence.setT(t) (times ascending). The last moving ball of each scene has a synthetic left_table_at."
        ),
        "n_scenes": len(scenes),
    }
    c.write_json(out / SUB / "ball_playback.json", {"meta": meta, "scenes": c.to_data(scenes)})


def continuize_ball(ball, dt):
    from pooltool.evolution.continuous import continuize_ball as _cb

    return _cb(ball, dt)


def generate(out: Path) -> None:
    panda_quirks(out)
    table_boxes(out)
    ball_playback(out)


if __name__ == "__main__":
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    generate(ap.parse_args().out)
