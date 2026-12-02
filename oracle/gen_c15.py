"""Reference data of work package C15 -> fixtures/c15/.

The cushion resolvers without Mathavan (``ball_cushion/core.py``, ``han_2005``,
``impulse_frictional_inelastic``, ``stronge_compliant``, ``unrealistic``,
``sphere_half_space_collision.py``). The ordinary tables
``fixtures/unit/resolve/ball_{linear,circular}_cushion__*.json``, ``han*.json`` and
``resolve_sphere_half_space_collision*.json`` cover physically sensible inputs. This
generator adds what they do not reach:

* ``c15/stress_airborne.json`` and ``c15/stress_nonairborne.json``: the 50 + 50 random
  configurations of ``tests/physics/resolve/ball_cushion/test_make_kiss.py``
  (``np.random.default_rng(42)``, same draw order as the test; Rust has no PCG64). The
  case holds the test's inputs and ``make_kiss``'s resulting ball position.
* ``c15/edge_cases.json``: failure paths and degenerate geometry (zero divisors,
  asserts, NaN and infinite inputs, degenerate cushions, Newton exits, the table
  constraint rotation), recorded by calling the Python code directly.

    .\\oracle\\run.ps1 oracle\\gen_c15.py                 -> fixtures/c15/
    .\\oracle\\run.ps1 oracle\\gen_c15.py --out some\\dir  -> some\\dir/c15/

The module also exposes ``generate(out)`` like every generator of ``gen_all.py``.

An edge case is ``{"in": {"op": ..., ...}, "out": ... | "error": ...}``:

* ``op = "han2005" | "han_get_ball_cushion_friction" | "z_normal" | "sphere"``: ``args`` are
  the keyword arguments (lists for arrays); ``out`` is the returned array(s).
* ``op = "model"``: ``slot`` (``linear`` / ``circular``), ``model`` ``{name, params}``,
  ``cushion`` (a synthetic segment), ``ball`` (``{id, state, params}``) and ``call``
  (``make_kiss`` / ``solve`` / ``resolve``); ``out`` is the ball ``{id, state}``.

Non-finite floats are the strings ``"NaN"``, ``"Infinity"``, ``"-Infinity"``.
"""

from __future__ import annotations

import argparse
from pathlib import Path
from typing import Any

import common as c
import numpy as np

import pooltool.constants as const
import pooltool.physics as ph
import pooltool.physics.resolve.ball_cushion.han_2005.model as han
import pooltool.physics.resolve.ball_cushion.han_2005.properties as han_props
import pooltool.physics.resolve.sphere_half_space_collision as shs
from pooltool.objects import (
    Ball,
    BallParams,
    CircularCushionSegment,
    LinearCushionSegment,
    PocketTableSpecs,
)
from pooltool.objects.ball.datatypes import BallState
from pooltool.physics.resolve.models import BallLCushionModel

SUB = "c15"
INF = float("inf")
NAN = float("nan")

SPECS = PocketTableSpecs()
H = SPECS.cushion_height
NOSE = SPECS.cushion_nose_radius
PARAMS = BallParams.default()
R = PARAMS.R
PARAM_FIELDS = {"m", "R", "u_s", "u_r", "u_sp_proportionality", "u_b", "e_b", "e_t", "e_c", "f_c", "g"}


# --------------------------------------------------------------------------------------
# Building blocks (the conftest fixtures of the upstream tests)
# --------------------------------------------------------------------------------------


def lin(p1=(0.0, -1.0, H), p2=(0.0, 1.0, H), nose=NOSE) -> dict:
    return {"type": "linear", "id": "cushion", "p1": list(p1), "p2": list(p2), "nose_radius": nose}


def circ(center=(0.0, 0.0, H), radius=0.01, nose=NOSE, arc_start=0.0, arc_span=2 * np.pi) -> dict:
    return {
        "type": "circular", "id": "pocket_cushion", "center": list(center), "radius": radius,
        "nose_radius": nose, "arc_start": arc_start, "arc_span": arc_span,
    }


