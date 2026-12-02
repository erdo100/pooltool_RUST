"""Continuize / vectorize / interpolate -> fixtures/playback/ (msgpack)."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import common as c
import numpy as np

import pooltool as pt
from gen_simulation import aim_random, small_scene
from pooltool.evolution import continuize, interpolate_ball_states
from pooltool.evolution.engine import SimulationEngine
from pooltool.game.datatypes import GameType
from pooltool.objects.ball.datatypes import BallHistory, BallState
from pooltool.physics.resolve.resolver import default_resolver_3d

SUB = "playback"


def hist_data(h: BallHistory) -> dict[str, Any]:
    rvws, ss, ts = h.vectorize()
    return {"rvws": rvws.tolist(), "ss": ss.tolist(), "ts": ts.tolist()}


def generate(out: Path) -> None:
    scenarios = [
        ("eightball_small", GameType.EIGHTBALL, False, [0.01, 0.0333333333333333, 0.1]),
        ("threecushion_small", GameType.THREECUSHION, False, [0.01, 0.02]),
        ("snooker_small", GameType.SNOOKER, False, [0.0166666666666667]),
        ("eightball_3d", GameType.EIGHTBALL, True, [0.01, 0.05]),
    ]
    index = []
    for name, game, is_3d, dts in scenarios:
        rng = c.rng_for(f"playback/{name}")
        c.seed_globals(c.seed_for(name))
        system, tname = small_scene(rng, game, 4)
        engine = SimulationEngine(is_3d=True, resolver=default_resolver_3d()) if is_3d else SimulationEngine()
        theta = float(rng.uniform(15, 40)) if is_3d else 0.0
        aim_random(system, rng, 2.5, 6.0, theta=theta)
        shot = pt.simulate(system, engine=engine)
        params = {b.id: c.dump_params(b.params) for b in shot.balls.values()}
        rec: dict[str, Any] = {
            "meta": {"id": name, "game": game.value, "table": tname, "is_3d": is_3d,
                     "note": "history = per-event states of the simulated shot; continuize[dt] = history_cts; "
                             "interpolate = interpolate_ball_states results"},
            "params": params,
            "history": {bid: hist_data(b.history) for bid, b in shot.balls.items()},
            "continuize": {},
            "interpolate": [],
            "history_ops": [],
        }
        for dt in dts:
            cont = continuize(shot, dt=dt)
            rec["continuize"][repr(dt)] = {"dt": dt, "balls": {bid: hist_data(b.history_cts) for bid, b in cont.balls.items()}}
        # interpolation at random timestamps, per ball
        for bid, b in shot.balls.items():
            t_end = float(b.history.ts[-1])
            cases = [
                (np.sort(rng.uniform(0, t_end, size=25)), False),
                (np.array([0.0, t_end]), False),
                (np.array([-0.5, 0.0, t_end * 0.5, t_end + 1.0]), True),
                (np.array([-0.5, 0.2]), False),
                (np.array([0.3, 0.1]), False),
                (np.array(b.history.ts[:6], dtype=np.float64), False),
            ]
            for ts, extrap in cases:
                try:
                    sts = interpolate_ball_states(b, ts, extrapolate=extrap)
                    res = {"states": [{"rvw": s.rvw.tolist(), "s": int(s.s), "t": float(s.t)} for s in sts]}
                except Exception as e:  # noqa: BLE001
                    res = {"error": type(e).__name__}
                rec["interpolate"].append({"ball": bid, "timestamps": ts.tolist(), "extrapolate": extrap, **res})
        # BallHistory helpers on the first ball
        b0 = next(iter(shot.balls.values()))
        h = b0.history
        rvws, ss, ts = h.vectorize()
        rt = BallHistory.from_vectorization((rvws, ss, ts))
        rec["history_ops"] = {
            "len": len(h), "empty": h.empty, "round_trip_equal": rt == h,
            "getitem": [{"i": i, **c.dump_state(h[i])} for i in (0, 1, len(h) - 1)],
            "from_states_equal": BallHistory.from_states(list(h)) == h,
            "decreasing_times_error": _decreasing_error(rvws, ss, ts),
            "empty_vectorize_error": _empty_error(),
        }
        path = out / SUB / f"{name}.msgpack"
        c.write_msgpack(path, rec)
        index.append({"id": name, "file": f"{name}.msgpack", "bytes": path.stat().st_size, "dts": dts})
        c.say(f"  playback/{name}: {path.stat().st_size} bytes")
    c.write_json(out / SUB / "index.json", {"files": index})


def _decreasing_error(rvws, ss, ts) -> str:
    try:
        BallHistory.from_vectorization((rvws[:3], ss[:3], np.array([1.0, 0.5, 2.0])))
        return "none"
    except Exception as e:  # noqa: BLE001
        return type(e).__name__


def _empty_error() -> str:
    try:
        BallHistory().vectorize()
        return "none"
    except Exception as e:  # noqa: BLE001
        return type(e).__name__
