"""Unit tables for event resolution (all models, all collision types) -> fixtures/unit/resolve/."""

from __future__ import annotations

import inspect
import math
from pathlib import Path
from typing import Any, Callable

import attrs
import common as c
import numpy as np

import pooltool.constants as const
import pooltool.physics as ph
import pooltool.physics.resolve.ball_ball.frictional_inelastic as bb_fi
import pooltool.physics.resolve.ball_ball.frictional_mathavan as bb_ma
import pooltool.physics.resolve.ball_ball.frictionless_elastic as bb_fe
import pooltool.physics.resolve.ball_cushion.han_2005.model as han
import pooltool.physics.resolve.ball_cushion.han_2005.properties as han_props
import pooltool.physics.resolve.ball_cushion.mathavan_2010.model as mav
import pooltool.physics.resolve.ball_table.frictional_inelastic as bt_fi
import pooltool.physics.resolve.ball_table.frictionless_inelastic as bt_fl
import pooltool.physics.resolve.sphere_half_space_collision as shs
import pooltool.physics.resolve.stick_ball.instantaneous_point as sb_ip
import pooltool.physics.resolve.stick_ball.squirt as squirt
import pooltool.physics.resolve.stronge_compliant as sc
from pooltool.events import EventType
from pooltool.game.datatypes import GameType
from pooltool.objects import Ball, BallParams, Cue
from pooltool.objects.ball.datatypes import BallState
from pooltool.physics.resolve.ball_ball.friction import (
    AlciatoreBallBallFriction,
    AverageBallBallFriction,
)
from pooltool.serialize import SerializeFormat, conversion

SUB = "unit/resolve"
A = np.asarray
PARAM_FIELDS = {f.name for f in attrs.fields(BallParams)}


# ------------------------------------------------------------------------------ helpers


def mk(d: dict[str, Any]) -> Ball:
    params = {k: v for k, v in d["params"].items() if k in PARAM_FIELDS and k != "u_sp"}
    b = Ball.create(d["id"], **params)
    b.state = BallState(np.array(d["state"]["rvw"], dtype=np.float64), d["state"]["s"], d["state"]["t"])
    return b


def ball_in(ball_id: str, rvw: np.ndarray, s: int, params: BallParams) -> dict[str, Any]:
    return {"id": ball_id, "state": {"rvw": np.asarray(rvw, dtype=np.float64), "s": int(s), "t": 0.5},
            "params": c.dump_params(params)}


def out_ball(b: Ball) -> dict[str, Any]:
    return {"id": b.id, "state": c.dump_ball_state(b)}


def out_any(x: Any) -> Any:
    """Dump the result of a resolver call: a Ball, or a tuple (Ball, other)."""
    if isinstance(x, Ball):
        return out_ball(x)
    if isinstance(x, tuple):
        res = []
        for e in x:
            if isinstance(e, Ball):
                res.append(out_ball(e))
            elif hasattr(e, "contains"):
                res.append({"id": e.id, "contains": sorted(e.contains)})
            elif isinstance(e, Cue):
                res.append(c.to_data(e))
            else:
                res.append({"id": e.id})
        return res
    raise TypeError(type(x))


def dump_model(m: Any) -> dict[str, Any]:
    return c.to_data(conversion[SerializeFormat.JSON].unstructure(m))


def random_params(rng: np.random.Generator, game: GameType, vary: bool) -> BallParams:
    base = BallParams.default(game)
    if not vary:
        return base
    return BallParams(
        m=base.m, R=base.R, g=base.g,
        u_s=float(rng.uniform(0.1, 0.6)), u_r=float(rng.uniform(0.004, 0.02)),
        u_sp_proportionality=float(rng.uniform(0.2, 0.7)), u_b=float(rng.uniform(0.02, 0.2)),
        e_b=float(rng.uniform(0.7, 0.99)), e_t=float(rng.uniform(0.3, 0.9)),
        e_c=float(rng.uniform(0.5, 0.95)), f_c=float(rng.uniform(0.05, 0.5)),
    )


GAME_CHOICES = [GameType.EIGHTBALL, GameType.THREECUSHION, GameType.SNOOKER]


def motion(rng: np.random.Generator, R: float, direction: np.ndarray, speed: float, kind: str,
           wmax: float = 60.0) -> tuple[np.ndarray, np.ndarray, int]:
    """velocity, angular velocity, state label for a ball moving along ``direction``."""
    v = direction * speed
    if kind == "stationary":
        return np.zeros(3), np.zeros(3), const.stationary
    if kind == "rolling":
        w = np.array([-v[1] / R, v[0] / R, rng.uniform(-wmax, wmax) if rng.random() < 0.5 else 0.0])
        return v, w, const.rolling
    if kind == "sliding":
        return v, rng.uniform(-wmax, wmax, size=3), const.sliding
    if kind == "airborne":
        v = v.copy()
        v[2] = rng.uniform(-1.5, 2.0)
        return v, rng.uniform(-wmax, wmax, size=3), const.airborne
    raise ValueError(kind)


def unit2(rng: np.random.Generator) -> np.ndarray:
    a = rng.uniform(0, 2 * np.pi)
    return np.array([np.cos(a), np.sin(a), 0.0])


def write(out: Path, name: str, meta: dict[str, Any], cases: list[dict[str, Any]]) -> None:
    meta = dict(meta)
    meta["n_cases"] = len(cases)
    c.write_table(out / SUB / f"{name}.json", meta, cases)
    c.say(f"  {SUB}/{name}: {len(cases)} cases")


def case_out(fn: Callable[[], Any]) -> dict[str, Any]:
    try:
        return {"out": out_any(fn())}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