def build_cushion(d: dict):
    if d["type"] == "linear":
        return LinearCushionSegment(
            d["id"], p1=np.array(d["p1"], dtype=np.float64), p2=np.array(d["p2"], dtype=np.float64),
            nose_radius=d["nose_radius"],
        )
    return CircularCushionSegment(
        d["id"], center=np.array(d["center"], dtype=np.float64), radius=d["radius"],
        nose_radius=d["nose_radius"], arc_start=d["arc_start"], arc_span=d["arc_span"],
    )


def ball_json(pos, vel=(0.0, 0.0, 0.0), w=(0.0, 0.0, 0.0), s=const.sliding, t=0.5, params=None) -> dict:
    p = c.dump_params(PARAMS)
    if params:
        p.update(params)
    return {"id": "1", "state": {"rvw": [list(pos), list(vel), list(w)], "s": int(s), "t": t}, "params": p}


def build_ball(d: dict) -> Ball:
    params = {k: v for k, v in d["params"].items() if k in PARAM_FIELDS}
    b = Ball.create(d["id"], **params)
    b.state = BallState(np.array(d["state"]["rvw"], dtype=np.float64), d["state"]["s"], d["state"]["t"])
    return b


def out_ball(b: Ball) -> dict:
    return {"id": b.id, "state": c.dump_ball_state(b)}


def model_json(name: str, **params) -> dict:
    return {"name": name, "params": params}


def build_model(slot: str, d: dict):
    registry = ph.ball_lcushion_models if slot == "linear" else ph.ball_ccushion_models
    for key, cls in registry.items():
        if key.value == d["name"]:
            return cls(**d["params"])
    raise KeyError(d["name"])


def touch_distance(cushion: dict) -> float:
    return R + cushion["nose_radius"]


def table_height_ball(x: float, **kw) -> dict:
    """A ball on the table at the target distance of the standard linear cushion (-x side)."""
    r = touch_distance(lin())
    xy = float(np.sqrt(r**2 - (R - H) ** 2))
    return ball_json((-xy + x, 0.0, R), **kw)


# --------------------------------------------------------------------------------------
# Stress cases (tests/physics/resolve/ball_cushion/test_make_kiss.py)
# --------------------------------------------------------------------------------------


def ball_at(cushion: LinearCushionSegment, theta_deg: float, penetrance: float, vel, s: int) -> Ball:
    h_cushion = cushion.p1[2]
    r = R + cushion.nose_radius - penetrance
    theta_rad = np.radians(theta_deg)
    xb = -r * np.cos(theta_rad)
    zb = h_cushion + r * np.sin(theta_rad)
    ball = Ball("cue")
    ball.state.rvw[0] = (xb, 0, zb)
    ball.state.rvw[1] = vel
    ball.state.s = s
    return ball


def ball_on_table(cushion: LinearCushionSegment, penetrance: float, vel, s: int) -> Ball:
    h_cushion = cushion.p1[2]
    r = R + cushion.nose_radius - penetrance
    xy_dist = float(np.sqrt(r**2 - (R - h_cushion) ** 2))
    ball = Ball("cue")
    ball.state.rvw[0] = (-xy_dist, 0, R)
    ball.state.rvw[1] = vel
    ball.state.s = s
    return ball


