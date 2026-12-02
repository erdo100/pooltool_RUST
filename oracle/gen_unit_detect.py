"""Unit tables for event detection -> fixtures/unit/detect/."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import common as c
import numpy as np

import pooltool as pt
import pooltool.constants as const
import pooltool.ptmath as ptmath
from pooltool.evolution.event_based.cache import CollisionCache, TransitionCache
from pooltool.evolution.event_based.detect import (
    EventDetector,
    get_next_ball_circular_cushion_event,
    get_next_ball_linear_cushion_event,
    get_next_ball_off_table_event,
    get_next_ball_pocket_event,
    get_next_ball_table_event,
    get_next_stick_ball_event,
)
from pooltool.evolution.event_based.detect import ball_ball as bb
from pooltool.evolution.event_based.detect import ball_cushion as bc
from pooltool.evolution.event_based.detect import ball_off_table as bo
from pooltool.evolution.event_based.detect import ball_pocket as bp
from pooltool.evolution.event_based.detect import ball_table as bt
from pooltool.evolution.event_based.detect import torus as tor
from pooltool.evolution.event_based.detect.ball_position_polynomial import ball_position_polynomial
from pooltool.evolution.event_based.detect.quartic_coefficients import (
    parabola_circle_distance_2d_quartic_coefficients,
    parabola_sphere_distance_quartic_coefficients,
)
from pooltool.game.datatypes import GameType
from pooltool.objects.table.collection import TableName
from pooltool.objects import Ball
from pooltool.objects.ball.datatypes import BallState

SUB = "unit/detect"
A = np.asarray


def tbl(out, name, fn, cases, call, note=""):
    return c.case_table(out, SUB, name, fn, cases, call, note)


def aimed_state(rng, target_xy, R, regime, spread=0.15, vmax=3.0, from_xy=None):
    """A ball at a random point aimed (with jitter) at a target point."""
    rvw, s = c.regime_rvw(rng, regime, R=R, vmax=vmax)
    if from_xy is not None:
        rvw[0, :2] = from_xy
    d = np.asarray(target_xy, dtype=float) - rvw[0, :2]
    ang = np.arctan2(d[1], d[0]) + rng.normal() * spread
    sp = float(rng.uniform(0.3, vmax))
    rvw[1, :2] = [np.cos(ang) * sp, np.sin(ang) * sp]
    if s == const.rolling:
        rvw[2, :2] = [-rvw[1, 1] / R, rvw[1, 0] / R]
    return rvw, s


def mu_for(s, params):
    return params.u_s if s == const.sliding else params.u_r


def system_case(system, t: float = 0.0) -> dict[str, Any]:
    return {"table": system.table.table_type.value, "t": t,
            "cue": c.to_data(system.cue), "balls": [c.dump_ball(b) for b in system.balls.values()]}


def generate(out: Path) -> None:
    rng = c.rng_for("detect")
    R = 0.028575
    pool_params = c.BallParams.default(GameType.EIGHTBALL)

    # ------------------------------------------------------------------ polynomial
    pol_cases = []
    for regime in c.ALL_REGIMES:
        for k in range(40):
            rvw, s = c.regime_rvw(rng, regime, R=R)
            pol_cases.append({"s": s, "rvw": rvw, "R": R, "u_r": 0.01, "u_s": 0.2, "g": 9.81})
    pol_cases.append({"s": 7, "rvw": np.zeros((3, 3)), "R": R, "u_r": 0.01, "u_s": 0.2, "g": 9.81})
    tbl(out, "ball_position_polynomial", "detect.ball_position_polynomial", pol_cases,
        lambda i: ball_position_polynomial(i["s"], A(i["rvw"]), i["R"], i["u_r"], i["u_s"], i["g"]),
        note="out: 3x3, rows = [position, velocity, half acceleration]; error = ValueError for unknown s")

    # ------------------------------------------------------------------ quartic coeffs
    qs_cases = [{"xyz": rng.normal(size=(3, 3)) * c.mixed_scale(rng, 1e-3, 10),
                 "distance": float(rng.uniform(0.01, 0.2))} for _ in range(200)]
    tbl(out, "parabola_sphere_distance_quartic_coefficients",
        "detect.parabola_sphere_distance_quartic_coefficients", qs_cases,
        lambda i: parabola_sphere_distance_quartic_coefficients(A(i["xyz"]), i["distance"]),
        note="xyz rows = axes, columns = (constant, linear, quadratic)")
    qc_cases = [{"xy": rng.normal(size=(2, 3)) * c.mixed_scale(rng, 1e-3, 10),
                 "center": rng.normal(size=2), "radius": float(rng.uniform(0.01, 0.2))}
                for _ in range(200)]
    tbl(out, "parabola_circle_distance_2d_quartic_coefficients",
        "detect.parabola_circle_distance_2d_quartic_coefficients", qc_cases,
        lambda i: parabola_circle_distance_2d_quartic_coefficients(A(i["xy"]), A(i["center"]), i["radius"]))

    # ------------------------------------------------------------------ approaching root
    ar_cases = []
    for k in range(250):
        p12 = rng.normal(size=(3, 3)) * np.array([[0.3], [1.0], [0.05]])
        if k % 4 == 0:
            p12 = p12[:, :2]
        roots_n = int(rng.integers(0, 5))
        roots = np.array([complex(rng.uniform(-1, 3), rng.normal() * 10 ** rng.uniform(-14, -2) * (k % 2))
                          for _ in range(roots_n)], dtype=np.complex128)
        ar_cases.append({"roots": roots, "p12": p12})
    tbl(out, "get_smallest_approaching_root", "detect.ball_ball.get_smallest_approaching_root", ar_cases,
        lambda i: bb.get_smallest_approaching_root(np.asarray(i["roots"], dtype=np.complex128).reshape(-1), A(i["p12"])),
        note="roots: list of [re, im]; p12: (3, n) with n in {2, 3}")

    # ------------------------------------------------------------------ ball-ball
    pair_cases2d = []
    pair_cases3d = []
    for k in range(320):
        r1, r2 = c.regime_rvw(rng, str(rng.choice(c.ON_TABLE_REGIMES)), R=R, x_range=(0.2, 0.5), y_range=(0.2, 0.6))
        reg2 = str(rng.choice(c.ON_TABLE_REGIMES))
        rvw2, s2 = c.regime_rvw(rng, reg2, R=R, x_range=(0.2, 0.5), y_range=(0.2, 0.6))
        rvw1, s1 = r1, r2
        # aim ball 1 at ball 2
        if s1 in (const.sliding, const.rolling) and k % 3:
            d = rvw2[0, :2] - rvw1[0, :2]
            ang = np.arctan2(d[1], d[0]) + rng.normal() * 0.05
            sp = np.linalg.norm(rvw1[1, :2])
            rvw1[1, :2] = [np.cos(ang) * sp, np.sin(ang) * sp]
            if s1 == const.rolling:
                rvw1[2, :2] = [-rvw1[1, 1] / R, rvw1[1, 0] / R]
        params = pool_params
        pair_cases2d.append({"rvw1": rvw1, "rvw2": rvw2, "s1": s1, "s2": s2,
                             "mu1": mu_for(s1, params), "mu2": mu_for(s2, params),
                             "m1": params.m, "m2": params.m, "g1": params.g, "g2": params.g, "R": R})
    tbl(out, "ball_ball_collision_time_2d", "detect.ball_ball.ball_ball_collision_time_2d", pair_cases2d,
        lambda i: bb.ball_ball_collision_time_2d(A(i["rvw1"]), A(i["rvw2"]), i["s1"], i["s2"], i["mu1"],
                                                 i["mu2"], i["m1"], i["m2"], i["g1"], i["g2"], i["R"]),
        note="mu is u_s when the ball slides, else u_r")
    regimes3d = c.ON_TABLE_REGIMES + ("airborne", "airborne_landing")
    for k in range(320):
        reg1 = str(rng.choice(regimes3d)); reg2 = str(rng.choice(regimes3d))
        rvw1, s1 = c.regime_rvw(rng, reg1, R=R, x_range=(0.2, 0.5), y_range=(0.2, 0.6))
        rvw2, s2 = c.regime_rvw(rng, reg2, R=R, x_range=(0.2, 0.5), y_range=(0.2, 0.6))
        if s1 in (const.sliding, const.rolling, const.airborne) and k % 3:
            d = rvw2[0, :2] - rvw1[0, :2]
            ang = np.arctan2(d[1], d[0]) + rng.normal() * 0.05
            sp = np.linalg.norm(rvw1[1, :2])
            rvw1[1, :2] = [np.cos(ang) * sp, np.sin(ang) * sp]
            if s1 == const.rolling:
                rvw1[2, :2] = [-rvw1[1, 1] / R, rvw1[1, 0] / R]
        pair_cases3d.append({"ball1": {"id": "1", "state": {"rvw": rvw1, "s": s1, "t": 0.0}, "params": c.dump_params(pool_params)},
                             "ball2": {"id": "2", "state": {"rvw": rvw2, "s": s2, "t": 0.0}, "params": c.dump_params(pool_params)}})

    def _mk(d):
        b = Ball.create(d["id"], **{k: v for k, v in d["params"].items() if k in ("m", "R", "u_s", "u_r", "u_sp_proportionality", "u_b", "e_b", "e_t", "e_c", "f_c", "g")})
        b.state = BallState(A(d["state"]["rvw"]).copy(), d["state"]["s"], d["state"]["t"])
        return b

    tbl(out, "ball_ball_collision_time", "detect.ball_ball.ball_ball_collision_time", pair_cases3d,
        lambda i: bb.ball_ball_collision_time(_mk(i["ball1"]), _mk(i["ball2"])),
        note="general (2D and 3D) detector; same inf convention. Ball input = {id, state, params}")

    # realistic (roots, p12) from the 3D ball pairs
    for pc in pair_cases3d:
        b1, b2 = _mk(pc["ball1"]), _mk(pc["ball2"])
        try:
            p1 = ball_position_polynomial(b1.state.s, b1.state.rvw, b1.params.R, b1.params.u_r, b1.params.u_s, b1.params.g)
            p2 = ball_position_polynomial(b2.state.s, b2.state.rvw, b2.params.R, b2.params.u_r, b2.params.u_s, b2.params.g)
            p12 = p1 - p2
            C = parabola_sphere_distance_quartic_coefficients(p12.T, b1.params.R + b2.params.R)
            if C[4] == 0.0:
                roots = ptmath.roots.quadratic.solve(C[2], C[1], C[0])
            else:
                roots = ptmath.roots.quartic.solve(C[4], C[3], C[2], C[1], C[0])
            ar_cases.append({"roots": roots, "p12": p12})
        except Exception:  # noqa: BLE001
            pass
    tbl(out, "get_smallest_approaching_root_realistic", "detect.ball_ball.get_smallest_approaching_root", ar_cases[250:],
        lambda i: bb.get_smallest_approaching_root(np.asarray(i["roots"], dtype=np.complex128).reshape(-1), A(i["p12"])),
        note="roots and p12 derived from real ball pairs (same ball inputs as ball_ball_collision_time)")

    # ------------------------------------------------------------------ cushions (linear)
    lin_cases = []
    lin3d_cases = []
    for tname in (c.TableName.SEVEN_FOOT_SHOWOOD, c.TableName.SNOOKER_GENERIC, c.TableName.BILLIARD_WIP):
        table = c.table_by_name(tname)
        params = c.BallParams.default(GameType.EIGHTBALL if tname == c.TableName.SEVEN_FOOT_SHOWOOD else (GameType.SNOOKER if tname == c.TableName.SNOOKER_GENERIC else GameType.THREECUSHION))
        Rb = params.R
        segs = list(table.cushion_segments.linear.values())
        for k in range(160):
            seg = segs[k % len(segs)]
            mid = (seg.p1[:2] + seg.p2[:2]) / 2
            tgt = mid + (seg.p2[:2] - seg.p1[:2]) * rng.uniform(-0.45, 0.45)
            regime = str(rng.choice(["sliding", "rolling", "sliding", "rolling", "stationary", "spinning"]))
            rvw, s = aimed_state(rng, tgt, Rb, regime, spread=0.12, vmax=4.0,
                                 from_xy=[rng.uniform(Rb, table.w - Rb), rng.uniform(Rb, table.l - Rb)])
            lin_cases.append({"table": tname.value, "cushion": seg.id, "rvw": rvw, "s": s,
                              "mu": mu_for(s, params), "m": params.m, "g": params.g, "R": Rb})
        for k in range(120):
            seg = segs[k % len(segs)]
            mid = (seg.p1[:2] + seg.p2[:2]) / 2
            tgt = mid + (seg.p2[:2] - seg.p1[:2]) * rng.uniform(-0.45, 0.45)
            regime = str(rng.choice(["sliding", "rolling", "sliding", "rolling", "airborne", "airborne_landing"]))
            rvw, s = aimed_state(rng, tgt, Rb, regime, spread=0.12, vmax=4.0,
                                 from_xy=[rng.uniform(Rb, table.w - Rb), rng.uniform(Rb, table.l - Rb)])
            lin3d_cases.append({"table": tname.value, "cushion": seg.id,
                                "ball": {"id": "1", "state": {"rvw": rvw, "s": s, "t": 0.0}, "params": c.dump_params(params)}})

    tables_cache = {n.value: c.table_by_name(n) for n in c.TableName}

    def _seg(i):
        return tables_cache[i["table"]].cushion_segments.linear[i["cushion"]]

    tbl(out, "ball_vertical_plane_collision_time", "detect.ball_cushion.ball_vertical_plane_collision_time", lin_cases,
        lambda i: bc.ball_vertical_plane_collision_time(
            A(i["rvw"]), i["s"], _seg(i).lx, _seg(i).ly, _seg(i).l0, _seg(i).p1, _seg(i).p2,
            _seg(i).direction, i["mu"], i["m"], i["g"], i["R"], _seg(i).nose_radius, _seg(i).height),
        note="table = TableName value (e.g. '7 Ft Showood'); cushion = linear segment id. The cushion's "
             "lx, ly, l0, p1, p2, direction, nose_radius, height are passed (see unit/objects/tables).")
    tbl(out, "ball_linear_cushion_segment_collision_time", "detect.ball_cushion.ball_linear_cushion_segment_collision_time",
        lin3d_cases, lambda i: bc.ball_linear_cushion_segment_collision_time(_mk(i["ball"]), _seg(i)),
        note="3D linear cushion detection (used when is_3d), ball = {id, state, params}")
    sel_cases = []
    for k in range(200):
        n = int(rng.integers(0, 5))
        roots = np.array([complex(rng.uniform(-0.5, 2), rng.normal() * 10 ** rng.uniform(-14, -2) * (k % 2))
                          for _ in range(n)], dtype=np.complex128)
        p = rng.normal(size=(3, 3)) * np.array([[0.3], [1.0], [0.05]])
        cc = rng.normal(size=3) * 0.3
        sel_cases.append({"roots": roots, "p": p, "c": cc, "cushion_length": float(rng.uniform(0.2, 2))})
    for lc in lin3d_cases:
        cush = tables_cache[lc["table"]].cushion_segments.linear[lc["cushion"]]
        b = _mk(lc["ball"])
        p = ball_position_polynomial(b.state.s, b.state.rvw, b.params.R, b.params.u_r, b.params.u_s, b.params.g)
        rot = ptmath.rotation_matrix_from_vector_to_vector(cush.unit_axis, np.array([0.0, 0.0, 1.0]))
        pr = ptmath.rotate_vectors(rot, p)
        co = ptmath.rotate_vector(rot, cush.p1)
        C = parabola_circle_distance_2d_quartic_coefficients(pr.T[0:2], co[0:2], cush.nose_radius + b.params.R)
        if C[4] == 0.0:
            roots = ptmath.roots.quadratic.solve(C[2], C[1], C[0])
        else:
            roots = ptmath.roots.quartic.solve(C[4], C[3], C[2], C[1], C[0])
        sel_cases.append({"roots": roots, "p": pr, "c": co, "cushion_length": float(ptmath.norm3d(cush.p2 - cush.p1))})
    tbl(out, "select_ball_linear_cushion_segment_collision_root",
        "detect.ball_cushion.select_ball_linear_cushion_segment_collision_root", sel_cases,
        lambda i: bc.select_ball_linear_cushion_segment_collision_root(
            np.asarray(i["roots"], dtype=np.complex128).reshape(-1), A(i["p"]), A(i["c"]), i["cushion_length"]))

    # ------------------------------------------------------------------ cushions (circular) and torus
    circ_cases2d = []
    circ_cases3d = []
    for tname in (c.TableName.SEVEN_FOOT_SHOWOOD, c.TableName.SNOOKER_GENERIC):
        table = c.table_by_name(tname)
        params = c.BallParams.default(GameType.EIGHTBALL if tname == c.TableName.SEVEN_FOOT_SHOWOOD else GameType.SNOOKER)
        Rb = params.R
        segs = list(table.cushion_segments.circular.values())
        for k in range(150):
            seg = segs[k % len(segs)]
            tgt = seg.center[:2] + rng.normal(size=2) * seg.radius * 1.5
            regime = str(rng.choice(["sliding", "rolling"]))
            rvw, s = aimed_state(rng, tgt, Rb, regime, spread=0.1, vmax=4.0,
                                 from_xy=seg.center[:2] + rng.normal(size=2) * 0.3)
            rvw[0, 2] = Rb
            circ_cases2d.append({"table": tname.value, "cushion": seg.id, "rvw": rvw, "s": s,
                                 "mu": mu_for(s, params), "m": params.m, "g": params.g, "R": Rb})
        for k in range(150):
            seg = segs[k % len(segs)]
            th = seg.arc_start + rng.uniform(0.0, seg.arc_span)
            ring = seg.center[:2] + seg.radius * np.array([np.cos(th), np.sin(th)])
            a = rng.uniform(0, 2 * np.pi)
            p0 = np.array([*(ring + rng.uniform(0.03, 0.25) * np.array([np.cos(a), np.sin(a)])),
                           Rb + abs(rng.normal()) * 0.01 + (0.05 if k % 4 == 0 else 0.0)])
            d = ring - p0[:2]
            ang = np.arctan2(d[1], d[0]) + rng.normal() * 0.04
            sp = rng.uniform(0.5, 3.0)
            v = np.array([np.cos(ang) * sp, np.sin(ang) * sp, rng.uniform(-0.5, 0.8)])
            rvw = np.array([p0, v, rng.uniform(-20, 20, size=3)])
            circ_cases3d.append({"table": tname.value, "cushion": seg.id, "rvw": rvw, "g": params.g,
                                 "R": Rb, "arc_start": seg.arc_start, "arc_span": seg.arc_span})

    def _cseg(i):
        return tables_cache[i["table"]].cushion_segments.circular[i["cushion"]]

    tbl(out, "ball_vertical_cylinder_collision_time", "detect.ball_cushion.ball_vertical_cylinder_collision_time",
        circ_cases2d,
        lambda i: bc.ball_vertical_cylinder_collision_time(
            A(i["rvw"]), i["s"], _cseg(i).a, _cseg(i).b, _cseg(i).radius, i["mu"], i["m"], i["g"], i["R"],
            _cseg(i).nose_radius, _cseg(i).height),
        note="circular cushion (pocket jaw) of the named table; a, b = center x, y")
    tbl(out, "parabola_torus_contact_time", "detect.torus.parabola_torus_contact_time", [
        {"p0": x["rvw"][0] - _cseg(x).center, "v": x["rvw"][1], "g": x["g"], "r": _cseg(x).radius,
         "D": x["R"] + _cseg(x).nose_radius, "arc_start": x["arc_start"], "arc_span": x["arc_span"],
         "table": x["table"], "cushion": x["cushion"], "rvw": x["rvw"]} for x in circ_cases3d],
        lambda i: tor.parabola_torus_contact_time(A(i["p0"]), A(i["v"]), i["g"], i["r"], i["D"], i["arc_start"], i["arc_span"]),
        note="p0 = ball position relative to the cushion center; r = nose circle radius; "
             "D = ball radius + nose radius")
    # raw torus helpers
    tw_cases = []
    for x in circ_cases3d[:250]:
        cs = _cseg(x)
        p0 = x["rvw"][0] - cs.center
        tw_cases.append({"X0": p0[0], "Y0": p0[1], "Z0": p0[2], "vx": x["rvw"][1, 0], "vy": x["rvw"][1, 1],
                         "vz": x["rvw"][1, 2], "g": x["g"], "r": cs.radius, "D": x["R"] + cs.nose_radius})
    tbl(out, "torus_contact_windows", "detect.torus.torus_contact_windows", tw_cases,
        lambda i: tor.torus_contact_windows(i["X0"], i["Y0"], i["Z0"], i["vx"], i["vy"], i["vz"], i["g"], i["r"], i["D"]),
        note="out = [n_windows, lo0, hi0, lo1, hi1]")
    tr_cases = []
    for x in tw_cases:
        tr_cases.append({**x, "t": float(rng.uniform(0, 1.5))})
    tbl(out, "torus_residual", "detect.torus.torus_residual", tr_cases,
        lambda i: tor.torus_residual(i["t"], i["X0"], i["Y0"], i["Z0"], i["vx"], i["vy"], i["vz"], i["g"], i["r"], i["D"]))
    ai_cases = []
    for x in circ_cases3d:
        cs = _cseg(x)
        p0 = x["rvw"][0] - cs.center
        ai_cases.append({"X0": p0[0], "Y0": p0[1], "vx": x["rvw"][1, 0], "vy": x["rvw"][1, 1],
                         "arc_start": cs.arc_start, "arc_span": cs.arc_span})
    for k in range(60):
        ai_cases.append({"X0": float(rng.normal() * 0.1), "Y0": float(rng.normal() * 0.1), "vx": float(rng.normal()),
                         "vy": float(rng.normal()), "arc_start": float(rng.uniform(-3, 3)),
                         "arc_span": float(rng.choice([2 * np.pi, rng.uniform(0.2, 6.0)]))})
    tbl(out, "arc_intervals", "detect.torus.arc_intervals", ai_cases,
        lambda i: tor.arc_intervals(i["X0"], i["Y0"], i["vx"], i["vy"], i["arc_start"], i["arc_span"]),
        note="out = [n_intervals, lo0, hi0, lo1, hi1]")

    # ------------------------------------------------------------------ pockets
    pk_cases = []
    pk3d_cases = []
    for tname, game in ((c.TableName.SEVEN_FOOT_SHOWOOD, GameType.EIGHTBALL), (c.TableName.SNOOKER_GENERIC, GameType.SNOOKER)):
        table = c.table_by_name(tname)
        params = c.BallParams.default(game)
        Rb = params.R
        pockets = list(table.pockets.values())
        for k in range(180):
            pk = pockets[k % len(pockets)]
            regime = str(rng.choice(["sliding", "rolling", "rolling", "spinning", "stationary"]))
            rvw, s = aimed_state(rng, pk.center[:2], Rb, regime, spread=0.08, vmax=4.0,
                                 from_xy=[rng.uniform(Rb, table.w - Rb), rng.uniform(Rb, table.l - Rb)])
            pk_cases.append({"table": tname.value, "pocket": pk.id, "rvw": rvw, "s": s,
                             "a": float(pk.a), "b": float(pk.b), "r": float(pk.radius),
                             "mu": mu_for(s, params), "m": params.m, "g": params.g, "R": Rb})
        for k in range(160):
            pk = pockets[k % len(pockets)]
            p0 = np.array([*(pk.center[:2] + rng.normal(size=2) * 0.2), Rb + abs(rng.normal()) * 0.05])
            d = pk.center[:2] + rng.normal(size=2) * 0.02 - p0[:2]
            ang = np.arctan2(d[1], d[0]) + rng.normal() * 0.1
            sp = rng.uniform(0.1, 3.5)
            v = np.array([np.cos(ang) * sp, np.sin(ang) * sp, rng.uniform(-2, 2.5)])
            rvw = np.array([p0, v, rng.uniform(-20, 20, size=3)])
            pk3d_cases.append({"rvw": rvw, "a": float(pk.a), "b": float(pk.b), "r": float(pk.radius),
                               "g": params.g, "R": Rb})
    tbl(out, "ball_pocket_collision_time", "detect.ball_pocket.ball_pocket_collision_time", pk_cases,
        lambda i: bp.ball_pocket_collision_time(A(i["rvw"]), i["s"], i["a"], i["b"], i["r"], i["mu"], i["m"], i["g"], i["R"]),
        note="includes airborne states via the airborne branch only when s == 5 (not generated here)")
    ab_cases = []
    for x in pk3d_cases:
        ab_cases.append({**x, "s": const.airborne, "mu": 0.2, "m": 0.170097})
    tbl(out, "ball_pocket_collision_time_if_airborne", "detect.ball_pocket.ball_pocket_collision_time_if_airborne",
        pk3d_cases,
        lambda i: bp.ball_pocket_collision_time_if_airborne(A(i["rvw"]), i["a"], i["b"], i["r"], i["g"], i["R"]))
    tbl(out, "ball_pocket_collision_time_airborne_dispatch", "detect.ball_pocket.ball_pocket_collision_time", ab_cases,
        lambda i: bp.ball_pocket_collision_time(A(i["rvw"]), i["s"], i["a"], i["b"], i["r"], i["mu"], i["m"], i["g"], i["R"]),
        note="same inputs as the _if_airborne table, with s = 5 through the dispatcher")

    # ------------------------------------------------------------------ table / off table
    bt_cases = []
    for k in range(240):
        regime = str(rng.choice(c.ALL_REGIMES))
        rvw, s = c.regime_rvw(rng, regime, R=R)
        bt_cases.append({"rvw": rvw, "s": s, "g": 9.81 if k % 5 else 1.62, "R": R})
    tbl(out, "ball_table_collision_time", "detect.ball_table.ball_table_collision_time", bt_cases,
        lambda i: bt.ball_table_collision_time(A(i["rvw"]), i["s"], i["g"], i["R"]))
    ot_cases = []
    for tname in (c.TableName.SEVEN_FOOT_SHOWOOD, c.TableName.SNOOKER_GENERIC, c.TableName.BILLIARD_WIP):
        table = c.table_by_name(tname)
        pa, pb, pr = bo.pocket_circles(table)
        for k in range(90):
            regime = str(rng.choice(["airborne", "airborne", "airborne_landing", "rolling", "sliding", "stationary"]))
            rvw, s = c.regime_rvw(rng, regime, R=R, vmax=5.0)
            rvw[0, 0] = rng.uniform(-0.05, table.w + 0.05)
            rvw[0, 1] = rng.uniform(-0.05, table.l + 0.05)
            if len(pa) and k % 2:
                j = int(rng.integers(0, len(pa)))
                tgt = np.array([pa[j], pb[j]]) + rng.normal(size=2) * 0.02
                d = tgt - rvw[0, :2]
                ang = np.arctan2(d[1], d[0]) + rng.normal() * 0.05
                sp = np.linalg.norm(rvw[1, :2]) or 1.0
                rvw[1, :2] = [np.cos(ang) * sp, np.sin(ang) * sp]
            xmin, xmax, ymin, ymax = bo.off_table_bounds(table)
            ot_cases.append({"table": tname.value, "rvw": rvw, "s": s, "x_min": xmin, "x_max": xmax,
                             "y_min": ymin, "y_max": ymax, "pocket_a": pa, "pocket_b": pb, "pocket_r": pr,
                             "R": R, "g": 9.81})
    tbl(out, "ball_off_table_time", "detect.ball_off_table.ball_off_table_time", ot_cases,
        lambda i: bo.ball_off_table_time(A(i["rvw"]), i["s"], i["x_min"], i["x_max"], i["y_min"], i["y_max"],
                                         np.asarray(i["pocket_a"], dtype=np.float64).reshape(-1),
                                         np.asarray(i["pocket_b"], dtype=np.float64).reshape(-1),
                                         np.asarray(i["pocket_r"], dtype=np.float64).reshape(-1), i["R"], i["g"]))
    tbl(out, "off_table_bounds", "detect.ball_off_table.off_table_bounds",
        [{"table": n.value} for n in c.TableName],
        lambda i: bo.off_table_bounds(tables_cache[i["table"]]),
        note="out = [x_min, x_max, y_min, y_max]")

    # ------------------------------------------------------------------ system-level
    funcs = {
        "get_next_ball_linear_cushion_event_2d": lambda s: get_next_ball_linear_cushion_event(s, CollisionCache.create(), is_3d=False),
        "get_next_ball_linear_cushion_event_3d": lambda s: get_next_ball_linear_cushion_event(s, CollisionCache.create(), is_3d=True),
        "get_next_ball_circular_cushion_event": lambda s: get_next_ball_circular_cushion_event(s, CollisionCache.create()),
        "get_next_ball_pocket_event": lambda s: get_next_ball_pocket_event(s, CollisionCache.create()),
        "get_next_ball_ball_event_2d": lambda s: bb.get_next_ball_ball_event(s, CollisionCache.create(), is_3d=False),
        "get_next_ball_ball_event_3d": lambda s: bb.get_next_ball_ball_event(s, CollisionCache.create(), is_3d=True),
        "get_next_ball_table_event": lambda s: get_next_ball_table_event(s, CollisionCache.create()),
        "get_next_ball_off_table_event": lambda s: get_next_ball_off_table_event(s, CollisionCache.create()),
        "get_next_stick_ball_event": lambda s: get_next_stick_ball_event(s, CollisionCache.create()),
    }
    tabs_games = [(c.TableName.SEVEN_FOOT_SHOWOOD, GameType.EIGHTBALL), (c.TableName.SNOOKER_GENERIC, GameType.SNOOKER),
                  (c.TableName.BILLIARD_WIP, GameType.THREECUSHION)]
    def sys_in(system, tname) -> dict[str, Any]:
        d = c.dump_system_input(system)
        d["table"] = {"name": tname.value, "table_type": d["table"]["table_type"]}
        return d

    for fname, f in funcs.items():
        is3d = fname.endswith("3d") or "table" in fname
        rows = []
        for k in range(90):
            tname, game = tabs_games[k % 3]
            if fname in ("get_next_ball_pocket_event", "get_next_ball_circular_cushion_event"):
                tname, game = tabs_games[k % 2]
            regimes = c.ON_TABLE_REGIMES + (("airborne", "airborne_landing") if is3d else ())
            if fname == "get_next_ball_off_table_event":
                regimes = ("airborne", "airborne", "airborne_landing", "rolling", "stationary")
            system = c.scene_system(rng, tname, int(rng.integers(2, 7)), regimes=regimes, game=game, vmax=4.0)
            if fname == "get_next_stick_ball_event":
                if k % 2 == 0:
                    for b in system.balls.values():
                        b.state = BallState(np.array([b.state.rvw[0], [0, 0, 0], [0, 0, 0]]), const.stationary, 0.0)
                system.cue.V0 = [0.0, 1.0, 2.5][k % 3]
                if k % 17 == 0:
                    system.balls["cue"].state.s = const.pocketed
                if k % 19 == 0:
                    system.t = 0.5
            elif k % 6 == 0:
                system.t = float(rng.uniform(0, 3))
            res = c.record(lambda s=system, f=f: c.dump_event_brief(f(s.copy())))
            rows.append({"in": {"system": sys_in(system, tname)}, **res})
        meta = {"function": f"detect.{fname}",
                "note": "in.system.table.name = TableName value; balls carry state and params; "
                        "out = {event_type, time, ids}; a fresh CollisionCache is used (time = system.t + dt)",
                "n_cases": len(rows), "n_errors": sum(1 for r in rows if "error" in r)}
        c.write_table(out / SUB / f"system_{fname}.json", meta, rows)
        c.say(f"  {SUB}/system_{fname}: {len(rows)} cases")

    # full detector
    rows = []
    for engine_3d in (False, True):
        for k in range(150):
            tname, game = tabs_games[k % 3]
            regimes = c.ON_TABLE_REGIMES + (("airborne", "airborne_landing") if engine_3d else ())
            system = c.scene_system(rng, tname, int(rng.integers(2, 8)), regimes=regimes, game=game, vmax=4.0)
            if k % 4 == 0:
                for b in system.balls.values():
                    b.state = BallState(np.array([b.state.rvw[0], [0, 0, 0], [0, 0, 0]]), const.stationary, 0.0)
                system.cue.V0 = 2.0
            elif k % 6 == 1:
                system.t = float(rng.uniform(0, 2))
            det = EventDetector(is_3d=engine_3d)
            res = c.record(lambda s=system, d=det: c.dump_event_brief(d.get_next_event(
                s.copy(), transition_cache=TransitionCache.create(s), collision_cache=CollisionCache.create())))
            rows.append({"in": {"is_3d": engine_3d, "system": sys_in(system, tname)}, **res})
    c.write_table(out / SUB / "event_detector_get_next_event.json",
                  {"function": "EventDetector.get_next_event",
                   "note": "fresh TransitionCache.create(system) and CollisionCache.create(); includes the "
                           "tie-break priority rules",
                   "n_cases": len(rows), "n_errors": sum(1 for r in rows if 'error' in r)}, rows)
    c.say(f"  {SUB}/event_detector_get_next_event: {len(rows)} cases")

    # transition cache: next transition per ball
    tc_cases = []
    for k in range(240):
        tname, game = tabs_games[k % 3]
        system = c.scene_system(rng, tname, 1, regimes=c.ON_TABLE_REGIMES + ("airborne",), game=game)
        b = system.balls["cue"]
        tc_cases.append({"ball": c.dump_ball(b)})

    def _next_transition(i):
        d = i["ball"]
        b = _mk(d)
        from pooltool.evolution.event_based.cache import _next_transition as nt
        return c.dump_event_brief(nt(b))

    tbl(out, "next_transition", "evolution.event_based.cache._next_transition", tc_cases, _next_transition,
        note="the transition event a lone ball would produce; time is the time to the transition (inf if none)")
    _cache_cases(out)


def _cache_cases(out: Path) -> None:
    """CollisionCache.invalidate, TransitionCache.update/get_next/create."""
    from pooltool.events import EventType as ET
    from pooltool.events.factory import (
        ball_ball_collision, ball_circular_cushion_collision, ball_linear_cushion_collision,
        ball_off_table_collision, ball_pocket_collision, ball_table_collision, null_event,
        rolling_spinning_transition, rolling_stationary_transition, sliding_rolling_transition,
        spinning_stationary_transition, stick_ball_collision)

    rng = c.rng_for("detect-cache")
    system = c.scene_system(rng, c.TableName.SEVEN_FOOT_SHOWOOD, 6, regimes=("stationary",))
    balls = list(system.balls)
    lin = list(system.table.cushion_segments.linear)
    circ = list(system.table.cushion_segments.circular)
    pockets = list(system.table.pockets)

    def full_cache() -> dict[str, list[list[Any]]]:
        times: dict[str, list[list[Any]]] = {}
        order = list(ET)
        rng.shuffle(order)
        for et in order:
            if et in (ET.NONE,) or et.is_transition():
                continue
            if rng.random() < 0.2:
                continue
            keys: list[list[Any]] = []
            if et == ET.BALL_BALL:
                keys = [[a, b] for i, a in enumerate(balls) for b in balls[i + 1:]]
            elif et == ET.BALL_LINEAR_CUSHION:
                keys = [[b, k] for b in balls for k in lin]
            elif et == ET.BALL_CIRCULAR_CUSHION:
                keys = [[b, k] for b in balls for k in circ]
            elif et == ET.BALL_POCKET:
                keys = [[b, k] for b in balls for k in pockets]
            elif et == ET.STICK_BALL:
                keys = [["cue_stick", "cue"]]
            else:
                keys = [[b] for b in balls]
            keep = [k + [float(rng.choice([np.inf, rng.uniform(0, 5)]))] for k in keys if rng.random() < 0.8]
            times[et.value] = keep
        return times

    def event_for(kind: ET, rng_: np.random.Generator):
        b = system.balls[str(rng_.choice(balls))]
        b2 = system.balls[str(rng_.choice([x for x in balls if x != b.id]))]
        if kind == ET.BALL_BALL:
            return ball_ball_collision(b, b2, 1.0)
        if kind == ET.BALL_LINEAR_CUSHION:
            return ball_linear_cushion_collision(b, system.table.cushion_segments.linear[str(rng_.choice(lin))], 1.0)
        if kind == ET.BALL_CIRCULAR_CUSHION:
            return ball_circular_cushion_collision(b, system.table.cushion_segments.circular[str(rng_.choice(circ))], 1.0)
        if kind == ET.BALL_POCKET:
            return ball_pocket_collision(b, system.table.pockets[str(rng_.choice(pockets))], 1.0)
        if kind == ET.STICK_BALL:
            return stick_ball_collision(system.cue, b, 1.0)
        if kind == ET.BALL_TABLE:
            return ball_table_collision(b, 1.0)
        if kind == ET.BALL_OFF_TABLE:
            return ball_off_table_collision(b, 1.0)
        if kind == ET.SPINNING_STATIONARY:
            return spinning_stationary_transition(b, 1.0)
        if kind == ET.ROLLING_STATIONARY:
            return rolling_stationary_transition(b, 1.0)
        if kind == ET.ROLLING_SPINNING:
            return rolling_spinning_transition(b, 1.0)
        if kind == ET.SLIDING_ROLLING:
            return sliding_rolling_transition(b, 1.0)
        return null_event(1.0)

    rows = []
    kinds = list(ET)
    for k in range(120):
        times_in = full_cache()
        kind = kinds[k % len(kinds)]
        ev = event_for(kind, rng)
        cache = CollisionCache(times={ET(et): {tuple(r[:-1]): r[-1] for r in rs} for et, rs in times_in.items()})
        res = c.record(lambda cache=cache, ev=ev: (cache.invalidate(ev), {
            "times": {et.value: [list(key) + [t] for key, t in d.items()] for et, d in cache.times.items()},
            "size": cache.size})[1])
        rows.append({"in": {"times": times_in, "event": {"event_type": kind.value, "ids": list(ev.ids)}}, **res})
    c.write_table(out / SUB / "collision_cache_invalidate.json",
                  {"function": "CollisionCache.invalidate",
                   "note": "in.times: event_type -> list of [id, ..., time] (insertion order); out.times has the same "
                           "form after the invalidation (event types whose dict became empty stay as empty lists); "
                           "the 'none' event raises KeyError",
                   "n_cases": len(rows), "n_errors": sum(1 for r in rows if 'error' in r)}, rows)
    c.say(f"  {SUB}/collision_cache_invalidate: {len(rows)} cases")

    # transition cache from simulated shots
    from gen_simulation import aim_random, small_scene

    rows = []
    for s in range(12):
        r2 = c.rng_for(f"detect-cache-sim-{s}")
        c.seed_globals(s)
        sysm, tname = small_scene(r2, GameType.EIGHTBALL, 5)
        aim_random(sysm, r2, 2.0, 6.0)
        shot = pt.simulate(sysm) if False else __import__("pooltool").simulate(sysm)
        for k in range(1, len(shot.events) - 2, 3):
            probe = shot.copy()
            for ball in probe.balls.values():
                ball.state = shot.balls[ball.id].history[k].copy()
            probe.t = shot.events[k].time
            tc = TransitionCache.create(probe)
            before = {bid: c.dump_event_brief(e) for bid, e in tc.transitions.items()}
            nxt = c.dump_event_brief(tc.get_next())
            ev = shot.events[k + 1]
            tc.update(ev)
            after = {bid: c.dump_event_brief(e) for bid, e in tc.transitions.items()}
            from gen_simulation import slim_event

            rows.append({"in": {"balls": [c.dump_ball(b) for b in probe.balls.values()],
                                "event": slim_event(ev)},
                         "out": {"before": before, "next_before": nxt, "after": after,
                                 "next_after": c.dump_event_brief(tc.get_next())}})
    c.write_table(out / SUB / "transition_cache.json",
                  {"function": "TransitionCache.create / get_next / update",
                   "note": "balls: the system state after event k (all balls with params); event: event k+1 "
                           "with agents' final states (as in the simulation fixtures); out: transitions per "
                           "ball before and after update(event), and get_next() each time",
                   "n_cases": len(rows), "n_errors": 0}, rows)
    c.say(f"  {SUB}/transition_cache: {len(rows)} cases")