# ------------------------------------------------------------------------------ model variants


def ball_ball_models() -> list[tuple[str, Any]]:
    M = ph.ball_ball_models
    names = {m.value: cls for m, cls in M.items()}
    return [
        ("default", names["frictionless_elastic"]()),
        ("default", names["frictional_inelastic_2d"]()),
        ("average_friction", names["frictional_inelastic_2d"](friction=AverageBallBallFriction())),
        ("default", names["frictional_inelastic_3d"]()),
        ("alciatore_a0p02_b0p2_c2", names["frictional_inelastic_3d"](friction=AlciatoreBallBallFriction(a=0.02, b=0.2, c=2.0))),
        ("default", names["frictional_mathavan"]()),
        ("average_friction_200_iterations", names["frictional_mathavan"](friction=AverageBallBallFriction(), num_iterations=200)),
    ]


def cushion_models(registry: dict) -> list[tuple[str, Any]]:
    names = {m.value: cls for m, cls in registry.items()}
    return [
        ("default", names["mathavan_2010"]()),
        ("300_steps_delta_p_0p005", names["mathavan_2010"](max_steps=300, delta_p=0.005)),
        ("default", names["han_2005"]()),
        ("default", names["impulse_frictional_inelastic_2d"]()),
        ("default", names["impulse_frictional_inelastic_3d"]()),
        ("default", names["stronge_compliant_2d"]()),
        ("omega_1p2", names["stronge_compliant_2d"](omega_ratio=1.2)),
        ("omega_1p95", names["stronge_compliant_2d"](omega_ratio=1.95)),
        ("default", names["stronge_compliant_3d"]()),
        ("omega_1p4", names["stronge_compliant_3d"](omega_ratio=1.4)),
        ("default", names["unrealistic"]()),
        ("restitution", names["unrealistic"](restitution=True)),
    ]


# ------------------------------------------------------------------------------ generators


def gen_ball_ball(out: Path, rng: np.random.Generator) -> None:
    for tag, model in ball_ball_models():
        label = f"{model.model.value}__{tag}"
        cases = []
        three_d = model.dim.value in ("three", "both")
        for k in range(160):
            game = GAME_CHOICES[k % 3]
            params = random_params(rng, game, vary=k % 2 == 1)
            p2 = random_params(rng, game, vary=False) if k % 5 else attrs.evolve(params, u_b=params.u_b * 1.5, e_b=min(0.99, params.e_b + 0.01))
            R = params.R
            d = unit2(rng)
            if three_d and k % 4 == 0:
                d = d + np.array([0, 0, rng.uniform(-0.3, 0.3)])
                d = d / np.linalg.norm(d)
            gap = float(rng.choice([0.0, 1e-6, c.mixed_scale(rng, 1e-9, 1e-5), -c.mixed_scale(rng, 1e-9, 1e-4), 1e-4]))
            pos1 = np.array([rng.uniform(0.2, 0.8), rng.uniform(0.2, 1.6), R])
            pos2 = pos1 + d * (2 * R + gap)
            if three_d and d[2] != 0:
                pos1[2] = R + (0.01 if d[2] < 0 else 0.0)
                pos2 = pos1 + d * (2 * R + gap)
            kind1 = str(rng.choice(["sliding", "rolling", "sliding", "airborne" if three_d and k % 4 == 0 else "sliding"]))
            kind2 = str(rng.choice(["stationary", "stationary", "sliding", "rolling"]))
            v1, w1, s1 = motion(rng, R, unit2(rng) * 0 + d + rng.normal(size=3) * np.array([0.15, 0.15, 0.0]), float(rng.uniform(0.1, 6.0)), kind1)
            v2, w2, s2 = motion(rng, R, unit2(rng), float(rng.uniform(0.0, 3.0)), kind2)
            if kind2 == "stationary" and k % 3 == 0:
                w2 = np.array([0.0, 0.0, rng.uniform(-30, 30)])
                s2 = const.spinning
            if s1 != const.airborne:
                v1[2] = 0.0
            if s2 != const.airborne:
                v2[2] = 0.0
            rvw1 = np.array([pos1, v1, w1])
            rvw2 = np.array([pos2, v2, w2])
            if k % 17 == 0:  # nearly equal velocities (continually-touching branch)
                v2 = v1 * (1 - 1e-4)
                rvw2 = np.array([pos2, v2, w1])
                s2 = s1
            cases.append({"ball1": ball_in("1", rvw1, s1, params), "ball2": ball_in("2", rvw2, s2, p2)})
        rows = []
        for inp in cases:
            row = {"in": c.to_data(inp)}
            row["make_kiss"] = case_out(lambda: model.make_kiss(mk(inp["ball1"]), mk(inp["ball2"])))
            row["solve"] = case_out(lambda: model.solve(mk(inp["ball1"]), mk(inp["ball2"])))
            row["resolve"] = case_out(lambda: model.resolve(mk(inp["ball1"]), mk(inp["ball2"]), inplace=False))
            rows.append(row)
        write(out, f"ball_ball__{label}", {
            "slot": "ball_ball", "model": dump_model(model),
            "note": "in: two balls {id,state,params}. make_kiss/solve/resolve outputs are [ball1, ball2] "
                    "{id,state}. solve is called on the raw input (no make_kiss first); resolve = kiss + solve + "
                    "continually-touching fix. error = exception class name."}, rows)