def stress_cases() -> tuple[list[dict], list[dict]]:
    cushion = build_cushion(lin())
    kiss = ph.ball_lcushion_models[BallLCushionModel.MATHAVAN_2010]()

    rng = np.random.default_rng(42)
    airborne = []
    for _ in range(50):
        theta_deg = float(rng.uniform(-85.0, 85.0))
        penetrance = float(rng.uniform(-0.01, 0.005))
        vel_dir = rng.standard_normal(3)
        vel_dir /= np.linalg.norm(vel_dir)
        speed = float(rng.uniform(0.1, 2.0))
        vel = (float(speed * vel_dir[0]), float(speed * vel_dir[1]), float(speed * vel_dir[2]))
        ball = ball_at(cushion, theta_deg, penetrance, vel, const.airborne)
        pos_before = ball.state.rvw[0].tolist()
        kiss.make_kiss(ball, cushion)
        airborne.append({"in": {"theta_deg": theta_deg, "penetrance": penetrance, "vel": list(vel),
                                "pos_before": pos_before},
                         "out": ball.state.rvw[0].tolist()})

    rng = np.random.default_rng(42)
    states = (const.sliding, const.rolling)
    nonairborne = []
    for _ in range(50):
        penetrance = float(rng.uniform(-0.01, 0.005))
        vel_xy = rng.standard_normal(2)
        vel_xy /= np.linalg.norm(vel_xy)
        speed = float(rng.uniform(0.1, 2.0))
        vel = (float(speed * vel_xy[0]), float(speed * vel_xy[1]), 0.0)
        state = states[int(rng.integers(0, 2))]
        ball = ball_on_table(cushion, penetrance, vel, state)
        pos_before = ball.state.rvw[0].tolist()
        kiss.make_kiss(ball, cushion)
        nonairborne.append({"in": {"penetrance": penetrance, "vel": list(vel), "s": int(state),
                                   "pos_before": pos_before},
                            "out": ball.state.rvw[0].tolist()})
    return airborne, nonairborne


# --------------------------------------------------------------------------------------
# Edge cases
# --------------------------------------------------------------------------------------


