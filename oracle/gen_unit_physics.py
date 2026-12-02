"""Unit tables for pooltool.physics (utils, evolve) -> fixtures/unit/physics/."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import common as c
import numpy as np

import pooltool.constants as const
import pooltool.physics.evolve as evolve
import pooltool.physics.utils as pu
from gen_unit_ptmath import vec3_list

SUB = "unit/physics"

PARAM_SETS = [
    # (R, m, u_s, u_sp, u_r, g): pool, snooker, billiard generic, then odd ones
    (0.028575, 0.170097, 0.2, 10 * 2 / 5 / 9 * 0.028575, 0.01, 9.81),
    (0.02619375, 0.140, 0.5, 10 * 2 / 5 / 9 * 0.02619375, 0.01, 9.81),
    (0.03075, 0.210, 0.2, 10 * 2 / 5 / 9 * 0.03075, 0.01, 9.81),
    (0.028575, 0.170097, 0.5, 0.01, 0.05, 1.62),
    (0.028575, 0.170097, 0.1, 0.002, 0.003, 9.81),
]


def tbl(out: Path, name: str, fn: str, cases: list[dict[str, Any]], call, note: str = "") -> None:
    c.case_table(out, SUB, name, fn, cases, call, note)


def random_state(rng: np.random.Generator, regime: str, R: float):
    return c.regime_rvw(rng, regime, R=R)


def generate(out: Path) -> None:
    rng = c.rng_for("physics")
    A = np.asarray

    # ---- surface velocity family
    vecs = vec3_list(rng, 80)
    sv_cases = []
    for k in range(240):
        v = rng.normal(size=3) * c.mixed_scale(rng, 1e-3, 5)
        w = rng.normal(size=3) * c.mixed_scale(rng, 1e-3, 100)
        d = rng.normal(size=3)
        d = d / np.linalg.norm(d)
        if k % 20 == 0:
            d = np.array([0.0, 0.0, -1.0])
        R = float(PARAM_SETS[k % len(PARAM_SETS)][0])
        sv_cases.append({"v": v, "w": w, "d": d, "R": R})
    tbl(out, "surface_velocity_vw", "physics.utils.surface_velocity_vw", sv_cases,
        lambda i: pu.surface_velocity_vw(A(i["v"]), A(i["w"]), A(i["d"]), i["R"]))
    tbl(out, "tangent_surface_velocity_vw", "physics.utils.tangent_surface_velocity_vw", sv_cases,
        lambda i: pu.tangent_surface_velocity_vw(A(i["v"]), A(i["w"]), A(i["d"]), i["R"]))
    rvw_cases = []
    for case in sv_cases:
        rvw = np.array([rng.uniform(0, 1, 3), case["v"], case["w"]])
        rvw_cases.append({"rvw": rvw, "d": case["d"], "R": case["R"]})
    tbl(out, "surface_velocity", "physics.utils.surface_velocity", rvw_cases,
        lambda i: pu.surface_velocity(A(i["rvw"]), A(i["d"]), i["R"]))
    tbl(out, "tangent_surface_velocity", "physics.utils.tangent_surface_velocity", rvw_cases,
        lambda i: pu.tangent_surface_velocity(A(i["rvw"]), A(i["d"]), i["R"]))
    rv_cases = [{"rvw": x["rvw"], "R": x["R"]} for x in rvw_cases]
    tbl(out, "rel_velocity", "physics.utils.rel_velocity", rv_cases,
        lambda i: pu.rel_velocity(A(i["rvw"]), i["R"]))

    # ---- states in all regimes
    def regime_cases(n_each: int) -> list[dict[str, Any]]:
        cases = []
        for pi, (R, m, u_s, u_sp, u_r, g) in enumerate(PARAM_SETS):
            for regime in c.ALL_REGIMES:
                for _ in range(n_each):
                    rvw, s = c.regime_rvw(rng, regime, R=R)
                    cases.append({"rvw": rvw, "s": s, "R": R, "m": m, "u_s": u_s, "u_sp": u_sp,
                                  "u_r": u_r, "g": g})
        return cases

    base = regime_cases(2)  # 5 params * 8 regimes * 2 = 80
    # states with zero velocity but nonzero rotation etc: edge cases
    edge = []
    R = 0.028575
    for rvw in (
        [[0.5, 0.5, R], [0, 0, 0], [0, 0, 0]],
        [[0.5, 0.5, R], [0, 0, 0], [0, 0, 5.0]],
        [[0.5, 0.5, R], [0, 0, 0], [1.0, 0, 0]],
        [[0.5, 0.5, R], [1.0, 0, 0], [0, -1.0 / R, 0]],
        [[0.5, 0.5, R], [1.0, 0, 0], [0, 0, 0]],
        [[0.5, 0.5, R], [0, 0, 1.0], [0, 0, 0]],
        [[0.5, 0.5, R], [0, 0, 0], [0, 0, 1e-15]],
        [[0.5, 0.5, R + 1e-12], [0, 0, 0], [0, 0, 0]],
        [[0.5, 0.5, R - 1e-12], [0, 0, 0], [0, 0, 0]],
        [[0.5, 0.5, -0.01], [0, 0, 0], [0, 0, 0]],
        [[0.5, 0.5, R], [1e-9, 0, 0], [0, 0, 0]],
        [[0.5, 0.5, R], [1e-9, 0, 0], [0, 1e-9 / R, 0]],
        [[0.5, 0.5, R], [0, 0, 0], [0, 0, -3.0]],
    ):
        edge.append({"rvw": np.array(rvw, dtype=np.float64), "s": 0, "R": R, "m": 0.170097,
                     "u_s": 0.2, "u_sp": 10 * 2 / 5 / 9 * R, "u_r": 0.01, "g": 9.81})

    allc = base + edge
    tbl(out, "get_u_vec", "physics.utils.get_u_vec",
        [{"rvw": x["rvw"], "R": x["R"], "phi": float(rng.uniform(0, 2 * np.pi)), "s": int(s)}
         for x in allc for s in (const.sliding, const.rolling)][:200],
        lambda i: pu.get_u_vec(A(i["rvw"]), i["R"], i["phi"], i["s"]))
    tbl(out, "on_table", "physics.utils.on_table", [{"rvw": x["rvw"], "R": x["R"]} for x in allc],
        lambda i: pu.on_table(A(i["rvw"]), i["R"]))
    tbl(out, "final_ball_motion_state", "physics.utils.final_ball_motion_state",
        [{"rvw": x["rvw"], "R": x["R"]} for x in allc],
        lambda i: pu.final_ball_motion_state(A(i["rvw"]), i["R"]),
        note="int motion state label; see pooltool/constants.py (0 stationary ... 6 off_table)")
    tbl(out, "get_airborne_time", "physics.utils.get_airborne_time",
        [{"rvw": x["rvw"], "R": x["R"], "g": x["g"]} for x in allc]
        + [{"rvw": x["rvw"], "R": x["R"], "g": 0.0} for x in allc[:10]],
        lambda i: pu.get_airborne_time(A(i["rvw"]), i["R"], i["g"]),
        note="g == 0 returns inf")
    tbl(out, "get_slide_time", "physics.utils.get_slide_time",
        [{"rvw": x["rvw"], "R": x["R"], "u_s": x["u_s"], "g": x["g"]} for x in allc]
        + [{"rvw": x["rvw"], "R": x["R"], "u_s": 0.0, "g": 9.81} for x in allc[:10]],
        lambda i: pu.get_slide_time(A(i["rvw"]), i["R"], i["u_s"], i["g"]))
    tbl(out, "get_roll_time", "physics.utils.get_roll_time",
        [{"rvw": x["rvw"], "u_r": x["u_r"], "g": x["g"]} for x in allc]
        + [{"rvw": x["rvw"], "u_r": 0.0, "g": 9.81} for x in allc[:10]],
        lambda i: pu.get_roll_time(A(i["rvw"]), i["u_r"], i["g"]))
    tbl(out, "get_spin_time", "physics.utils.get_spin_time",
        [{"rvw": x["rvw"], "R": x["R"], "u_sp": x["u_sp"], "g": x["g"]} for x in allc]
        + [{"rvw": x["rvw"], "R": x["R"], "u_sp": 0.0, "g": 9.81} for x in allc[:10]],
        lambda i: pu.get_spin_time(A(i["rvw"]), i["R"], i["u_sp"], i["g"]))
    tbl(out, "get_ball_energy", "physics.utils.get_ball_energy",
        [{"rvw": x["rvw"], "R": x["R"], "m": x["m"], "g": x["g"]} for x in allc],
        lambda i: pu.get_ball_energy(A(i["rvw"]), i["R"], i["m"], i["g"]))

    tip_cases = []
    for _ in range(150):
        tip_cases.append({"offset": rng.uniform(-1.2, 1.2, size=2),
                          "tip_radius": float(rng.uniform(0.003, 0.02)),
                          "ball_radius": float(rng.choice([0.028575, 0.02619375, 0.03075]))})
    tbl(out, "tip_contact_offset", "physics.utils.tip_contact_offset", [
        {"cue_center_offset": x["offset"], "tip_radius": x["tip_radius"], "ball_radius": x["ball_radius"]}
        for x in tip_cases],
        lambda i: pu.tip_contact_offset(A(i["cue_center_offset"]), i["tip_radius"], i["ball_radius"]))
    tbl(out, "tip_center_offset", "physics.utils.tip_center_offset", [
        {"tip_center_offset": x["offset"], "tip_radius": x["tip_radius"], "ball_radius": x["ball_radius"]}
        for x in tip_cases],
        lambda i: pu.tip_center_offset(A(i["tip_center_offset"]), i["tip_radius"], i["ball_radius"]))

    # ---- evolve_ball_motion
    ev_cases = []
    for x in allc:
        R, m, u_s, u_sp, u_r, g = x["R"], x["m"], x["u_s"], x["u_sp"], x["u_r"], x["g"]
        rvw = x["rvw"]
        s = x["s"]
        # times: zero, tiny, around each transition time, large
        t_slide = pu.get_slide_time(rvw, R, u_s, g)
        t_roll = pu.get_roll_time(rvw, u_r, g)
        t_spin = pu.get_spin_time(rvw, R, u_sp, g)
        t_air = pu.get_airborne_time(rvw, R, g)
        ts = [0.0, 1e-9, float(rng.uniform(0, 0.5)), float(rng.uniform(0.5, 3.0)), 50.0]
        for tt in (t_slide, t_roll, t_spin, t_air):
            if np.isfinite(tt) and tt > 0:
                ts += [tt * 0.5, tt, float(np.nextafter(tt, 0)), float(np.nextafter(tt, np.inf)), tt * 1.5]
        if s in (const.sliding,):
            ts += [t_slide + t_roll * 0.5, t_slide + t_roll + t_spin * 0.5]
        ts = ts[: 4 + int(rng.integers(0, 5))] + [ts[int(rng.integers(0, len(ts)))]]
        for t in ts:
            ev_cases.append({"state": s, "rvw": rvw, "R": R, "m": m, "u_s": u_s, "u_sp": u_sp,
                             "u_r": u_r, "g": g, "t": float(t)})
    # sliding balls in particular: extra random dense sample so every branch is hit
    for k in range(120):
        R, m, u_s, u_sp, u_r, g = PARAM_SETS[k % len(PARAM_SETS)]
        rvw, s = c.regime_rvw(rng, "sliding", R=R)
        tt = pu.get_slide_time(rvw, R, u_s, g)
        t = float(rng.choice([0.3, 0.9, 1.01, 1.5, 2.5, 4.0, 12.0])) * (tt if k % 2 else 1.0)
        ev_cases.append({"state": s, "rvw": rvw, "R": R, "m": m, "u_s": u_s, "u_sp": u_sp,
                         "u_r": u_r, "g": g, "t": float(t)})
    tbl(out, "evolve_ball_motion", "physics.evolve.evolve_ball_motion", ev_cases,
        lambda i: evolve.evolve_ball_motion(i["state"], A(i["rvw"]).copy(), i["R"], i["m"], i["u_s"],
                                            i["u_sp"], i["u_r"], i["g"], i["t"]),
        note="out = [rvw (3x3), new state label]. Input rvw is not modified by the function. "
             "A wrong 'state' for the kinematics is allowed (pooltool does not check).")
    for fname, kind in (("_evolve_slide_state", "slide"), ("_evolve_roll_state", "roll"),
                        ("_evolve_perpendicular_spin_state", "spin"), ("_evolve_airborne_state", "air")):
        cs = []
        for x in ev_cases:
            if kind == "slide":
                cs.append({k2: x[k2] for k2 in ("rvw", "R", "m", "u_s", "u_sp", "g", "t")})
            elif kind == "roll":
                cs.append({k2: x[k2] for k2 in ("rvw", "R", "u_r", "u_sp", "g", "t")})
            elif kind == "spin":
                cs.append({k2: x[k2] for k2 in ("rvw", "R", "u_sp", "g", "t")})
            else:
                cs.append({k2: x[k2] for k2 in ("rvw", "g", "t")})
        fn = getattr(evolve, fname)
        if kind == "slide":
            call = lambda i, fn=fn: fn(A(i["rvw"]).copy(), i["R"], i["m"], i["u_s"], i["u_sp"], i["g"], i["t"])
        elif kind == "roll":
            call = lambda i, fn=fn: fn(A(i["rvw"]).copy(), i["R"], i["u_r"], i["u_sp"], i["g"], i["t"])
        elif kind == "spin":
            call = lambda i, fn=fn: fn(A(i["rvw"]).copy(), i["R"], i["u_sp"], i["g"], i["t"])
        else:
            call = lambda i, fn=fn: fn(A(i["rvw"]).copy(), i["g"], i["t"])
        tbl(out, fname.lstrip("_"), f"physics.evolve.{fname}", cs, call,
            note="private helper; the function may mutate/return its input rvw (it is copied first). "
                 "Meaningful only for kinematics of its own regime; other inputs are still recorded.")
    sp = []
    for k in range(150):
        sp.append({"wz": float(rng.normal() * c.mixed_scale(rng, 1e-6, 100)), "R": 0.028575,
                   "u_sp": float(rng.choice([0.0, 0.00635, 0.002])), "g": 9.81,
                   "t": float(c.mixed_scale(rng, 1e-6, 20))})
    sp += [{"wz": 0.0, "R": 0.028575, "u_sp": 0.00635, "g": 9.81, "t": 1.0},
           {"wz": 1e-14, "R": 0.028575, "u_sp": 0.00635, "g": 9.81, "t": 1.0},
           {"wz": 1.0, "R": 0.028575, "u_sp": 0.00635, "g": 9.81, "t": 0.0}]
    tbl(out, "evolve_perpendicular_spin_component", "physics.evolve._evolve_perpendicular_spin_component", sp,
        lambda i: evolve._evolve_perpendicular_spin_component(i["wz"], i["R"], i["u_sp"], i["g"], i["t"]))