def linear_cushion_inputs(rng: np.random.Generator, n: int, three_d: bool) -> list[dict[str, Any]]:
    cases = []
    tabs = [(c.TableName.SEVEN_FOOT_SHOWOOD, GameType.EIGHTBALL), (c.TableName.BILLIARD_WIP, GameType.THREECUSHION),
            (c.TableName.SNOOKER_GENERIC, GameType.SNOOKER)]
    for k in range(n):
        tname, game = tabs[k % 3]
        table = c.table_by_name(tname)
        segs = list(table.cushion_segments.linear.values())
        seg = segs[int(rng.integers(0, len(segs)))]
        params = random_params(rng, game, vary=k % 2 == 1)
        R = params.R
        u = rng.uniform(0.1, 0.9)
        P = seg.p1 + (seg.p2 - seg.p1) * u
        n_out = seg.get_normal_xy(np.array([table.w / 2, table.l / 2, R]))
        gap = float(rng.choice([1e-6, 1e-6, 0.0, -1e-6, 1e-4, 1e-3, -1e-3]))
        pos = np.array([P[0], P[1], R]) + n_out * (R + seg.nose_radius + gap)
        tangent = np.array([-n_out[1], n_out[0], 0.0])
        vn = float(rng.uniform(0.05, 5.0))
        vt = float(rng.uniform(-3, 3))
        kind = str(rng.choice(["sliding", "rolling", "sliding", "stationary" if k % 11 == 0 else "sliding",
                               "airborne" if three_d and k % 3 == 0 else "sliding"]))
        v = -n_out * vn + tangent * vt
        if kind == "stationary":
            v = np.zeros(3)
        vel, w, s = motion(rng, R, np.array([1.0, 0, 0]), 0.0, "sliding")
        if kind != "stationary":
            vel, w, s = motion(rng, R, v / max(np.linalg.norm(v), 1e-12), float(np.linalg.norm(v)), kind)
            if kind == "airborne":
                pos[2] = R + float(rng.uniform(0.0, 0.01))
        else:
            vel, w, s = np.zeros(3), np.array([0, 0, 3.0 if k % 2 else 0.0]), const.stationary
        cases.append({"table": tname.value, "cushion": seg.id,
                      "ball": ball_in("1", np.array([pos, vel, w]), s, params)})
    return cases


def circular_cushion_inputs(rng: np.random.Generator, n: int, three_d: bool) -> list[dict[str, Any]]:
    cases = []
    tabs = [(c.TableName.SEVEN_FOOT_SHOWOOD, GameType.EIGHTBALL), (c.TableName.SNOOKER_GENERIC, GameType.SNOOKER)]
    for k in range(n):
        tname, game = tabs[k % 2]
        table = c.table_by_name(tname)
        segs = list(table.cushion_segments.circular.values())
        seg = segs[int(rng.integers(0, len(segs)))]
        params = random_params(rng, game, vary=k % 2 == 1)
        R = params.R
        th = seg.arc_start + rng.uniform(0.05, 0.95) * seg.arc_span
        ring = seg.center + seg.radius * np.array([np.cos(th), np.sin(th), 0.0])
        ring[2] = 0.0
        side = 1.0 if k % 3 else -1.0
        D = R + seg.nose_radius + float(rng.choice([1e-6, 0.0, 1e-4, -1e-5]))
        radial = np.array([np.cos(th), np.sin(th), 0.0])
        pos = np.array([ring[0], ring[1], R]) + side * radial * D
        speed = float(rng.uniform(0.05, 4.0))
        into = -side * radial
        tangent = np.array([-radial[1], radial[0], 0.0])
        v = into * speed + tangent * float(rng.uniform(-2, 2))
        kind = str(rng.choice(["sliding", "rolling", "sliding", "airborne" if three_d and k % 3 == 0 else "sliding"]))
        vel, w, s = motion(rng, R, v / np.linalg.norm(v), float(np.linalg.norm(v)), kind)
        if kind == "airborne":
            pos[2] = R + float(rng.uniform(0.0, 0.01))
        cases.append({"table": tname.value, "cushion": seg.id, "ball": ball_in("1", np.array([pos, vel, w]), s, params)})
    return cases


def gen_cushions(out: Path, rng: np.random.Generator) -> None:
    tables = {n.value: c.table_by_name(n) for n in c.TableName}
    for kind, registry in (("linear", ph.ball_lcushion_models), ("circular", ph.ball_ccushion_models)):
        for tag, model in cushion_models(registry):
            label = f"{model.model.value}__{tag}"
            three_d = model.dim.value == "three"
            cases = linear_cushion_inputs(rng, 150, three_d) if kind == "linear" else circular_cushion_inputs(rng, 150, three_d)
            rows = []
            for inp in cases:
                seg = (tables[inp["table"]].cushion_segments.linear if kind == "linear"
                       else tables[inp["table"]].cushion_segments.circular)[inp["cushion"]]
                row = {"in": c.to_data(inp)}
                row["make_kiss"] = case_out(lambda: model.make_kiss(mk(inp["ball"]), seg))
                row["solve"] = case_out(lambda: model.solve(mk(inp["ball"]), seg))
                row["resolve"] = case_out(lambda: model.resolve(mk(inp["ball"]), seg, inplace=False))
                rows.append(row)
            write(out, f"ball_{kind}_cushion__{label}", {
                "slot": f"ball_{kind}_cushion", "model": dump_model(model),
                "note": "in: table (TableName value), cushion (segment id), ball {id,state,params}. "
                        "make_kiss -> ball; solve/resolve -> [ball, cushion-id]. solve runs on the raw input."}, rows)