def cases() -> list[dict]:
    out: list[dict] = []

    def fn(op: str, **args) -> None:
        out.append({"op": op, "args": args})

    def model(slot: str, call: str, name: str, cushion: dict, ball: dict, **params) -> None:
        out.append({"op": "model", "slot": slot, "call": call, "model": model_json(name, **params),
                    "cushion": cushion, "ball": ball})

    rvw_ok = [[0.5, 0.5, R], [1.2, 0.4, 0.0], [10.0, -20.0, 30.0]]
    n_x = [1.0, 0.0, 0.0]

    # ---- han2005: asserts, zero divisors, NaN, domain of arcsin
    base = dict(rvw=rvw_ok, xy_normal=n_x, R=R, m=0.170097, h=H, e_c=0.85, f_c=0.2)
    fn("han2005", **base)
    for k, v in (("m", 0.0), ("m", -0.0), ("R", 0.0), ("R", -0.0), ("h", 3 * R), ("h", -3 * R),
                 ("h", NAN), ("h", INF), ("e_c", NAN), ("f_c", 0.0), ("f_c", NAN), ("m", NAN),
                 ("m", INF), ("R", INF), ("R", NAN)):
        fn("han2005", **{**base, k: v})
    for rvw in ([[0.5, 0.5, R], [-1.2, 0.4, 0.0], [1, 2, 3]],       # moving away
                [[0.5, 0.5, R], [0.0, 0.4, 0.0], [1, 2, 3]],        # vx == 0
                [[0.5, 0.5, R], [1.2, 0.4, 1e-9], [1, 2, 3]],       # vz tiny: isclose
                [[0.5, 0.5, R], [1.2, 0.4, 1e-7], [1, 2, 3]],       # vz not close to 0
                [[0.5, 0.5, R], [1.2, 0.4, 0.5], [1, 2, 3]],
                [[0.5, 0.5, R], [NAN, 0.4, 0.0], [1, 2, 3]],
                [[0.5, 0.5, R], [1.2, NAN, 0.0], [1, 2, 3]],
                [[0.5, 0.5, R], [1.2, 0.4, 0.0], [NAN, 2, 3]],
                [[0.5, 0.5, R], [INF, 0.4, 0.0], [1, 2, 3]],
                [[0.5, 0.5, R], [1.2, 0.0, 0.0], [0, 0, 0]],        # PzS vs mu*PzE boundary-ish
                [[0.5, 0.5, R], [1.2, 0.4, 0.0], [0, 0, 0]],
                [[0.5, 0.5, R], [1.2, 0.0, 0.0], [0, 0, 1e6]],
                [[0.5, 0.5, R], [1.2, 0.4, 0.0], [1e3, 1e3, 1e3]]):
        fn("han2005", **{**base, "rvw": rvw})
    for xy_normal in ([0.0, 0.0, 0.0], [NAN, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0],
                      [0.6, -0.8, 0.0], [-0.6, -0.8, 0.0]):
        fn("han2005", **{**base, "xy_normal": xy_normal, "rvw": [[0.5, 0.5, R], [-0.6, 0.8, 0.0], [3, 4, 5]]})
        fn("han2005", **{**base, "xy_normal": xy_normal})
    for rvw in (rvw_ok, [[0.5, 0.5, R], [0.0, 0.0, 0.0], [0, 0, 0]], [[0.5, 0.5, R], [NAN, NAN, 0.0], [0, 0, 0]],
                [[0.5, 0.5, R], [-1.0, 1.0, 0.0], [0, 0, 0]], [[0.5, 0.5, R], [1.0, -1.0, 0.0], [0, 0, 0]],
                [[0.5, 0.5, R], [0.0, -1.0, 0.0], [0, 0, 0]], [[0.5, 0.5, R], [-1.0, -1.0, 0.0], [0, 0, 0]]):
        fn("han_get_ball_cushion_friction", rvw=rvw, f_c=0.2)

    # ---- the z-normal sphere / half-space collision
    zbase = dict(v_i=[1.0, 0.5, -2.0], w_i=[10.0, -5.0, 3.0], R=R, mu_k=0.2, e=0.85)
    fn("z_normal", **zbase)
    for k, v in (("R", 0.0), ("R", -0.0), ("R", NAN), ("R", INF), ("mu_k", 0.0), ("mu_k", NAN), ("mu_k", 1e3),
                 ("e", 0.0), ("e", 1.0), ("e", NAN), ("e", -1.5), ("e", INF)):
        fn("z_normal", **{**zbase, k: v})
    for v_i in ([1.0, 0.5, 0.0], [1.0, 0.5, -0.0], [1.0, 0.5, 1e-12], [1.0, 0.5, NAN], [1.0, 0.5, -INF],
                [1.0, 0.5, -1e-300], [0.0, 0.0, -1.0], [NAN, 0.5, -1.0], [INF, 0.5, -1.0]):
        fn("z_normal", **{**zbase, "v_i": v_i})
    # the slip branch with R == 0: the scalar `2.5 / R` raises in numba
    for r0 in (0.0, -0.0):
        fn("z_normal", **{**zbase, "v_i": [5.0, 0.0, -0.1], "mu_k": 0.01, "R": r0})
    fn("z_normal", **{**zbase, "v_i": [5.0, 0.0, -0.1], "mu_k": 0.01})
    # no relative velocity at the contact point: R*w x z == v tangential
    fn("z_normal", **{**zbase, "v_i": [0.0, 0.0, -1.0], "w_i": [0.0, 0.0, 5.0]})
    fn("z_normal", **{**zbase, "v_i": [R * 3.0, 0.0, -1.0], "w_i": [0.0, 3.0, 0.0]})
    fn("z_normal", **{**zbase, "v_i": [R * 3.0, 0.0, -1.0], "w_i": [0.0, 3.0, 0.0], "R": 0.0})
    fn("z_normal", **{**zbase, "v_i": [0.0, 0.0, -1.0], "w_i": [0.0, 0.0, 5.0], "R": 0.0})
    fn("z_normal", **{**zbase, "v_i": [1.0, 0.5, -2.0], "w_i": [NAN, 0.0, 0.0]})
    fn("z_normal", **{**zbase, "v_i": [1e-3, 0.0, -2.0], "w_i": [0.0, 0.0, 0.0], "mu_k": 5.0})

    sbase = dict(normal=[0.0, 0.6, 0.8], rvw=[[0.5, 0.5, 0.0], [1.0, -2.0, -1.0], [3.0, 4.0, 5.0]], R=R, mu_k=0.2,
                 e=0.85)
    fn("sphere", **sbase)
    for normal in ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0],
                   [NAN, 0.0, 1.0], [INF, 0.0, 0.0], [1e-300, 0.0, 0.0], [0.0, 0.0, 5.0], [-0.0, -0.0, 1.0],
                   [1e-9, 0.0, 1.0], [-1e-9, 0.0, -1.0], [0.3, 0.4, -0.5]):
        fn("sphere", **{**sbase, "normal": normal})
    fn("sphere", **{**sbase, "R": 0.0})
    fn("sphere", **{**sbase, "rvw": [[0.5, 0.5, 0.0], [1.0, -2.0, 1.0], [3.0, 4.0, 5.0]]})

    # ---- make_kiss, linear
    cu = lin()
    tb = table_height_ball
    for s in (const.stationary, const.spinning, const.sliding, const.rolling, const.airborne,
              const.pocketed, const.off_table):
        model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-3, vel=(1.0, 0.3, 0.0), s=s))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-7, vel=(0.0, 0.0, 0.0)))        # zero velocity
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-7, vel=(0.0, 1.0, 0.0)))        # along the axis
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-7, vel=(1e-9, 1.0, 0.0)))       # grazing
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-7, vel=(-1.0, 0.0, 0.0)))       # moving away
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(0.0, vel=(1.0, 0.0, 0.0)))         # already touching
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(-1e-6, vel=(1.0, 0.0, 0.0)))       # at the target
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(-1e-6, vel=(1.0, 0.0, 0.0), s=const.airborne))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(2e-6, vel=(1.0, 0.0, 0.5), s=const.airborne))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(2e-6, vel=(1.0, 0.0, -0.5), s=const.airborne))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-3, vel=(NAN, 0.0, 0.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, tb(1e-3, vel=(INF, 0.0, 0.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((NAN, 0.0, R), vel=(1.0, 0.0, 0.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((NAN, 0.0, R), vel=(1.0, 0.0, 0.0),
                                                                       s=const.stationary))
    # the ball exactly on the cushion axis (arm length zero), and exactly above it
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((0.0, 0.0, H), s=const.stationary))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((0.0, 0.3, H), vel=(1.0, 0.0, 0.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", cu,
          ball_json((0.0, 0.0, H + R + NOSE + 0.005), s=const.stationary))
    model("linear", "make_kiss", "stronge_compliant_2d", cu,
          ball_json((0.0, 0.0, H + R + NOSE + 0.005), s=const.stationary, params={"R": R}))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((0.001, 0.0, H + 0.01), s=const.airborne,
                                                                       vel=(0.0, 0.0, -1.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((0.0, 0.0, H + 0.01), s=const.airborne,
                                                                       vel=(0.0, 0.0, -1.0)))
    # ball below the table plane or high above it
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((-0.04, 0.0, 0.0), vel=(1.0, 0.0, 0.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((-0.04, 0.0, 0.0), vel=(1.0, 0.0, 0.0),
                                                                       s=const.airborne))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((-0.04, 0.0, 0.2), vel=(1.0, 0.0, 0.0),
                                                                       s=const.airborne))
    model("linear", "make_kiss", "stronge_compliant_2d", cu, ball_json((-0.04, 0.0, 0.2), s=const.stationary))
    # degenerate cushions: p1 == p2 (numba ZeroDivisionError in the fallback)
    dg = lin(p1=(0.0, 0.0, H), p2=(0.0, 0.0, H))
    for s in (const.stationary, const.sliding):
        model("linear", "make_kiss", "stronge_compliant_2d", dg, tb(1e-3, vel=(1.0, 0.0, 0.0), s=s))
    model("linear", "solve", "stronge_compliant_2d", dg, tb(1e-3, vel=(1.0, 0.0, 0.0)))
    # a slanted cushion and one along x
    sl = lin(p1=(0.0, 0.0, H), p2=(1.0, 1.0, H))
    model("linear", "make_kiss", "stronge_compliant_2d", sl, ball_json((0.3, 0.2, R), vel=(0.2, 1.0, 0.0)))
    model("linear", "make_kiss", "stronge_compliant_2d", sl, ball_json((0.3, 0.2, R), vel=(0.2, 1.0, 0.0),
                                                                        s=const.stationary))
    model("linear", "resolve", "stronge_compliant_2d", sl, ball_json((0.2999, 0.2, R), vel=(0.5, 1.0, 0.0),
                                                                      w=(5.0, -4.0, 3.0)))

    # ---- make_kiss, circular
    cc = circ()
    rr = 0.05
    ring = circ(radius=rr)
    d = touch_distance(cc)
    horiz = cc["radius"] + float(np.sqrt(d**2 - (R - H) ** 2))
    for s in (const.stationary, const.sliding, const.airborne, const.pocketed, const.off_table):
        model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R),
                                                                              vel=(-1.0, 0.0, 0.0), s=s))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz + 1e-3, 0.0, R), vel=(-1.0, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R), vel=(1.0, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz, 0.0, R), vel=(-1.0, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R)))          # v == 0
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R), vel=(0.0, 1.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R),
                                                                         vel=(-1e-9, 1.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R), vel=(NAN, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((NAN, 0.0, R), vel=(-1.0, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R),
                                                                         vel=(INF, 0.0, 0.0)))
    # on the axis: the nearest nose point is the +x one; also the vertical normal
    for pos, vel, s in (((0.0, 0.0, R), (1.0, 0.0, 0.0), const.sliding),
                        ((0.0, 0.0, R), (0.0, 0.0, 0.0), const.stationary),
                        ((0.0, 0.0, 0.2), (0.0, 0.0, -1.0), const.airborne),
                        ((0.0, 0.0, 0.2), (0.0, 0.0, 0.0), const.stationary),
                        ((0.0, 0.0, 0.0), (0.0, 0.0, 0.0), const.stationary),
                        ((0.0, 0.0, H), (0.3, 0.0, 0.0), const.airborne),
                        ((cc["radius"], 0.0, H), (0.3, 0.0, 0.0), const.airborne),     # dist == 0
                        ((cc["radius"], 0.0, H), (0.3, 0.0, 0.0), const.sliding),
                        ((cc["radius"], 0.0, H + d), (0.0, 0.0, -1.0), const.airborne),   # at the target
                        ((cc["radius"], 0.0, H + d + 1e-7), (0.0, 0.0, -1.0), const.airborne),
                        ((cc["radius"] + d - 1e-7, 0.0, H), (-1.0, 0.0, 0.0), const.airborne),
                        ((0.5, 0.5, 0.01), (-1.0, -1.0, 0.0), const.sliding),
                        ((0.5, 0.5, 0.01), (-1.0, -1.0, 0.0), const.airborne)):
        model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json(pos, vel=vel, s=s))
    # slope == 0: velocity perpendicular to the offset from the nose circle
    model("circular", "make_kiss", "stronge_compliant_2d", cc, ball_json((horiz - 1e-7, 0.0, R + 0.01),
                                                                         vel=(0.0, 1.0, 0.0), s=const.airborne))
    # the wide ring: a ball inside it, an airborne ball rewound below the table plane
    ho = rr - float(np.sqrt(d**2 - (R - H) ** 2))
    model("circular", "make_kiss", "stronge_compliant_2d", ring, ball_json((ho + 1e-7, 0.0, R), vel=(1.0, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", ring, ball_json((ho + 1e-7, 0.0, R),
                                                                           s=const.stationary))
    model("circular", "make_kiss", "stronge_compliant_2d", ring, ball_json((ho + 1e-7, 0.0, R + 0.0105),
                                                                           vel=(0.0, 0.0, 1.0), s=const.airborne))
    model("circular", "make_kiss", "stronge_compliant_2d", ring, ball_json((ho - 1e-3, 0.0, R + 0.0105),
                                                                           vel=(0.0, 0.0, 1.0), s=const.airborne))
    model("circular", "make_kiss", "stronge_compliant_2d", ring, ball_json((0.0, 0.0, R), s=const.stationary))
    model("circular", "make_kiss", "stronge_compliant_2d", ring, ball_json((0.0, 0.0, R), vel=(1.0, 0.0, 0.0)))
    # a nose circle of radius 0 and a negative one
    for radius in (0.0, -0.01):
        model("circular", "make_kiss", "stronge_compliant_2d", circ(radius=radius),
              ball_json((0.02, 0.0, R), vel=(-1.0, 0.0, 0.0)))
        model("circular", "make_kiss", "stronge_compliant_2d", circ(radius=radius),
              ball_json((0.02, 0.0, R), s=const.stationary))
    # a nose circle that sits below the ball's reach: the constraint's sqrt of a negative number
    low = circ(center=(0.0, 0.0, 10.0))
    model("circular", "make_kiss", "stronge_compliant_2d", low, ball_json((0.1, 0.0, R), vel=(-1.0, 0.0, 0.0)))
    model("circular", "make_kiss", "stronge_compliant_2d", low, ball_json((0.1, 0.0, R), s=const.stationary))

    # ---- solve: the models on inputs that break their preconditions
    vin = (-1.0, 0.3, 0.0)

    def both(name: str, ball: dict, slot_cushions=((("linear", lin())), ("circular", circ())), call="solve",
             **params) -> None:
        for slot, cush in slot_cushions:
            model(slot, call, name, cush, ball, **params)

    on = ball_json((-0.0289, 0.0, R), vel=(1.0, 0.3, 0.0), w=(5.0, -4.0, 3.0))
    away = ball_json((-0.0289, 0.0, R), vel=(-1.0, 0.3, 0.0), w=(5.0, -4.0, 3.0))
    for name in ("han_2005", "impulse_frictional_inelastic_2d", "impulse_frictional_inelastic_3d",
                 "stronge_compliant_2d", "stronge_compliant_3d", "unrealistic"):
        both(name, on)
        both(name, away)
        both(name, ball_json((-0.0289, 0.0, R), vel=(1.0, 0.3, 0.0)))                   # no spin
        both(name, ball_json((-0.0289, 0.0, R), vel=(0.0, 0.0, 0.0), s=const.stationary))   # at rest
        both(name, ball_json((-0.0289, 0.0, R), vel=(1.0, 0.3, 0.4), w=(5.0, -4.0, 3.0), s=const.airborne))
        both(name, ball_json((-0.0289, 0.0, R), vel=(1.0, 0.3, -0.4), w=(5.0, -4.0, 3.0), s=const.airborne))
        both(name, ball_json((NAN, 0.0, R), vel=(1.0, 0.3, 0.0)))
        both(name, ball_json((-0.0289, 0.0, R), vel=(NAN, 0.3, 0.0)))
        both(name, ball_json((-0.0289, 0.0, R), vel=(1.0, 0.3, 0.0), w=(INF, 0.0, 0.0)))
        both(name, ball_json((-0.0289, 0.0, R), vel=(1e-9, 0.0, 0.0), w=(0.0, 0.0, 0.0)))
        both(name, ball_json((-0.0289, 0.0, R), vel=(1.0, 1e3, 0.0), w=(0.0, 0.0, 0.0)))   # grazing, huge slip
        both(name, ball_json((-0.0289, 0.0, R), vel=(5.0, 0.0, 0.0), w=(0.0, 50.0, 0.0)))   # sticking-ish
        for key, val in (("m", 0.0), ("R", 0.0), ("R", -R), ("e_c", 0.0), ("e_c", 1.0), ("e_c", 1.5), ("e_c", NAN),
                         ("f_c", 1e-9), ("f_c", 1e3), ("f_c", NAN), ("m", NAN), ("m", INF), ("R", NAN), ("R", INF),
                         ("e_c", -0.5)):
            both(name, ball_json((-0.0289, 0.0, R), vel=(1.0, 0.3, 0.0), w=(5.0, -4.0, 3.0), params={key: val}))
    # han: the cushion height against the ball radius (arcsin domain, 2D assumption)
    for h in (R, 2 * R, 2 * R + 1e-9, 3 * R, 0.0, 1e-3):
        for slot, cush in (("linear", lin(p1=(0, -1, h), p2=(0, 1, h))),
                           ("circular", circ(center=(0.0, 0.0, h)))):
            model(slot, "solve", "han_2005", cush, on)
    # stronge: omega_ratio
    for omega in (0.0, -0.0, 1.0, 1.0000001, 1.5, 1.9999999, 2.0, 3.0, 1e-200, 1e200, -1.7, NAN, INF):
        model("linear", "solve", "stronge_compliant_3d", lin(), on, omega_ratio=omega)
        model("circular", "solve", "stronge_compliant_2d", circ(), on, omega_ratio=omega)
    # unrealistic: restitution on and off
    for restitution in (False, True):
        model("linear", "solve", "unrealistic", lin(), on, restitution=restitution)
        model("circular", "solve", "unrealistic", circ(), away, restitution=restitution)
    # whole pipeline on a few of them
    for name in ("han_2005", "impulse_frictional_inelastic_3d", "stronge_compliant_2d", "unrealistic"):
        for slot, cush, x in (("linear", lin(), -0.0289 + 1e-5), ("circular", circ(), horiz - 1e-5)):
            model(slot, "resolve", name, cush, ball_json((x, 0.0, R), vel=(1.0, 0.3, 0.0) if slot == "linear" else (-1.0, 0.3, 0.0),
                                                         w=(5.0, -4.0, 3.0)))
    return out


def _arr(x):
    return np.array(x, dtype=np.float64)


def call(inp: dict):
    op = inp["op"]
    if op == "han2005":
        a = dict(inp["args"])
        a["rvw"] = _arr(a["rvw"])
        a["xy_normal"] = _arr(a["xy_normal"])
        a["h"] = np.float64(a["h"])      # the cushion height is an np.float64 (p1[2]) in the models
        return han.han2005(**a)
    if op == "han_get_ball_cushion_friction":
        a = dict(inp["args"])
        a["rvw"] = _arr(a["rvw"])
        return han_props.get_ball_cushion_friction(**a)
    if op == "z_normal":
        a = dict(inp["args"])
        a["v_i"] = _arr(a["v_i"])
        a["w_i"] = _arr(a["w_i"])
        return shs.resolve_sphere_half_space_collision_z_normal(**a)
    if op == "sphere":
        a = dict(inp["args"])
        a["normal"] = _arr(a["normal"])
        a["rvw"] = _arr(a["rvw"])
        return shs.resolve_sphere_half_space_collision(**a)
    if op == "model":
        slot = inp["slot"]
        mdl = build_model(slot, inp["model"])
        cushion = build_cushion(inp["cushion"])
        ball = build_ball(inp["ball"])
        if inp["call"] == "make_kiss":
            return out_ball(mdl.make_kiss(ball, cushion))
        if inp["call"] == "solve":
            return out_ball(mdl.solve(ball, cushion)[0])
        return out_ball(mdl.resolve(ball, cushion, inplace=True)[0])
    raise KeyError(op)


def write_stress(out: Path, name: str, rows: list[dict], note: str) -> None:
    meta = {"function": "make_kiss (linear, any model)", "note": note, "n_cases": len(rows), "n_errors": 0}
    c.write_table(out / SUB / f"{name}.json", meta, rows)
    c.say(f"  {SUB}/{name}: {len(rows)} cases")


def generate(out: Path) -> None:
    airborne, nonairborne = stress_cases()
    write_stress(out, "stress_airborne", airborne,
                 "test_airborne_stress: np.random.default_rng(42), 50 draws; in.pos_before is the ball "
                 "position built by ball_at; out is rvw[0] after make_kiss")
    write_stress(out, "stress_nonairborne", nonairborne,
                 "test_nonairborne_stress: np.random.default_rng(42), 50 draws; in.pos_before is the ball "
                 "position built by ball_on_table; out is rvw[0] after make_kiss")
    c.case_table(
        out, SUB, "edge_cases", "by op (see the module docstring)", cases(), call,
        note=("failure paths and degenerate geometry of the C15 cushion resolvers; in.op selects the "
              "function (han2005, han_get_ball_cushion_friction, z_normal, sphere, model)"),
    )


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
