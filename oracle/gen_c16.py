"""Reference data of work package C16 -> fixtures/c16/.

Failure paths and boundary cases of ``pooltool/physics/resolve/ball_cushion/mathavan_2010/model.py``
that the ordinary tables ``fixtures/unit/resolve/mathavan2010__*.json`` (random physically
plausible arguments) and ``ball_{linear,circular}_cushion__mathavan_2010__*.json`` do not reach:
division by zero in numba (``R``, ``M``, ``max_steps``), NaN and infinity, the ``math.cos`` /
``math.sin`` of an infinite angle in the plain-Python ``solve_paper``, a negative ``max_steps``
(the ``RuntimeError`` caps), the Python defaults ``max_steps=5000, delta_p=0.0001``, balls moving
away from the cushion or at rest, and ``solve_mathavan`` on a ball that sits on the axis of a
circular cushion (normal NaN).

    .\\oracle\\run.ps1 oracle\\gen_c16.py                 -> fixtures/c16/
    .\\oracle\\run.ps1 oracle\\gen_c16.py --out some\\dir  -> some\\dir/c16/

The module also exposes ``generate(out)`` like every generator of ``gen_all.py``.

``c16/edge_cases.json`` is one case table; a case is ``{"in": {"fn": <function name>, "args":
{<keyword arguments>}}, "out": ... | "error": ...}``. Arguments that a Python default supplies are
left out of ``args``. For ``fn == "solve_mathavan"`` the args are ``{"table": <TableName value>,
"kind": "linear" | "circular", "cushion": <segment id>, "ball": {id, state, params}, "max_steps",
"delta_p"}`` (both optional) and ``out`` is the ball after the call (``{id, state}``).
Non-finite floats are the strings ``"NaN"``, ``"Infinity"``, ``"-Infinity"``.
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path

import common as c  # noqa: F401  (isolation check first)
import numpy as np

import pooltool.constants as const
import pooltool.physics.resolve.ball_cushion.mathavan_2010.model as mav
from pooltool.game.datatypes import GameType
from pooltool.objects import Ball, BallParams
from pooltool.objects.ball.datatypes import BallState

SUB = "c16"
INF = float("inf")
NAN = float("nan")

M = 0.170097
R = 0.028575
H = 0.0371  # cushion height of the 7 ft table, a typical value (0.64 * 2 * R = 0.036576)
MU_S = 0.2
MU_W = 0.2
EE = 0.85


def ball_data(rvw, s=const.sliding, params=None):
    p = params or BallParams.default(GameType.EIGHTBALL)
    return {
        "id": "1",
        "state": {"rvw": np.asarray(rvw, dtype=np.float64), "s": int(s), "t": 0.5},
        "params": c.dump_params(p),
    }


def mk(d) -> Ball:
    import gen_unit_resolve as gur

    return gur.mk(d)


def cases() -> list[dict]:
    out: list[dict] = []

    def add(fn: str, **args) -> None:
        out.append({"fn": fn, "args": args})

    st, ct = mav.get_sin_and_cos_theta(H, R)
    slip = dict(vx=0.4, vy=1.5, omega_x=-20.0, omega_y=5.0, omega_z=3.0)
    upd = dict(M=M, mu_s=MU_S, mu_w=MU_W, sin_theta=st, cos_theta=ct)

    # ---- get_sin_and_cos_theta
    for h in (H, R, 2 * R, 3 * R, 0.0, -R, NAN, INF, -INF, 1.5 * R, 1e-300):
        add("get_sin_and_cos_theta", h=h, R=R)
    for r in (0.0, -0.0, NAN, INF, -R, 5e-324):
        add("get_sin_and_cos_theta", h=H, R=r)

    # ---- calculate_slip_speeds_and_angles: angle wrapping, signed zeros, non-finite values
    base = dict(R=R, sin_theta=st, cos_theta=ct)
    add("calculate_slip_speeds_and_angles", **base, vx=0.0, vy=0.0, omega_x=0.0, omega_y=0.0,
        omega_z=0.0)
    add("calculate_slip_speeds_and_angles", **base, vx=-0.0, vy=-0.0, omega_x=-0.0, omega_y=-0.0,
        omega_z=-0.0)
    add("calculate_slip_speeds_and_angles", **base, vx=-1.0, vy=0.0, omega_x=0.0, omega_y=0.0,
        omega_z=0.0)
    add("calculate_slip_speeds_and_angles", **base, vx=-1.0, vy=-0.0, omega_x=-0.0, omega_y=0.0,
        omega_z=0.0)
    add("calculate_slip_speeds_and_angles", **base, vx=1.0, vy=-5.0, omega_x=0.0, omega_y=0.0,
        omega_z=0.0)
    for bad in (NAN, INF, -INF):
        add("calculate_slip_speeds_and_angles", **base, **{**slip, "vx": bad})
        add("calculate_slip_speeds_and_angles", **base, **{**slip, "vy": bad})
        add("calculate_slip_speeds_and_angles", **base, **{**slip, "omega_z": bad})
    add("calculate_slip_speeds_and_angles", **base, vx=1e200, vy=1e200, omega_x=0.0,
        omega_y=0.0, omega_z=0.0)
    add("calculate_slip_speeds_and_angles", **base, **slip)

    # ---- update_velocity / update_angular_velocity: zero mass and radius
    ang = dict(slip_angle=1.0, slip_angle_prime=4.0, delta_p=0.001)
    for m in (0.0, -0.0, NAN, INF, -M, 5e-324):
        add("update_velocity", **{**upd, "M": m}, vx=0.4, vy=1.5, **ang)
        add("update_angular_velocity", M=m, R=R, mu_s=MU_S, mu_w=MU_W, sin_theta=st,
            cos_theta=ct, omega_x=-20.0, omega_y=5.0, omega_z=3.0, **ang)
    for r in (0.0, -0.0, NAN, INF, 5e-324):
        add("update_angular_velocity", M=M, R=r, mu_s=MU_S, mu_w=MU_W, sin_theta=st,
            cos_theta=ct, omega_x=-20.0, omega_y=5.0, omega_z=3.0, **ang)
    for a in (0.0, -0.0, NAN, INF, -INF, 2 * math.pi, 1e22):
        add("update_velocity", **upd, vx=0.4, vy=1.5, slip_angle=a, slip_angle_prime=a,
            delta_p=0.001)
        add("update_angular_velocity", M=M, R=R, mu_s=MU_S, mu_w=MU_W, sin_theta=st,
            cos_theta=ct, omega_x=-20.0, omega_y=5.0, omega_z=3.0, slip_angle=a,
            slip_angle_prime=a, delta_p=0.001)
    for dp in (0.0, -0.0, NAN, INF, -0.001):
        add("update_velocity", **upd, vx=0.4, vy=1.5, slip_angle=1.0, slip_angle_prime=4.0,
            delta_p=dp)

    # ---- calculate_work_done
    for vy in (0.0, -0.0, -1.5, NAN, INF, -INF, 1e200):
        add("calculate_work_done", vy=vy, cos_theta=ct, delta_p=0.001)
    for dp in (0.0, NAN, INF, -1e-3):
        add("calculate_work_done", vy=1.5, cos_theta=ct, delta_p=dp)
    add("calculate_work_done", vy=1.5, cos_theta=0.0, delta_p=0.001)

    # ---- compression_phase
    cp = dict(M=M, R=R, mu_s=MU_S, mu_w=MU_W, sin_theta=st, cos_theta=ct, vx=0.4, vy=1.5,
              omega_x=-20.0, omega_y=5.0, omega_z=3.0)
    add("compression_phase", **cp, max_steps=1000, delta_p=0.001)
    add("compression_phase", **cp)  # the Python defaults: max_steps=5000, delta_p=0.0001
    add("compression_phase", **cp, max_steps=5000)
    add("compression_phase", **cp, delta_p=0.005)
    for ms in (0, -1, -1000, 1, 2, 10, 100):
        add("compression_phase", **cp, max_steps=ms, delta_p=0.001)
    for dp in (0.0, -0.0, NAN, INF, -1.0, 1e-12, 1e-300):
        add("compression_phase", **cp, max_steps=1000, delta_p=dp)
    for vy in (0.0, -0.0, -1.0, NAN, INF, 1e-300, 5e-324, 20.0):
        add("compression_phase", **{**cp, "vy": vy}, max_steps=1000, delta_p=0.001)
    for vx in (NAN, INF):
        add("compression_phase", **{**cp, "vx": vx}, max_steps=1000, delta_p=0.001)
    for m in (0.0, -M, NAN):
        add("compression_phase", **{**cp, "M": m}, max_steps=1000, delta_p=0.001)
    for r in (0.0, NAN):
        add("compression_phase", **{**cp, "R": r}, max_steps=1000, delta_p=0.001)
    # the loop never terminates by itself: the step cap raises
    add("compression_phase", **{**cp, "cos_theta": 0.0, "sin_theta": 0.0}, max_steps=10,
        delta_p=1e-6)
    add("compression_phase", **{**cp, "cos_theta": -0.5}, max_steps=10, delta_p=1e-6)
    add("compression_phase", **{**cp, "mu_w": -50.0}, max_steps=10, delta_p=1e-6)
    # zero friction, grazing and head-on
    add("compression_phase", **{**cp, "mu_s": 0.0, "mu_w": 0.0, "vx": 0.0, "omega_x": 0.0,
                                "omega_y": 0.0, "omega_z": 0.0}, max_steps=1000, delta_p=0.001)
    add("compression_phase", **{**cp, "vx": 5.0, "vy": 0.01}, max_steps=1000, delta_p=0.001)

    # ---- restitution_phase
    rp = {**cp, "vy": -1.0}
    for tw in (0.0, -0.0, 0.2, 0.0001, 1e-12, -0.5, NAN, INF, 50.0):
        add("restitution_phase", **rp, target_work_rebound=tw, max_steps=1000, delta_p=0.001)
    add("restitution_phase", **rp, target_work_rebound=0.2)  # the Python defaults
    for ms in (0, -1, 1, 10, 100):
        add("restitution_phase", **rp, target_work_rebound=0.2, max_steps=ms, delta_p=0.001)
    for dp in (0.0, NAN, INF, 1e-12, -1.0):
        add("restitution_phase", **rp, target_work_rebound=0.2, max_steps=1000, delta_p=dp)
    for vy in (0.0, -0.0, NAN, 1.0, INF, -1e-300):
        add("restitution_phase", **{**cp, "vy": vy}, target_work_rebound=0.2, max_steps=1000,
            delta_p=0.001)
    for m in (0.0, NAN):
        add("restitution_phase", **{**rp, "M": m}, target_work_rebound=0.2, max_steps=1000,
            delta_p=0.001)
    for r in (0.0, NAN):
        add("restitution_phase", **{**rp, "R": r}, target_work_rebound=0.2, max_steps=1000,
            delta_p=0.001)
    add("restitution_phase", **{**rp, "cos_theta": 0.0}, target_work_rebound=0.2, max_steps=10,
        delta_p=1e-6)
    add("restitution_phase", **{**rp, "cos_theta": 0.0}, target_work_rebound=0.2,
        max_steps=1000, delta_p=0.001)
    # the work per step is tiny against the target: the step cap raises
    add("restitution_phase", **rp, target_work_rebound=1e6, max_steps=10, delta_p=1e-9)

    # ---- solve
    sv = dict(M=M, R=R, h=H, ee=EE, mu_s=MU_S, mu_w=MU_W, vx=0.4, vy=1.5, omega_x=-20.0,
              omega_y=5.0, omega_z=3.0)
    add("solve", **sv, max_steps=1000, delta_p=0.001)
    add("solve", **sv)  # the Python defaults
    for ee in (0.0, -0.0, 1.0, 1.5, -0.5, NAN, INF, 1e-200):
        add("solve", **{**sv, "ee": ee}, max_steps=1000, delta_p=0.001)
    for h in (R, 2 * R, 3 * R, 0.0, NAN, INF):
        add("solve", **{**sv, "h": h}, max_steps=1000, delta_p=0.001)
    for r in (0.0, NAN):
        add("solve", **{**sv, "R": r}, max_steps=1000, delta_p=0.001)
    for m in (0.0, NAN, -M):
        add("solve", **{**sv, "M": m}, max_steps=1000, delta_p=0.001)
    for ms in (0, -1, 1, 3):
        add("solve", **sv, max_steps=ms, delta_p=0.001)
    for vy in (0.0, -2.0, NAN, INF):
        add("solve", **{**sv, "vy": vy}, max_steps=1000, delta_p=0.001)
    for dp in (0.0, NAN, 1e-12):
        add("solve", **sv, max_steps=1000, delta_p=dp)

    # ---- solve_paper (plain Python: math.cos / math.sin raise on infinity)
    sp = dict(M=M, R=R, h=H, ee=EE, mu_s=MU_S, mu_w=MU_W, v0=2.0, alpha=0.7, omega0S=10.0,
              omega0T=-8.0)
    add("solve_paper", **sp, max_steps=1000, delta_p=0.001)
    add("solve_paper", **sp)  # the Python defaults
    for a in (0.0, -0.0, math.pi / 2, math.pi, -0.3, 2 * math.pi, NAN, INF, -INF, 1e22, 1e-300):
        add("solve_paper", **{**sp, "alpha": a}, max_steps=1000, delta_p=0.001)
    for v0 in (0.0, -2.0, NAN, INF):
        add("solve_paper", **{**sp, "v0": v0}, max_steps=1000, delta_p=0.001)
    for w in (0.0, NAN, INF):
        add("solve_paper", **{**sp, "omega0T": w}, max_steps=1000, delta_p=0.001)
        add("solve_paper", **{**sp, "omega0S": w}, max_steps=1000, delta_p=0.001)

    # ---- solve_mathavan on a linear and a circular cushion of the 7 ft table
    import pooltool.physics.resolve.ball_cushion.core  # noqa: F401  (import order)
    t7 = "7 Ft Showood"
    lin = c.table_by_name(c.TableName.SEVEN_FOOT_SHOWOOD).cushion_segments.linear
    cir = c.table_by_name(c.TableName.SEVEN_FOOT_SHOWOOD).cushion_segments.circular
    seg_l = lin["3"]  # x = w (right rail); look at its geometry through the oracle itself
    mid = 0.5 * (np.asarray(seg_l.p1) + np.asarray(seg_l.p2))
    # a ball just in front of the middle of the cushion, normal into the cushion
    table7 = c.table_by_name(c.TableName.SEVEN_FOOT_SHOWOOD)
    inside = np.array([0.5 * table7.w, 0.5 * table7.l, R])
    n = -np.asarray(seg_l.get_normal_xy(inside))
    pos = np.array([mid[0], mid[1], R]) - (R + seg_l.nose_radius) * n
    t = np.array([-n[1], n[0], 0.0])

    def lball(v, w, s=const.sliding, p=pos):
        return ball_data([p, v, w], s)

    def add_sm(kind, tab, cid, ball, **kw):
        add("solve_mathavan", table=tab, kind=kind, cushion=cid, ball=ball, **kw)

    base_v = 1.5 * n + 0.6 * t
    w0 = np.array([5.0, -20.0, 3.0])
    add_sm("linear", t7, "3", lball(base_v, w0), max_steps=1000, delta_p=0.001)
    add_sm("linear", t7, "3", lball(base_v, w0))  # defaults 5000 / 0.0001
    add_sm("linear", t7, "3", lball(-base_v, w0), max_steps=1000, delta_p=0.001)  # moving away
    add_sm("linear", t7, "3", lball(np.zeros(3), np.zeros(3), const.stationary),
           max_steps=1000, delta_p=0.001)
    add_sm("linear", t7, "3", lball(np.zeros(3), np.array([0.0, 0.0, 20.0]), const.spinning),
           max_steps=1000, delta_p=0.001)
    add_sm("linear", t7, "3", lball(1.5 * n, np.zeros(3)), max_steps=1000, delta_p=0.001)
    add_sm("linear", t7, "3", lball(5.0 * t + 1e-3 * n, w0), max_steps=1000, delta_p=0.001)
    add_sm("linear", t7, "3", lball(9.0 * n, 100.0 * w0, const.sliding), max_steps=300,
           delta_p=0.005)
    add_sm("linear", t7, "3", lball(base_v, w0), max_steps=0, delta_p=0.001)
    add_sm("linear", t7, "3", lball(base_v, w0), max_steps=-5, delta_p=0.001)
    add_sm("linear", t7, "3", lball(np.array([NAN, 0.0, 0.0]), w0), max_steps=1000,
           delta_p=0.001)
    add_sm("linear", t7, "3", lball(base_v, np.array([NAN, 0.0, 0.0])), max_steps=1000,
           delta_p=0.001)
    airborne = pos.copy()
    airborne[2] = R + 0.01
    add_sm("linear", t7, "3", lball(base_v, w0, const.airborne, airborne), max_steps=1000,
           delta_p=0.001)
    # a ball on the playing surface far from the cushion (the normal is still defined)
    far = pos.copy()
    far[0] -= 0.5
    add_sm("linear", t7, "3", lball(base_v, w0, const.sliding, far), max_steps=1000,
           delta_p=0.001)
    # parameters: e_c, f_c, u_s, m and R extremes
    # (BallParams validators reject f_c = 0, u_s = 0 and NaN m or R before the model runs)
    for field, val in (("e_c", 0.0), ("e_c", 1.0), ("e_c", 1.3), ("e_c", NAN), ("f_c", 1.0),
                       ("u_s", 1.0), ("f_c", 1e-9), ("u_s", 1e-9)):
        b = lball(base_v, w0)
        b["params"][field] = val
        add_sm("linear", t7, "3", b, max_steps=1000, delta_p=0.001)
    # zero mass and zero radius: ZeroDivisionError
    for field in ("m", "R"):
        b = lball(base_v, w0)
        b["params"][field] = 0.0
        add_sm("linear", t7, "3", b, max_steps=1000, delta_p=0.001)

    # circular cushions
    seg_c = cir["11t"]
    ctr = np.asarray(seg_c.center)
    mid_th = seg_c.arc_start + 0.5 * seg_c.arc_span
    radial = np.array([math.cos(mid_th), math.sin(mid_th), 0.0])
    # the ball on the table side of the nose circle (get_normal_xy points from the center)
    cpos = np.array([ctr[0], ctr[1], R]) + (seg_c.radius + R + seg_c.nose_radius) * radial
    cn = -radial
    ct_ = np.array([-cn[1], cn[0], 0.0])

    def cball(v, w, s=const.sliding, p=cpos):
        return ball_data([p, v, w], s)

    cv = 1.2 * cn + 0.8 * ct_
    add_sm("circular", t7, "11t", cball(cv, w0), max_steps=1000, delta_p=0.001)
    add_sm("circular", t7, "11t", cball(cv, w0))
    add_sm("circular", t7, "11t", cball(-cv, w0), max_steps=1000, delta_p=0.001)
    add_sm("circular", t7, "11t", cball(np.zeros(3), np.zeros(3), const.stationary),
           max_steps=1000, delta_p=0.001)
    # a ball on the axis of the circle: get_normal_xy divides 0 by 0 (NaN normal)
    axis = np.array([ctr[0], ctr[1], R])
    add_sm("circular", t7, "11t", cball(cv, w0, const.sliding, axis), max_steps=1000,
           delta_p=0.001)
    # a ball whose normal is exactly along an axis
    exact = np.array([ctr[0] + 1.0, ctr[1], R])
    add_sm("circular", t7, "11t", cball(np.array([-1.0, 0.0, 0.0]), np.zeros(3), const.sliding,
                                         exact), max_steps=1000, delta_p=0.001)
    add_sm("circular", t7, "11t", cball(np.array([0.0, -1.0, 0.0]), np.zeros(3), const.sliding,
                                         np.array([ctr[0], ctr[1] + 1.0, R])), max_steps=1000,
           delta_p=0.001)
    add_sm("circular", t7, "11t", cball(np.array([0.0, 1.0, 0.0]), np.zeros(3), const.sliding,
                                         np.array([ctr[0], ctr[1] - 1.0, R])), max_steps=1000,
           delta_p=0.001)
    add_sm("circular", t7, "11t", cball(np.array([1.0, 0.0, 0.0]), np.zeros(3), const.sliding,
                                         np.array([ctr[0] - 1.0, ctr[1], R])), max_steps=1000,
           delta_p=0.001)

    # linear cushions of the snooker and billiard tables (other heights and radii)
    for tname, kind in ((c.TableName.SNOOKER_GENERIC, "linear"),
                        (c.TableName.BILLIARD_WIP, "linear")):
        segs = c.table_by_name(tname).cushion_segments.linear
        seg0 = next(iter(segs.values()))
        m0 = 0.5 * (np.asarray(seg0.p1) + np.asarray(seg0.p2))
        probe = np.array([m0[0] + 0.05, m0[1] + 0.05, R])
        nn = -np.asarray(seg0.get_normal_xy(probe))
        p0 = np.array([m0[0], m0[1], R]) - (R + seg0.nose_radius) * nn
        tt = np.array([-nn[1], nn[0], 0.0])
        add_sm(kind, tname.value, seg0.id, ball_data([p0, 2.0 * nn + 0.5 * tt, w0], const.sliding),
               max_steps=1000, delta_p=0.001)
    return out


def call(inp: dict):
    fn = inp["fn"]
    args = dict(inp["args"])
    if fn != "solve_mathavan":
        return getattr(mav, fn)(**args)
    table = c.table_by_name(c.TableName(args.pop("table")))
    kind = args.pop("kind")
    segs = table.cushion_segments.linear if kind == "linear" else table.cushion_segments.circular
    seg = segs[args.pop("cushion")]
    ball = mk(args.pop("ball"))
    ball, _ = mav.solve_mathavan(ball, seg, **args)
    return {"id": ball.id, "state": c.dump_ball_state(ball)}


def generate(out: Path) -> None:
    c.case_table(
        out,
        SUB,
        "edge_cases",
        "pooltool.physics.resolve.ball_cushion.mathavan_2010.model (by name, see in.fn)",
        cases(),
        call,
        note=(
            "failure paths and boundary cases of mathavan_2010/model.py; in.fn is the function, "
            "in.args its keyword arguments (Python defaults left out); solve_mathavan: see the "
            "docstring of oracle/gen_c16.py"
        ),
    )


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