def gen_stick_ball(out: Path, rng: np.random.Generator) -> None:
    names = {m.value: cls for m, cls in ph.stick_ball_models.items()}
    models = [("default", names["instantaneous_point_2d"]()), ("default", names["instantaneous_point_3d"]()),
              ("no_english_no_squirt", names["instantaneous_point_2d"](english_throttle=0.0, squirt_throttle=0.0)),
              ("english_0p5_squirt_1p5", names["instantaneous_point_3d"](english_throttle=0.5, squirt_throttle=1.5))]
    for tag, model in models:
        label = f"{model.model.value}__{tag}"
        rows = []
        for k in range(160):
            game = GAME_CHOICES[k % 3]
            params = random_params(rng, game, vary=k % 2 == 1)
            cue = Cue.from_game_type(game)
            cue.cue_ball_id = "cue"
            cue.V0 = float(rng.uniform(0.1, 9.0))
            cue.phi = float(rng.uniform(0, 360))
            cue.theta = float(rng.uniform(0, 70)) if (k % 3 == 0) else 0.0
            ab = rng.uniform(-0.7, 0.7, size=2)
            cue.a = float(ab[0]) if k % 4 else 0.0
            cue.b = float(ab[1]) if k % 4 else 0.25
            if k % 29 == 0:
                cue.a, cue.b = 0.9, 0.9  # off the ball: sqrt of a negative number
            if k % 23 == 0:
                cue.a, cue.b = 0.0, 0.0
            ball_d = ball_in("cue", np.array([[rng.uniform(0.2, 0.8), rng.uniform(0.2, 1.6), params.R], [0, 0, 0], [0, 0, 0]]),
                             const.stationary, params)
            cue_d = c.to_data(cue)
            row = {"in": {"cue": cue_d, "ball": c.to_data(ball_d)}}

            def mkcue():
                cc = Cue.from_game_type(game)
                for f in ("V0", "phi", "theta", "a", "b", "cue_ball_id"):
                    setattr(cc, f, getattr(cue, f))
                return cc

            row["solve"] = case_out(lambda: model.solve(mkcue(), mk(ball_d)))
            row["resolve"] = case_out(lambda: model.resolve(mkcue(), mk(ball_d), inplace=False))
            rows.append(row)
        write(out, f"stick_ball__{label}", {"slot": "stick_ball", "model": dump_model(model),
              "note": "in: cue (all Cue fields, specs included), ball {id,state,params}; out: [cue, ball]"}, rows)

    # cue_strike and squirt
    cs_cases = []
    for k in range(250):
        game = GAME_CHOICES[k % 3]
        params = BallParams.default(game)
        cue = Cue.from_game_type(game)
        Q = rng.uniform(-0.9, 0.9, size=2)
        if k % 5 == 0:
            Q = np.zeros(2)
        qa, qb = Q[0] * 0.7, Q[1] * 0.7
        qc = float(np.sqrt(max(0.0, 1.0 - qa * qa - qb * qb)))
        cs_cases.append({"m": params.m, "M": cue.specs.M, "R": params.R, "V0": float(rng.uniform(0.0, 9.0)),
                         "phi": float(rng.uniform(0, 360)), "theta": float(rng.choice([0.0, rng.uniform(0, 80)])),
                         "Q": params.R * np.array([qa, qc, qb])})
    c.case_table(out, SUB, "cue_strike", "stick_ball.instantaneous_point.cue_strike", cs_cases,
                 lambda i: sb_ip.cue_strike(i["m"], i["M"], i["R"], i["V0"], i["phi"], i["theta"], A(i["Q"])),
                 note="cue_strike(m, M, R, V0, phi, theta, Q) with Q = R * [a, c, b] (c = sqrt(1 - a^2 - b^2)); out = [v, w]")
    sq_cases = [{"m_b": 0.170097, "m_e": float(rng.uniform(0.002, 0.02)), "a": float(rng.uniform(-1, 1)),
                 "throttle": float(rng.choice([1.0, 0.0, 0.5, 2.0]))} for _ in range(200)]
    c.case_table(out, SUB, "get_squirt_angle", "stick_ball.squirt.get_squirt_angle", sq_cases,
                 lambda i: squirt.get_squirt_angle(i["m_b"], i["m_e"], i["a"], i["throttle"]))


