"""Reference data of work package G11 (scene, playback, off-table tail, system render) -> fixtures/g11/.

Five tables, produced by the upstream code at the pinned commit and by Panda3D 1.11:

* ``g11/off_table.json``: the render-only tail of a ball that left the table.
  - ``tails`` (``in`` = the arguments of the numba function ``_tail``): ``out`` is ``rvws`` and ``ss``.
  - ``shots`` (``in`` = launch ``x0``, ``v``, ``height`` of a single ball over the left cushion, the
    table box and ``dt``): the shot is simulated with the 3D engine; ``out`` holds the crossing event
    (time, ball state before freezing), ``off_table.with_tail`` of the continuized history, and what
    ``SystemRender.resample(dt)`` leaves on the ball render (history, ``left_table_at``, ``quats``,
    ``shadow_zs``). ``resample`` reads the table box from ``TableRender.bounding_box()``; it is replaced
    by the box of the case, so no window is needed.
* ``g11/playback.json``: ``ShotPlayback`` traces. Every scenario builds the root sequence of
  ``ShotPlayback.from_parts`` from waits (a stroke, a ball motion of two waits and a trailing buffer),
  runs a script of operations (``play``, ``pause``, ``resume``, ``stop``, ``restart``, ``seek``,
  ``step``, ``loop``, ``destroy``) against a non-real-time clock and records, for every frame, ``t``,
  ``state``, ``duration``, ``start`` before and after the frame's interval step, the frame time before
  (``now``, what the operations see) and after the clock tick (``now_after``, what the interval step sees;
  Panda's non-real-time clock does not accumulate like a plain sum of ``dt``) and the hooks fired by
  ``tick`` (hooks fire in the frame loop of ``tests/ani/test_playback.py``: clock tick, interval step,
  ``tick``).
* ``g11/interval_effects.json``: what ``clearToInitial`` and ``pause`` do to the nodes an interval
  drives (decides what ``ShotPlayback.destroy`` means for the nodes).
* ``g11/stroke_tracks.json``: the stroke part of the shot tree, ``Parallel(Sequence(Wait(hold - d), Sequence(
  ShowInterval, LerpPosIntervals, HideInterval)))``: whether each stick is hidden and its x after every ``setT``,
  from the initial, the paused, the finished and the cleared state.
* ``g11/scene.json`` and ``g11/scene_systems/*.msgpack``: ``SceneController`` in the offscreen ``Interface``:
  scripted scenes (``record_stroke``, ``build_shot_animation``, ``seek``, ``play``/``pause``/``resume``/``stop``/
  ``restart``/``step``/``loop``, ``advance`` frames of 0.1 s, ``switch_to_shot``, ``switch_rendered_system``,
  parallel mode, ``change_speed``, ``rebuild_animation``, ``set_alpha``) on the systems saved next to it, and after
  every step the playback (``t`` rounded to 1e-9: the clock's frame time carries noise), the active system and, for
  each rendered ball, its position, quaternion, alpha, hidden flags and shadow, and for each cue the stick and focus
  nodes.

    .\\oracle\\run.ps1 oracle\\gen_g11.py                 -> fixtures/g11/
    .\\oracle\\run.ps1 oracle\\gen_g11.py --out some\\dir  -> some\\dir/g11/
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import common as c
import numpy as np

SUB = "g11"

RAIL = 0.15
TOP = 0.047
FLOOR = -0.708


# --------------------------------------------------------------------------------------
# Off-table tail
# --------------------------------------------------------------------------------------


def _hist(h) -> dict[str, Any]:
    rvws, ss, ts = h.vectorize()
    return {"rvws": rvws.tolist(), "ss": ss.tolist(), "ts": ts.tolist()}


def _box(table):
    from pooltool.ani.table_box import TableBox

    return TableBox(table.w, table.l, -RAIL, table.w + RAIL, -RAIL, table.l + RAIL, TOP, FLOOR)


def _fly_off(x0: float, v: tuple[float, float, float], height: float, w=(1.0, 2.0, 3.0)):
    import pooltool.constants as const
    from pooltool.evolution.engine import SimulationEngine
    from pooltool.evolution.event_based.simulate import simulate
    from pooltool.objects.ball.datatypes import Ball
    from pooltool.objects.cue.datatypes import Cue
    from pooltool.objects.table.datatypes import Table
    from pooltool.physics.resolve.resolver import default_resolver_3d
    from pooltool.system.datatypes import System

    table = Table.default()
    ball = Ball.create("cue")
    ball.state.rvw[0] = [x0, table.l / 4, ball.params.R + height]
    ball.state.rvw[1] = v
    ball.state.rvw[2] = list(w)
    ball.state.s = const.airborne
    shot = System(cue=Cue(cue_ball_id="cue"), table=table, balls=(ball,))
    engine = SimulationEngine(is_3d=True, resolver=default_resolver_3d())
    simulate(shot, engine=engine, inplace=True)
    return shot


def _tail_cases(rng: np.random.Generator) -> list[dict[str, Any]]:
    from pooltool.objects.ball.params import BallParams  # noqa: F401  (values only)

    R, g = 0.028575, 9.8
    x_min, x_max, y_min, y_max = -RAIL, 0.9906 + RAIL, -RAIL, 1.9812 + RAIL
    cases = []
    for k in range(70):
        dt = [0.01, 0.01, 0.02, 0.0333333333333333, 0.1][k % 5]
        over_rail = k % 3 != 0
        if over_rail:
            r0 = [rng.uniform(x_min, x_max), rng.uniform(y_min, y_max), TOP + R + rng.uniform(0, 0.4)]
        else:
            r0 = [rng.uniform(-1.0, x_min), rng.uniform(y_min, y_max), FLOOR + R + rng.uniform(0, 1.2)]
        speed = rng.uniform(0.0, 3.0)
        ang = rng.uniform(0, 2 * np.pi)
        v0 = [speed * np.cos(ang), speed * np.sin(ang), rng.uniform(-1.0, 2.0)]
        if k % 11 == 0:
            v0[0] = v0[1] = 0.0
        w0 = [float(x) for x in rng.normal(size=3) * 20]
        n = int(round(1.0 / dt))
        cases.append(
            {
                "r0": [float(x) for x in r0],
                "v0": [float(x) for x in v0],
                "w0": w0,
                "R": R,
                "g": g,
                "x_min": x_min,
                "x_max": x_max,
                "y_min": y_min,
                "y_max": y_max,
                "top": TOP,
                "floor": FLOOR,
                "dt": dt,
                "n": n,
            }
        )
    return cases


def off_table(out: Path) -> None:
    import pooltool.ani.off_table as ot
    from pooltool.evolution.continuous import continuize_ball
    from pooltool.system.render import SystemRender

    rng = c.rng_for("g11/off_table")
    c.seed_globals(c.seed_for("g11/off_table"))

    tails = []
    for inp in _tail_cases(rng):
        rvws, ss = ot._tail(
            np.array(inp["r0"]),
            np.array(inp["v0"]),
            np.array(inp["w0"]),
            inp["R"],
            inp["g"],
            inp["x_min"],
            inp["x_max"],
            inp["y_min"],
            inp["y_max"],
            inp["top"],
            inp["floor"],
            inp["dt"],
            inp["n"],
        )
        tails.append({"in": inp, "out": {"rvws": rvws.tolist(), "ss": ss.tolist()}})
    c.write_table(
        out / SUB / "off_table_tails.json",
        {
            "function": "pooltool.ani.off_table._tail",
            "note": "in = the arguments of the numba function; out = (rvws, ss)",
            "n_cases": len(tails),
            "n_errors": 0,
        },
        [c.to_data(t) for t in tails],
    )

    launches = [
        ("fast", 0.1, (-2.0, 0.3, 1.0), 0.2),
        ("slow", 0.05, (-0.5, 0.0, 1.2), 0.05),
    ]
    for k in range(10):
        launches.append(
            (
                f"random_{k}",
                float(rng.uniform(0.03, 0.4)),
                (float(rng.uniform(-3.0, -0.3)), float(rng.uniform(-1, 1)), float(rng.uniform(0.0, 2.0))),
                float(rng.uniform(0.0, 0.3)),
            )
        )
    shots = []
    for name, x0, v, height in launches:
        shot = _fly_off(x0, v, height)
        box = _box(shot.table)
        ball = shot.balls["cue"]
        crossing = ot.crossing_event(shot, "cue")
        for dt in (0.01, 0.0333333333333333):
            rec: dict[str, Any] = {
                "in": {
                    "name": name,
                    "x0": x0,
                    "v": list(v),
                    "height": height,
                    "w": [1.0, 2.0, 3.0],
                    "dt": dt,
                    "box": {
                        "w": box.w, "l": box.l, "x_min": box.x_min, "x_max": box.x_max,
                        "y_min": box.y_min, "y_max": box.y_max, "top": box.top, "floor": box.floor,
                    },
                },
                "out": {},
            }
            if crossing is None:
                rec["out"]["crossing"] = None
                shots.append(rec)
                continue
            exit_state = ot.exit_state(crossing)
            cts = continuize_ball(ball, dt)
            tail_history = ot.with_tail(cts, exit_state, ball.params, box, dt)
            render = SystemRender.from_system(shot)
            render.table.bounding_box = lambda box=box: box  # no window: the box of the case
            render.resample(dt)
            br = render.balls["cue"]
            rec["out"] = {
                "crossing": {
                    "time": crossing.time,
                    "exit": {"rvw": exit_state.rvw.tolist(), "s": int(exit_state.s), "t": float(exit_state.t)},
                },
                "continuized": _hist(cts),
                "with_tail": _hist(tail_history),
                "resample": {
                    "history": _hist(br.history),
                    "left_table_at": br.left_table_at,
                    "quats": br.quats.tolist(),
                    "shadow_zs": br.shadow_zs.tolist(),
                },
                "n_history": len(ball.history),
            }
            shots.append(rec)
    c.write_table(
        out / SUB / "off_table_shots.json",
        {
            "function": "pooltool.ani.off_table.with_tail / SystemRender.resample",
            "note": "single ball launched over the left cushion (tests/ani/test_off_table.py); box is the test's TableBox",
            "n_cases": len(shots),
            "n_errors": 0,
        },
        [c.to_data(s) for s in shots],
    )


# --------------------------------------------------------------------------------------
# ShotPlayback traces
# --------------------------------------------------------------------------------------

OPS = ["play", "pause", "resume", "stop", "restart", "seek", "step", "loop", "unloop", "none", "none", "none"]


def _scenarios(rng: np.random.Generator) -> list[dict[str, Any]]:
    scenarios = []
    base = [
        # name, stroke, ball waits, trailing buffer, speed, dt, frames
        ("plain", 0.0, [1.0], 0.0, 1.0, 0.1, 40),
        ("shot_speed2", 0.3, [0.3, 1.0], 0.5, 2.0, 0.1, 60),
        ("shot_speed_half", 0.27, [0.27, 1.2349], 0.4, 0.5, 1 / 45, 140),
        ("odd_durations", 0.3337, [0.3337, 0.7771, 0.1234], 0.0461, 1.0, 1 / 60, 160),
        ("fast_clock", 0.25, [0.25, 2.0], 0.5, 1.5, 0.25, 40),
        ("no_stroke", 0.0, [0.5, 0.4], 0.5, 1.0, 1 / 30, 80),
    ]
    for k, (name, stroke, waits, tb, speed, dt, frames) in enumerate(base):
        events = {0: sorted(float(x) for x in rng.uniform(0, sum(waits) - stroke + tb, size=5))}
        events[0][0] = 0.0
        events[1] = [float(x) for x in rng.uniform(0, 1.0, size=2)]
        for variant in range(5):
            script: dict[int, list[Any]] = {0: [["play"]] if variant else []}
            for f in range(1, frames):
                if rng.random() < 0.12:
                    op = OPS[int(rng.integers(len(OPS)))]
                    if op == "none":
                        continue
                    arg = None
                    if op == "seek":
                        arg = float(rng.uniform(-stroke * speed * 1.3, (sum(waits) - stroke + tb) * speed * 1.1))
                    elif op == "step":
                        arg = float(rng.uniform(-0.4, 0.4))
                    script.setdefault(f, []).append([op] if arg is None else [op, arg])
                    if rng.random() < 0.25:  # a second operation in the same frame
                        op2 = OPS[int(rng.integers(len(OPS)))]
                        if op2 not in ("none",):
                            arg2 = None
                            if op2 == "seek":
                                arg2 = float(rng.uniform(0, (sum(waits) - stroke + tb) * speed))
                            elif op2 == "step":
                                arg2 = float(rng.uniform(-0.4, 0.4))
                            script[f].append([op2] if arg2 is None else [op2, arg2])
            scenarios.append(
                {
                    "name": f"{name}_{variant}",
                    "stroke": stroke,
                    "waits": waits,
                    "trailing_buffer": tb,
                    "speed": speed,
                    "dt": dt,
                    "frames": frames,
                    "loop": bool(variant == 3),
                    "events": events,
                    "script": {str(f): ops for f, ops in script.items()},
                }
            )
    return scenarios


def playback(out: Path) -> None:
    from direct.interval.IntervalGlobal import Parallel, Sequence, Wait, ivalMgr
    from panda3d.core import ClockObject

    from pooltool.ani.playback import ShotPlayback
    from pooltool.events.factory import null_event

    rng = c.rng_for("g11/playback")
    clock = ClockObject.get_global_clock()
    clock.set_mode(ClockObject.M_non_real_time)

    cases = []
    for sc in _scenarios(rng):
        clock.set_dt(sc["dt"])
        events = {int(i): [null_event(t) for t in ts] for i, ts in sc["events"].items()}
        stroke = Sequence(Wait(sc["stroke"]))
        balls = Parallel(Sequence(*[Wait(w) for w in sc["waits"]]))
        pb = ShotPlayback.from_parts(
            stroke, balls, trailing_buffer=sc["trailing_buffer"], loop=sc["loop"], speed=sc["speed"], events=events
        )
        fired: list[list[float | int]] = []
        pb.add_hook(lambda e: True, lambda e, i: fired.append([e.time, i]))

        def snap() -> dict[str, Any]:
            return {"t": pb.t, "state": pb.state.value, "loop": pb.loop}

        frames = []
        frame_time0 = clock.get_frame_time()
        for f in range(sc["frames"]):
            ops = sc["script"].get(str(f), [])
            now = clock.get_frame_time()
            for op in ops:
                if op[0] == "loop":
                    pb.loop = True
                elif op[0] == "unloop":
                    pb.loop = False
                elif op[0] in ("seek", "step"):
                    getattr(pb, op[0])(op[1])
                else:
                    getattr(pb, op[0])()
            after_ops = snap()
            n_before = len(fired)
            clock.tick()
            now_after = clock.get_frame_time()
            ivalMgr.step()
            after_step = snap()
            pb.tick()
            frames.append(
                {
                    "f": f,
                    "now": now,
                    "now_after": now_after,
                    "after_ops": after_ops,
                    "after_step": after_step,
                    "fired": fired[n_before:],
                    "finished": pb.finished,
                }
            )
        pb.destroy()
        cases.append(
            {
                "in": sc,
                "out": {
                    "start": pb.start,
                    "duration": pb.duration,
                    "frame_time0": frame_time0,
                    "frames": frames,
                    "after_destroy": snap(),
                },
            }
        )
    c.write_table(
        out / SUB / "playback.json",
        {
            "function": "pooltool.ani.playback.ShotPlayback",
            "note": "traces under ClockObject.M_non_real_time; per frame: ops, interval step, tick (see the module docs)",
            "n_cases": len(cases),
            "n_errors": 0,
        },
        [c.to_data(x) for x in cases],
    )


def interval_effects(out: Path) -> None:
    from direct.interval.IntervalGlobal import Sequence, Wait
    from direct.interval.LerpInterval import LerpPosInterval
    from panda3d.core import NodePath

    cases = []
    for name in ("clear_to_initial", "pause", "set_t_then_clear", "finish_then_clear"):
        node = NodePath("n")
        node.set_pos(0, 0, 0)
        ival = Sequence(Wait(0.1), LerpPosInterval(node, 1.0, (10, 0, 0), startPos=(0, 0, 0)))
        ival.set_t(0.6)
        mid = float(node.get_pos()[0])
        if name == "clear_to_initial":
            ival.clearToInitial()
        elif name == "pause":
            ival.pause()
        elif name == "set_t_then_clear":
            ival.start()
            ival.pause()
            ival.set_t(0.9)
            ival.clearToInitial()
        elif name == "finish_then_clear":
            ival.finish()
            ival.clearToInitial()
        cases.append(
            {
                "in": {"name": name},
                "out": {"x_at_0_6": mid, "x_after": float(node.get_pos()[0]), "t_after": float(ival.get_t()),
                        "state_after": int(ival.getState())},
            }
        )
    c.write_table(
        out / SUB / "interval_effects.json",
        {
            "function": "CInterval.clearToInitial / pause",
            "note": "x of the node a LerpPosInterval drives, before and after",
            "n_cases": len(cases),
            "n_errors": 0,
        },
        [c.to_data(x) for x in cases],
    )


def stroke_tracks(out: Path) -> None:
    """The stroke part of the shot tree: ``Parallel(Sequence(Wait(hold - d), Sequence(Show, strokes, Hide)))``.

    ``scene.build_shot_animation`` hides every cue stick, then builds one stroke per system. The table holds, for
    random strokes and random ``setT`` scripts (from the initial, the paused and the finished state, and after
    ``clearToInitial``), whether each stick is hidden and where it is after each ``setT``.
    """
    from direct.interval.IntervalGlobal import Parallel, Sequence, Wait
    from direct.interval.LerpInterval import LerpPosInterval
    from panda3d.core import NodePath
    from panda3d.direct import HideInterval, ShowInterval

    rng = c.rng_for("g11/stroke_tracks")
    cases = []
    for k in range(60):
        n_strokes = int(rng.integers(1, 4))
        strokes = []
        for _ in range(n_strokes):
            n = int(rng.integers(0, 9))
            durations = [float(x) for x in rng.choice([0.0004, 0.0136, 0.0333333, 0.0777, 0.1234, 0.25, 0.4], size=n)]
            while sum(durations) > 0.95:  # a recording is trimmed to the last second (MAX_STROKE_SECONDS)
                durations.pop()
            n = len(durations)
            xs = [0.0] + [float(x) for x in rng.uniform(-0.05, 0.3, size=n)]
            strokes.append({"durations": durations, "xs": xs, "y": float(rng.uniform(-0.1, 0.0)), "z": float(rng.uniform(0, 0.03))})
        nodes = [NodePath(f"stick{i}") for i in range(n_strokes)]
        seqs = []
        for node, s in zip(nodes, strokes, strict=True):
            node.set_pos(s["xs"][0], s["y"], s["z"])
            node.hide()
            lerps = [
                LerpPosInterval(node, s["durations"][i], (s["xs"][i + 1], s["y"], s["z"]))
                for i in range(len(s["durations"]))
            ]
            seqs.append(Sequence(ShowInterval(node), Sequence(*lerps), HideInterval(node)))
        hold = max(s.get_duration() for s in seqs)
        tree = Parallel(*(Sequence(Wait(hold - s.get_duration()), s) for s in seqs))
        for mode in ("initial", "paused", "final", "cleared"):
            for node, s in zip(nodes, strokes, strict=True):
                node.set_pos(s["xs"][0], s["y"], s["z"])
                node.hide()
            tree.clearToInitial()
            if mode == "paused":
                tree.start()
                tree.pause()
            elif mode in ("final", "cleared"):
                tree.finish()
                if mode == "cleared":
                    tree.clearToInitial()
            for node, s in zip(nodes, strokes, strict=True):
                node.set_pos(s["xs"][0], s["y"], s["z"])
                node.hide()
            dur = tree.get_duration()
            times = [0.0, dur, dur / 2] + [float(x) for x in rng.uniform(0, dur, size=8)]
            times += [float(hold - s.get_duration()) + float(x) for s in seqs for x in (0.0, 0.001, 0.002)]
            times = [min(max(x, 0.0), dur) for x in times]
            times += [times[-1], 0.0, dur, 0.0]
            samples = []
            for t in times:
                tree.set_t(t)
                samples.append(
                    {
                        "t": t,
                        "hidden": [bool(node.is_hidden()) for node in nodes],
                        "x": [float(node.get_x()) for node in nodes],
                    }
                )
            cases.append(
                {
                    "in": {"case": k, "mode": mode, "strokes": strokes, "durations": [float(s.get_duration()) for s in seqs],
                           "hold": float(hold)},
                    "out": {"duration": float(dur), "samples": samples},
                }
            )
    c.write_table(
        out / SUB / "stroke_tracks.json",
        {
            "function": "Parallel(Sequence(Wait, Sequence(ShowInterval, LerpPosIntervals, HideInterval)))",
            "note": "hidden and x of each stick after each set_t, from four starting states",
            "n_cases": len(cases),
            "n_errors": 0,
        },
        [c.to_data(x) for x in cases],
    )


# --------------------------------------------------------------------------------------
# The scene: SceneController against the real application (offscreen)
# --------------------------------------------------------------------------------------

_INTERFACE: dict[str, Any] = {}

SCENE_DT = 0.1
"""Seconds per frame of the non-real-time clock the scenarios advance by (``tests/ani/_helpers.py``)."""

STROKE = {
    "positions": [0.0, 0.03, 0.08, 0.15, 0.2, 0.15, 0.1, 0.05, 0.0, -0.02],
    "times": [0.0, 0.05, 0.11, 0.18, 0.26, 0.34, 0.41, 0.46, 0.5, 0.52],
}


def _interface() -> Any:
    if "interface" in _INTERFACE:
        return _INTERFACE["interface"]
    import os

    from panda3d.core import loadPrcFileData

    display = os.environ.get("ORACLE_PANDA_DISPLAY")
    if display:
        loadPrcFileData("", f"load-display {display}")

    from pooltool.ani.animate import DEFAULT_FBF_CONFIG, Interface
    from pooltool.ani.globals import Global

    interface = Interface(DEFAULT_FBF_CONFIG)
    Global.mode_mgr.update_event_baseline()
    _INTERFACE["interface"] = interface
    return interface


def _flyaway_shot():
    import pooltool.constants as const
    from pooltool.evolution.engine import SimulationEngine
    from pooltool.evolution.event_based.simulate import simulate
    from pooltool.objects.ball.datatypes import Ball
    from pooltool.objects.cue.datatypes import Cue
    from pooltool.objects.table.datatypes import Table
    from pooltool.physics.resolve.resolver import default_resolver_3d
    from pooltool.system.datatypes import System

    table = Table.default()
    ball = Ball.create("cue")
    ball.state.rvw[0] = [0.1, table.l / 4, ball.params.R + 0.2]
    ball.state.rvw[1] = [-2.0, 0.3, 1.0]
    ball.state.s = const.airborne
    shot = System(cue=Cue(cue_ball_id="cue"), table=table, balls=(ball,))
    engine = SimulationEngine(is_3d=True, resolver=default_resolver_3d())
    simulate(shot, engine=engine, inplace=True)
    return shot


def _example_shots():
    from pooltool.evolution import simulate
    from pooltool.system.datatypes import System

    shots = []
    for V0 in (1.5, 3.0):
        shot = System.example()
        shot.cue.set_state(V0=V0)
        simulate(shot, inplace=True)
        shots.append(shot)
    return shots


def _scene_scenarios() -> list[dict[str, Any]]:
    seeks = lambda *ts: [["seek", float(t)] for t in ts]  # noqa: E731
    example = [
        ["build", True, 0.0],
        *seeks(0.0, 0.1, 0.3, 1.0, 2.5, 100.0, 0.0),
        ["record_stroke", STROKE["positions"], STROKE["times"]],
        ["build", True, 0.0],
        *seeks(-0.52, -0.5, -0.3, -0.25, -0.01, 0.0, 0.4, 0.0, -0.4, 100.0, -100.0),
        ["play"],
        ["advance", 3],
        ["pause"],
        ["advance", 2],
        ["step", 0.25],
        ["step", -0.5],
        ["resume"],
        ["advance", 4],
        ["loop", True],
        ["advance", 40],
        ["stop"],
        ["restart"],
        ["switch_to_shot", 1],
        *seeks(0.0, 0.5, 2.0),
        ["switch_to_shot", 0],
        *seeks(-0.5, -0.3, 0.0, 1.0),
        ["play"],
        ["advance", 2],
        ["change_speed", 2.0],
        ["advance", 1],
        *seeks(-0.3, 0.0, 1.0),
        ["change_speed", 0.25],
        *seeks(-0.1, 0.5),
        ["enter_parallel"],
        *seeks(0.0, 0.2, 1.0, 100.0),
        ["switch_to_shot", 1],
        *seeks(0.0, 0.2, 1.0),
        ["switch_to_shot", 0],
        ["exit_parallel"],
        *seeks(0.0, 0.7),
        ["rebuild"],
        ["build", False, 0.4],
        *seeks(0.0, 0.4, 100.0),
        ["switch_rendered_system", 1],
        ["build", True, 0.0],
        *seeks(0.0, 0.8),
    ]
    flyaway = [
        ["build", False, 0.0],
        ["seek", "crossing+fade_start/2"],
        ["seek", "crossing+(fade_start+tail)/2"],
        ["seek", "crossing+tail-0.1"],
        ["seek", "end"],
        ["seek", 0.0],
        ["loop", True],
        ["play"],
        ["advance", 5],
        ["advance", 5],
        ["advance", 5],
        ["advance", 5],
        ["advance", 5],
        ["advance", 5],
        ["advance", 5],
        ["set_alpha", 0, "cue", 0.3],
        ["build", False, 0.0],
        ["seek", "crossing+fade_start/2"],
        ["seek", "crossing+(fade_start+tail)/2"],
        ["seek", "end"],
        ["record_stroke", STROKE["positions"], STROKE["times"]],
        ["build", True, 0.0],
        ["seek", -0.3],
        ["seek", "crossing+0.3"],
        ["enter_parallel"],
        ["seek", 0.5],
    ]
    starts_off = [
        ["switch_rendered_system", 1],
        ["build", False, 0.0],
        ["seek", 0.0],
        ["seek", "end"],
        ["switch_to_shot", 0],
        ["seek", "crossing+fade_start/2"],
    ]
    return [
        {"name": "example_two_shots", "systems": "example", "ops": example},
        {"name": "flyaway", "systems": "flyaway", "ops": flyaway},
        {"name": "ball_starts_off_the_table", "systems": "flyaway_then_reset", "ops": starts_off},
    ]


def scene(out: Path) -> None:
    from direct.interval.IntervalGlobal import ivalMgr
    from panda3d.core import ClockObject

    import pooltool.constants as const
    from pooltool.ani.globals import Global
    from pooltool.ani.off_table import FADE_START, TAIL_DURATION
    from pooltool.ani.scene import visual
    from pooltool.objects.cue.render import StrokeRecording
    from pooltool.system.datatypes import multisystem

    import random

    random.seed(11)
    np.random.seed(11)  # the initial orientation of the balls is random
    interface = _interface()
    clock = ClockObject.get_global_clock()
    clock.set_mode(ClockObject.M_non_real_time)
    clock.set_dt(SCENE_DT)

    shots = _example_shots()
    flyaway = _flyaway_shot()
    next_shot = flyaway.copy()
    next_shot.reset_history()
    assert next_shot.balls["cue"].state.s == const.off_table
    systems = {
        "example": shots,
        "flyaway": [flyaway],
        "flyaway_then_reset": [flyaway, next_shot],
    }
    sysdir = out / SUB / "scene_systems"
    sysdir.mkdir(parents=True, exist_ok=True)
    for name, group in systems.items():
        for i, s in enumerate(group):
            s.save(sysdir / f"{name}_{i}.msgpack")

    def vec(v: Any) -> list[float]:
        return [float(x) for x in v]

    def snap() -> dict[str, Any]:
        pb = visual.playback
        state: dict[str, Any] = {
            "active": visual.active,
            "systems_rendered": sorted(visual.systems),
            "parallel": visual.is_parallel_mode,
            "speed": float(visual.playback_speed),
            "multisystem_active": multisystem.active_index,
            "playback": None
            if pb is None
            else {
                # the clock's frame time is a sum of real elapsed seconds: 1e-15 of noise per run
                "t": round(float(pb.t), 9),
                "state": pb.state.value,
                "duration": float(pb.duration),
                "start": float(pb.start),
                "loop": bool(pb.loop),
                "speed": float(pb.speed),
            },
        }
        rendered = {}
        for idx, sr in visual.systems.items():
            balls = {}
            for ball_id, b in sr.balls.items():
                pos = b.get_node("pos")
                shadow = b.get_node("shadow")
                balls[ball_id] = {
                    "pos": vec(pos.getPos()),
                    "quat": vec(pos.getQuat()),
                    "alpha": float(pos.getColorScale()[3]),
                    "hidden": bool(pos.is_hidden()),
                    "shadow_pos": vec(shadow.getPos()),
                    "shadow_hidden": bool(shadow.is_hidden()),
                }
            stick = sr.cue.get_node("cue_stick")
            focus = sr.cue.nodes.get("cue_stick_focus")
            rendered[str(idx)] = {
                "balls": balls,
                "stick_hidden": bool(stick.is_hidden()),
                "stick_pos": vec(stick.getPos()),
                "model_hidden": bool(sr.cue.get_node("cue_stick_model").is_hidden()),
                "focus_hpr": None if focus is None else vec(focus.getHpr()),
                "focus_pos": None if focus is None else vec(focus.getPos()),
            }
        state["rendered"] = rendered
        return state

    cases = []
    for sc in _scene_scenarios():
        multisystem.reset()
        for s in systems[sc["systems"]]:
            multisystem.append(s.copy())
        interface.create_scene()
        steps = []
        crossing = None
        try:
            for op in sc["ops"]:
                name = op[0]
                if name == "build":
                    visual.build_shot_animation(animate_stroke=op[1], trailing_buffer=op[2])
                elif name == "seek":
                    t = op[1]
                    if isinstance(t, str):
                        pb = visual.playback
                        crossing = visual.balls["cue"].left_table_at
                        assert crossing is not None or t == "end"
                        t = {
                            "crossing+fade_start/2": lambda: crossing + FADE_START / 2,
                            "crossing+(fade_start+tail)/2": lambda: crossing + (FADE_START + TAIL_DURATION) / 2,
                            "crossing+tail-0.1": lambda: crossing + TAIL_DURATION - 0.1,
                            "crossing+0.3": lambda: crossing + 0.3,
                            "end": lambda: pb.duration,
                        }[t]()
                    visual.playback.seek(float(t))
                elif name == "play":
                    visual.playback.play()
                elif name == "pause":
                    visual.playback.pause()
                elif name == "resume":
                    visual.playback.resume()
                elif name == "stop":
                    visual.playback.stop()
                elif name == "restart":
                    visual.playback.restart()
                elif name == "step":
                    visual.playback.step(op[1])
                elif name == "loop":
                    visual.playback.loop = op[1]
                elif name == "advance":
                    for _ in range(op[1]):
                        clock.tick()
                        ivalMgr.step()
                elif name == "record_stroke":
                    visual.record_stroke(StrokeRecording(positions=list(op[1]), times=list(op[2])))
                elif name == "switch_to_shot":
                    visual.switch_to_shot(op[1])
                elif name == "switch_rendered_system":
                    visual.switch_rendered_system(op[1])
                elif name == "enter_parallel":
                    visual.enter_parallel_mode()
                elif name == "exit_parallel":
                    visual.exit_parallel_mode()
                elif name == "change_speed":
                    visual.change_speed(op[1])
                elif name == "rebuild":
                    visual.rebuild_animation()
                elif name == "set_alpha":
                    visual.systems[op[1]].balls[op[2]].set_alpha(op[3])
                else:
                    raise ValueError(name)
                steps.append({"op": op, "after": snap(), "crossing": crossing})
        finally:
            Global.mode_mgr.end_mode()
            interface.close_scene()
        cases.append({"in": {"name": sc["name"], "systems": sc["systems"], "ops": sc["ops"]}, "out": {"steps": steps}})
    c.write_table(
        out / SUB / "scene.json",
        {
            "function": "pooltool.ani.scene.SceneController",
            "note": "scripted scenes in the offscreen Interface (clock non-real-time, dt 0.1 per advance): the state of the "
            "playback and of the nodes after every operation; the systems are in scene_systems/<name>_<i>.msgpack",
            "n_cases": len(cases),
            "n_errors": 0,
        },
        [c.to_data(x) for x in cases],
    )


def generate(out: Path) -> None:
    off_table(out)
    playback(out)
    interval_effects(out)
    stroke_tracks(out)
    scene(out)


if __name__ == "__main__":
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    ap.add_argument("--only", nargs="*", help="generate only these tables (function names)")
    args = ap.parse_args()
    if args.only:
        for name in args.only:
            globals()[name](args.out)
    else:
        generate(args.out)