def gen_ball_table(out: Path, rng: np.random.Generator) -> None:
    names = {m.value: cls for m, cls in ph.ball_table_models.items()}
    models = [("default", names["frictionless_inelastic"]()), ("min_bounce_0p05", names["frictionless_inelastic"](min_bounce_height=0.05)),
              ("default", names["frictional_inelastic"]()), ("min_bounce_0", names["frictional_inelastic"](min_bounce_height=0.0)),
              ("min_bounce_0p05", names["frictional_inelastic"](min_bounce_height=0.05))]
    for tag, model in models:
        label = f"{model.model.value}__{tag}"
        rows = []
        for k in range(200):
            game = GAME_CHOICES[k % 3]
            params = random_params(rng, game, vary=k % 2 == 1)
            R = params.R
            v = np.array([*(unit2(rng)[:2] * rng.uniform(0, 4)), -float(c.mixed_scale(rng, 1e-3, 5))])
            if k % 9 == 0:
                v[:2] = 0.0
            w = rng.uniform(-60, 60, size=3) if k % 7 else np.zeros(3)
            if k % 13 == 0:  # rolling-compatible horizontal spin
                w[:2] = [-v[1] / R, v[0] / R]
            z = R + float(rng.choice([0.0, 1e-9, -1e-9, 1e-4]))
            ball_d = ball_in("1", np.array([[rng.uniform(0.2, 0.8), rng.uniform(0.2, 1.6), z], v, w]), const.airborne, params)
            row = {"in": {"ball": c.to_data(ball_d)}}
            row["make_kiss"] = case_out(lambda: model.make_kiss(mk(ball_d)))
            row["solve"] = case_out(lambda: model.solve(mk(ball_d)))
            row["resolve"] = case_out(lambda: model.resolve(mk(ball_d), inplace=False))
            rows.append(row)
        write(out, f"ball_table__{label}", {"slot": "ball_table", "model": dump_model(model),
              "note": "out: ball {id,state}; make_kiss sets z = R, solve assumes z == R"}, rows)
    # pure functions
    fe = [{"vz0": -float(c.mixed_scale(rng, 1e-3, 5)), "e_t": float(rng.uniform(0.1, 1.0))} for _ in range(100)]
    fe += [{"vz0": 0.5, "e_t": 0.5}, {"vz0": 0.0, "e_t": 0.5}]
    c.case_table(out, SUB, "frictionless_inelastic_table_resolve_ball_table", "ball_table.frictionless_inelastic._resolve_ball_table",
                 fe, lambda i: bt_fl._resolve_ball_table(i["vz0"], i["e_t"]))
    hs = []
    for k in range(200):
        R = 0.028575
        v = np.array([*(rng.uniform(-3, 3, size=2)), -float(c.mixed_scale(rng, 1e-3, 5))])
        w = rng.uniform(-60, 60, size=3)
        if k % 8 == 0:
            w = np.array([-v[1] / R, v[0] / R, 0.0])
        hs.append({"v_i": v, "w_i": w, "R": R, "mu_k": float(rng.uniform(0.05, 0.6)), "e": float(rng.uniform(0.1, 1.0))})
    c.case_table(out, SUB, "resolve_sphere_half_space_collision_z_normal",
                 "resolve_sphere_half_space_collision_z_normal", hs,
                 lambda i: shs.resolve_sphere_half_space_collision_z_normal(A(i["v_i"]), A(i["w_i"]), i["R"], i["mu_k"], i["e"]),
                 note="out = [v_f, w_f]")
    hs2 = []
    for x in hs:
        n = rng.normal(size=3)
        n /= np.linalg.norm(n)
        v = np.array(x["v_i"]); v = v - n * abs(float(np.dot(v, n))) * 0.0
        if np.dot(v, n) >= 0:
            v = v - 2 * n * np.dot(v, n) - n * 0.1
        hs2.append({"normal": n, "rvw": np.array([[0.5, 0.5, 0.0], v, x["w_i"]]), "R": x["R"], "mu_k": x["mu_k"], "e": x["e"]})
    c.case_table(out, SUB, "resolve_sphere_half_space_collision", "resolve_sphere_half_space_collision", hs2,
                 lambda i: shs.resolve_sphere_half_space_collision(A(i["normal"]), A(i["rvw"]), i["R"], i["mu_k"], i["e"]))
    ft = []
    for x in hs:
        rvw = np.array([[0.5, 0.5, x["R"]], x["v_i"], x["w_i"]])
        ft.append({"rvw": rvw, "R": x["R"], "u": x["mu_k"], "e": x["e"]})
    c.case_table(out, SUB, "frictional_inelastic_table_resolve_ball_table", "ball_table.frictional_inelastic._resolve_ball_table",
                 ft, lambda i: bt_fi._resolve_ball_table(A(i["rvw"]).copy(), i["R"], i["u"], i["e"]),
                 note="_resolve_ball_table(rvw, R, u_s, e_t) -> rvw")


def gen_pocket_off_transition(out: Path, rng: np.random.Generator) -> None:
    pocket_model = next(iter(ph.ball_pocket_models.values()))()
    rows = []
    for tname in (c.TableName.SEVEN_FOOT_SHOWOOD, c.TableName.SNOOKER_GENERIC):
        table = c.table_by_name(tname)
        for k in range(60):
            pk = list(table.pockets.values())[k % len(table.pockets)]
            params = BallParams.default(GameType.EIGHTBALL if tname == c.TableName.SEVEN_FOOT_SHOWOOD else GameType.SNOOKER)
            pos = np.array([pk.a + rng.normal() * 0.01, pk.b + rng.normal() * 0.01, params.R])
            vel, w, s = motion(rng, params.R, unit2(rng), float(rng.uniform(0.1, 3)), str(rng.choice(["rolling", "sliding"])))
            ball_d = ball_in(str(1 + k % 15), np.array([pos, vel, w]), s, params)
            if k % 10 == 0:
                pk.add("dummy")
            row = {"in": {"table": tname.value, "pocket": pk.id, "pocket_contains": sorted(pk.contains), "ball": c.to_data(ball_d)}}
            row["resolve"] = case_out(lambda: pocket_model.resolve(mk(ball_d), pk, inplace=False))
            if k % 10 == 0:
                pk.remove("dummy")
            rows.append(row)
    write(out, "ball_pocket__canonical", {"slot": "ball_pocket", "model": dump_model(pocket_model),
          "note": "out: [ball {id,state}, pocket {id,contains}]; contains is the pocket content before the call "
                  "(in.pocket_contains) plus the ball id"}, rows)

    off_model = next(iter(ph.ball_off_table_models.values()))()
    rows = []
    for k in range(80):
        params = BallParams.default(GAME_CHOICES[k % 3])
        v, w, s = motion(rng, params.R, unit2(rng), float(rng.uniform(0.1, 5)), "airborne")
        ball_d = ball_in("1", np.array([[rng.uniform(-0.1, 1.1), rng.uniform(-0.1, 2.1), params.R + rng.uniform(0, 0.3)], v, w]), s, params)
        row = {"in": {"ball": c.to_data(ball_d)}}
        row["make_kiss"] = case_out(lambda: off_model.make_kiss(mk(ball_d))) if hasattr(off_model, "make_kiss") else {"error": "NoMakeKiss"}
        row["solve"] = case_out(lambda: off_model.solve(mk(ball_d)))
        row["resolve"] = case_out(lambda: off_model.resolve(mk(ball_d), inplace=False))
        rows.append(row)
    write(out, "ball_off_table__freeze", {"slot": "ball_off_table", "model": dump_model(off_model)}, rows)

    tr_model = next(iter(ph.ball_transition_models.values()))()
    rows = []
    for et in (EventType.SPINNING_STATIONARY, EventType.ROLLING_STATIONARY, EventType.ROLLING_SPINNING,
               EventType.SLIDING_ROLLING):
        for k in range(50):
            params = BallParams.default(GAME_CHOICES[k % 3])
            R = params.R
            tiny = float(rng.choice([0.0, 1e-14, 1e-13, 1e-12, 5e-12, 1e-10, 1e-3, 0.5]))
            start = {EventType.SPINNING_STATIONARY: const.spinning, EventType.ROLLING_STATIONARY: const.rolling,
                     EventType.ROLLING_SPINNING: const.rolling, EventType.SLIDING_ROLLING: const.sliding}[et]
            if rng.random() < 0.1:
                start = int(rng.integers(0, 6))  # wrong start state (assert)
            v = rng.normal(size=3) * tiny
            w = rng.normal(size=3) * tiny
            if et == EventType.SLIDING_ROLLING:
                v = rng.normal(size=3) * 2
                w = np.array([-v[1] / R, v[0] / R, rng.normal()])
            ball_d = ball_in("1", np.array([[0.4, 0.8, R], v, w]), start, params)
            row = {"in": {"event_type": et.value, "ball": c.to_data(ball_d)}}
            row["resolve"] = case_out(lambda: tr_model.resolve(mk(ball_d), et, inplace=False))
            rows.append(row)
    write(out, "transition__canonical", {"slot": "transition", "model": dump_model(tr_model),
          "note": "assertions fire for a wrong start state or for residual velocities >= 1e-12"}, rows)


# ------------------------------------------------------------------------------ pure functions

DOMAIN: dict[str, Callable[[np.random.Generator], Any]] = {
    "time": lambda r: float(r.uniform(0, 0.06)),
    "t_c": lambda r: float(r.uniform(0.01, 0.03)),
    "t_f": lambda r: float(r.uniform(0.02, 0.08)),
    "t_stick": lambda r: float(r.uniform(0, 0.03)),
    "time_stick": lambda r: float(r.uniform(0, 0.03)),
    "time_slip": lambda r: float(r.uniform(0, 0.06)),
    "compression_duration": lambda r: float(r.uniform(0.01, 0.03)),
    "tau": lambda r: float(r.uniform(0, 4.0)),
    "omega_n": lambda r: float(r.uniform(50, 120)),
    "omega_t": lambda r: float(r.uniform(60, 220)),
    "omega_ratio": lambda r: float(r.uniform(1.02, 1.98)),
    "e_n": lambda r: float(r.uniform(0.2, 0.99)),
    "mu": lambda r: float(r.uniform(0.03, 0.9)),
    "eta_squared": lambda r: float(r.uniform(0.9, 3.4)),
    "v_n_0": lambda r: -float(r.uniform(0.02, 5)),
    "v_t_0": lambda r: -float(r.uniform(0.0, 5)),
    "v_t_0_by_v_n_0": lambda r: float(r.uniform(0, 8)),
    "beta_t": lambda r: 3.5, "beta_n": lambda r: 1.0,
    "beta_t_by_beta_n": lambda r: 3.5,
    "k_n": lambda r: 1e3, "m": lambda r: 0.170097,
    "poisson_ratio": lambda r: float(r.uniform(0.0, 0.5)),
    "v_t_stick_0": lambda r: float(r.uniform(-3, 0)),
    "u_t_stick_0": lambda r: float(r.uniform(-0.01, 0.01)),
    "v_t_stick": lambda r: float(r.uniform(-3, 0)),
    "u_t_stick": lambda r: float(r.uniform(-0.01, 0.01)),
    "s": lambda r: float(r.choice([-1.0, 1.0])),
}


def sample_args(rng: np.random.Generator, fn: Callable[..., Any], extra: dict[str, Any] | None = None) -> dict[str, Any]:
    sig = inspect.signature(fn)
    args: dict[str, Any] = {}
    for name, p in sig.parameters.items():
        if extra and name in extra:
            args[name] = extra[name](rng)
        elif name in DOMAIN:
            args[name] = DOMAIN[name](rng)
        elif p.default is not inspect.Parameter.empty:
            args[name] = p.default if rng.random() < 0.5 or p.default is None else p.default
        else:
            raise KeyError(f"no domain for argument '{name}' of {fn.__name__}")
    return args


def gen_pure(out: Path, rng: np.random.Generator) -> None:
    # stronge_compliant: every public function, with physically consistent arguments
    def phys(rng_: np.random.Generator, regime: str) -> dict[str, Any]:
        mu = float(rng_.uniform(0.05, 0.8))
        e_n = float(rng_.uniform(0.3, 0.98))
        ratio = float(rng_.uniform(1.05, 1.95))
        eta2 = 3.5 / ratio**2
        v_n_0 = -float(rng_.uniform(0.05, 5.0))
        thresholds = (mu * eta2, mu * (((1 + e_n) * 3.5) - eta2 / e_n))
        if regime == "initial_stick":
            r = float(rng_.uniform(0.0, thresholds[0]))
        elif regime == "slip_stick_slip":
            r = float(rng_.uniform(thresholds[0], max(thresholds[0] * 1.001, thresholds[1])))
        else:
            r = float(rng_.uniform(max(thresholds[0], thresholds[1]), max(thresholds[0], thresholds[1]) + 3))
        v_t_0 = r * v_n_0
        omega_n = float(sc.frequency_n(1.0, 1e3, 0.170097))
        omega_t = float(sc.frequency_t(omega_n, 3.5, eta2))
        t_c = float(sc.compression_duration(omega_n))
        t_f = float(sc.collision_duration(t_c, e_n))
        base = {"v_n_0": v_n_0, "v_t_0": v_t_0, "v_t_0_by_v_n_0": r, "mu": mu, "e_n": e_n, "eta_squared": eta2,
                "beta_t": 3.5, "beta_n": 1.0, "beta_t_by_beta_n": 3.5, "k_n": 1e3, "m": 0.170097,
                "omega_n": omega_n, "omega_t": omega_t, "t_c": t_c, "compression_duration": t_c, "t_f": t_f,
                "time": float(rng_.uniform(0.0, t_f * 1.1)), "tau": float(rng_.uniform(0, 4.0)),
                "omega_ratio": ratio, "poisson_ratio": float(rng_.uniform(0.0, 0.5)), "s": float(rng_.choice([-1.0, 1.0])),
                "e_n_": e_n}
        if regime == "slip_stick_slip":
            try:
                t_stick = sc.stick_time_for_initial_slip(r, 3.5, mu, e_n, eta2, t_c)
                u_ss = sc.u_t_initial_slip(t_stick, t_c, v_n_0, mu, eta2, omega_n, e_n)
                v_ss = sc.v_t_initial_slip(t_stick, t_c, v_t_0, v_n_0, mu, 3.5, omega_n, e_n)
                base.update({"t_stick": float(t_stick), "time_stick": float(t_stick), "u_t_stick": float(u_ss),
                             "v_t_stick": float(v_ss), "u_t_stick_0": float(u_ss), "v_t_stick_0": float(v_ss),
                             "time_slip": float(rng_.uniform(t_stick, t_f))})
            except Exception:  # noqa: BLE001
                pass
        for kk, gen in DOMAIN.items():
            base.setdefault(kk, gen(rng_))
        return base

    regimes = ("initial_stick", "slip_stick_slip", "gross_slip")
    for name, fn in inspect.getmembers(sc, inspect.isroutine):
        if name.startswith("_") or getattr(fn, "__module__", "") != sc.__name__:
            continue
        cases = []
        sig = inspect.signature(fn)
        for k in range(160):
            b = phys(rng, regimes[k % 3])
            cases.append({n: b[n] for n in sig.parameters})
        c.case_table(out, SUB, f"stronge__{name}", f"stronge_compliant.{name}", cases,
                     lambda i, fn=fn: fn(**i),
                     note="pure function of its keyword arguments; arguments are physically consistent "
                          "(initial stick / slip-stick-slip / gross slip regimes). slip_time_for_initial_stick "
                          "uses scipy.optimize.toms748")

    # han 2005
    hp = [{"rvw": c.regime_rvw(rng, "sliding", R=0.028575)[0], "e_c": float(rng.uniform(0.5, 0.95))} for _ in range(150)]
    for i in hp:
        i["rvw"][1] = np.array([*(rng.uniform(-3, 3, size=2)), 0.0])
    c.case_table(out, SUB, "han_get_ball_cushion_restitution", "han_2005.properties.get_ball_cushion_restitution", hp,
                 lambda i: han_props.get_ball_cushion_restitution(A(i["rvw"]), i["e_c"]))
    hf = [{"rvw": x["rvw"], "f_c": float(rng.uniform(0.05, 0.5))} for x in hp]
    c.case_table(out, SUB, "han_get_ball_cushion_friction", "han_2005.properties.get_ball_cushion_friction", hf,
                 lambda i: han_props.get_ball_cushion_friction(A(i["rvw"]), i["f_c"]))
    h2 = []
    for k in range(200):
        R = float(rng.choice([0.028575, 0.02619375, 0.03075]))
        n2 = rng.normal(size=2); n2 /= np.linalg.norm(n2)
        n = np.array([n2[0], n2[1], 0.0])
        vel = n * float(rng.uniform(0.1, 5)) + np.array([-n[1], n[0], 0]) * float(rng.uniform(-3, 3))
        rvw = np.array([[0.5, 0.5, R], vel, rng.uniform(-60, 60, size=3)])
        h2.append({"rvw": rvw, "xy_normal": n, "R": R, "m": 0.170097, "h": float(rng.uniform(0.7, 1.4)) * 2 * R * 0.64,
                   "e_c": float(rng.uniform(0.5, 0.95)), "f_c": float(rng.uniform(0.05, 0.5))})
    c.case_table(out, SUB, "han2005", "han_2005.model.han2005", h2,
                 lambda i: han.han2005(A(i["rvw"]).copy(), A(i["xy_normal"]), i["R"], i["m"], i["h"], i["e_c"], i["f_c"]),
                 note="xy_normal points from the ball into the cushion")

    # ball-ball pure
    rb = []
    for k in range(200):
        R = 0.028575
        d = unit2(rng)
        pos1 = np.array([0.5, 0.5, R]); pos2 = pos1 + d * 2 * R
        v1 = d * float(rng.uniform(0.1, 6)) + rng.normal(size=3) * np.array([0.3, 0.3, 0.0])
        v2 = rng.normal(size=3) * np.array([1.0, 1.0, 0.0]) * (k % 2)
        rb.append({"rvw1": np.array([pos1, v1, rng.uniform(-60, 60, size=3)]),
                   "rvw2": np.array([pos2, v2, rng.uniform(-60, 60, size=3) * (k % 3 != 0)]), "R": R,
                   "u_b": float(rng.uniform(0.01, 0.2)), "e_b": float(rng.uniform(0.7, 0.99))})
    c.case_table(out, SUB, "frictional_inelastic_resolve_ball_ball", "ball_ball.frictional_inelastic._resolve_ball_ball", rb,
                 lambda i: bb_fi._resolve_ball_ball(A(i["rvw1"]).copy(), A(i["rvw2"]).copy(), i["R"], i["u_b"], i["e_b"]),
                 note="out = [rvw1, rvw2]")
    xn = []
    for x in rb:
        xn.append({"v1": x["rvw1"][1], "w1": x["rvw1"][2], "v2": x["rvw2"][1], "w2": x["rvw2"][2],
                   "R": x["R"], "u_b": x["u_b"], "e_b": x["e_b"]})
    for x in xn:
        x["v1"] = np.array([abs(x["v1"][0]) + 0.2, x["v1"][1], x["v1"][2]])
    c.case_table(out, SUB, "frictional_inelastic_resolve_ball_ball_x_normal", "ball_ball.frictional_inelastic._resolve_ball_ball_x_normal", xn,
                 lambda i: bb_fi._resolve_ball_ball_x_normal(A(i["v1"]), A(i["w1"]), A(i["v2"]), A(i["w2"]), i["R"], i["u_b"], i["e_b"]),
                 note="line of centers along +x: out = [v1, w1, v2, w2]")
    c.case_table(out, SUB, "frictionless_elastic_resolve_ball_ball", "ball_ball.frictionless_elastic._resolve_ball_ball",
                 [{"rvw1": x["rvw1"], "rvw2": x["rvw2"], "R": x["R"]} for x in rb],
                 lambda i: bb_fe._resolve_ball_ball(A(i["rvw1"]).copy(), A(i["rvw2"]).copy(), i["R"]))
    cb = []
    for x in rb[:120]:
        cb.append({"rvw1": x["rvw1"], "rvw2": x["rvw2"], "R": x["R"], "M": 0.170097,
                   "u_s1": float(rng.uniform(0.1, 0.5)), "u_s2": float(rng.uniform(0.1, 0.5)), "u_b": x["u_b"],
                   "e_b": x["e_b"], "deltaP": None if rng.random() < 0.6 else float(rng.uniform(1e-3, 1e-2)), "N": int(rng.choice([1000, 300]))})
    c.case_table(out, SUB, "mathavan_collide_balls", "ball_ball.frictional_mathavan.collide_balls", cb,
                 lambda i: bb_ma.collide_balls(A(i["rvw1"]).copy(), A(i["rvw2"]).copy(), i["R"], i["M"], i["u_s1"], i["u_s2"],
                                              i["u_b"], i["e_b"], i["deltaP"], i["N"]),
                 note="out = [rvw1, rvw2]")

    # mathavan_2010 internals
    mm_domain = {
        "M": lambda r: 0.170097, "R": lambda r: float(r.choice([0.028575, 0.02619375])),
        "h": lambda r: float(r.uniform(0.7, 1.4)) * 0.64 * 2 * 0.028575,
        "ee": lambda r: float(r.uniform(0.5, 0.95)), "mu_s": lambda r: float(r.uniform(0.1, 0.5)),
        "mu_w": lambda r: float(r.uniform(0.05, 0.5)), "sin_theta": lambda r: float(r.uniform(0.0, 0.5)),
        "cos_theta": lambda r: float(r.uniform(0.85, 1.0)),
        "vx": lambda r: float(r.uniform(-3, 3)), "vy": lambda r: float(r.uniform(0.1, 5)),
        "omega_x": lambda r: float(r.uniform(-60, 60)), "omega_y": lambda r: float(r.uniform(-60, 60)),
        "omega_z": lambda r: float(r.uniform(-60, 60)), "slip_angle": lambda r: float(r.uniform(-3.1, 3.1)),
        "slip_angle_prime": lambda r: float(r.uniform(-3.1, 3.1)), "delta_p": lambda r: float(r.choice([1e-3, 1e-4, 5e-3])),
        "max_steps": lambda r: int(r.choice([500, 1000, 5000])), "target_work_rebound": lambda r: float(r.uniform(0, 0.5)),
        "v0": lambda r: float(r.uniform(0.2, 5)), "alpha": lambda r: float(r.uniform(0.05, 1.5)),
        "omega0S": lambda r: float(r.uniform(-60, 60)), "omega0T": lambda r: float(r.uniform(-60, 60)),
        "vy_": lambda r: 0.0,
    }
    for name in ("get_sin_and_cos_theta", "calculate_slip_speeds_and_angles", "update_velocity", "update_angular_velocity",
                 "calculate_work_done", "compression_phase", "restitution_phase", "solve", "solve_paper"):
        fn = getattr(mav, name)
        cases = [sample_args(rng, fn, mm_domain) for _ in range(120)]
        if name == "get_sin_and_cos_theta":
            for i in cases:
                i["h"] = float(rng.uniform(0.5, 1.5)) * i["R"]
        c.case_table(out, SUB, f"mathavan2010__{name}", f"ball_cushion.mathavan_2010.model.{name}", cases,
                     lambda i, fn=fn: fn(**i), note="pure function of its keyword arguments")


def generate(out: Path) -> None:
    rng = c.rng_for("resolve")
    gen_ball_ball(out, rng)
    gen_cushions(out, rng)
    gen_stick_ball(out, rng)
    gen_ball_table(out, rng)
    gen_pocket_off_transition(out, rng)
    gen_pure(out, rng)
