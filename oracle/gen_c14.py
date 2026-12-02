"""Reference data of work package C14 (ball-ball resolvers) -> fixtures/c14/.

Run it on its own (``.\\oracle\\run.ps1 oracle\\gen_c14.py [--out DIR]``); ``generate(out)`` has the
signature of the other generators, so that ``gen_all.py`` can list it as ``"c14": "gen_c14"``.

What ``unit/resolve/ball_ball__*``, ``frictional_inelastic_resolve_ball_ball*``,
``frictionless_elastic_resolve_ball_ball`` and ``mathavan_collide_balls`` already cover (random scenes for
every model, the private kernels) is not repeated. This generator adds what the upstream pytest files
``tests/physics/resolve/ball_ball/test_make_kiss.py`` need and the tables do not show:

* ``make_kiss_on_table_stress`` and ``make_kiss_airborne_stress``: the 100 random scenes of the two stress
  tests (``np.random.default_rng(42)``, drawn in the same order as the pytest), as inputs plus the
  ``make_kiss`` result of ``FrictionalInelastic3D``. Python's PCG64 stream is not ported; the Rust test
  replays the recorded scenes and checks the same assertions as the pytest.
* ``ball_ball_edge_cases__<model>``: hand-built scenes (co-located balls, identical velocities that trigger
  the "continually touching" fix, nothing moving, a ball directly above a resting ball, balls of different
  radius and mass, ...) for the four default models, in the layout of ``unit/resolve/ball_ball__*``
  (``make_kiss`` / ``solve`` / ``resolve``). ``FrictionalMathavan`` loops forever when the approach speed is
  exactly zero (quirk Q-Y10), so for those scenes its ``solve`` and ``resolve`` are left out
  (``"solve": {"skipped": "..."}``).
"""

from __future__ import annotations

import argparse
from pathlib import Path
from typing import Any

import common as c  # noqa: F401  (isolation check first)
import numpy as np
from gen_unit_resolve import ball_in, case_out, dump_model, mk

import pooltool.constants as const
import pooltool.physics as ph
from pooltool.objects import Ball, BallParams
from pooltool.physics.resolve.ball_ball.frictional_inelastic import FrictionalInelastic3D

SUB = "c14"
R = BallParams.default().R
MODEL = FrictionalInelastic3D()

SKIP_MATHAVAN = "FrictionalMathavan never returns when the approach speed is 0 (Q-Y10)"


def _write(out: Path, name: str, meta: dict[str, Any], cases: list[dict[str, Any]]) -> None:
    meta = dict(meta)
    meta["n_cases"] = len(cases)
    c.write_table(out / SUB / f"{name}.json", meta, cases)
    c.say(f"  {SUB}/{name}: {len(cases)} cases")


def _scene_ball(pos, vel, s) -> dict[str, Any]:
    """A ball of the stress tests: ``Ball("cue")`` with ``rvw[0]``, ``rvw[1]`` and ``s`` set."""
    rvw = np.zeros((3, 3), dtype=np.float64)
    rvw[0] = pos
    rvw[1] = vel
    d = ball_in("x", rvw, s, BallParams())
    d["state"]["t"] = 0.0
    return d


def _make_ball(pos, vel=(0.0, 0.0, 0.0), s=const.stationary) -> Ball:
    ball = Ball("cue")
    ball.state.rvw[0] = pos
    ball.state.rvw[1] = vel
    ball.state.s = s
    return ball


def _ball_offset_from(other: Ball, direction, penetrance: float, vel=(0.0, 0.0, 0.0), s=const.sliding) -> Ball:
    unit = np.array(direction, dtype=np.float64)
    unit /= np.linalg.norm(unit)
    pos = other.state.rvw[0] + (2 * R - penetrance) * unit
    return _make_ball((float(pos[0]), float(pos[1]), float(pos[2])), vel, s)


def _kiss_case(cb: Ball, ob: Ball) -> dict[str, Any]:
    inp = {"ball1": _scene_ball(cb.state.rvw[0], cb.state.rvw[1], cb.state.s),
           "ball2": _scene_ball(ob.state.rvw[0], ob.state.rvw[1], ob.state.s)}
    inp["ball1"]["id"], inp["ball2"]["id"] = "cb", "ob"
    row = {"in": c.to_data(inp)}
    row["make_kiss"] = case_out(lambda: MODEL.make_kiss(mk(inp["ball1"]), mk(inp["ball2"])))
    return row


def gen_on_table_stress(out: Path) -> None:
    """``test_on_table_stress`` of test_make_kiss.py, scene by scene."""
    rng = np.random.default_rng(42)
    states = (const.sliding, const.rolling, const.stationary)
    rows = []
    for _ in range(100):
        penetrance = float(rng.uniform(-0.01, 0.005))
        angle = float(rng.uniform(0, 2 * np.pi))
        direction = (float(np.cos(angle)), float(np.sin(angle)), 0.0)
        s1, s2 = states[int(rng.integers(0, 3))], states[int(rng.integers(0, 3))]
        v1 = rng.standard_normal(2) * (s1 != const.stationary)
        v2 = rng.standard_normal(2) * (s2 != const.stationary)

        ob = _make_ball((0.0, 0.0, R), (float(v2[0]), float(v2[1]), 0.0), s2)
        cb = _ball_offset_from(ob, direction, penetrance, (float(v1[0]), float(v1[1]), 0.0), s1)
        rows.append(_kiss_case(cb, ob))
    _write(out, "make_kiss_on_table_stress",
           {"note": "test_on_table_stress: ball1 = cb, ball2 = ob (Ball('cue') defaults); make_kiss of "
                    "FrictionalInelastic3D()", "R": R, "min_dist": const.MIN_DIST}, rows)


def gen_airborne_stress(out: Path) -> None:
    """``test_airborne_stress`` of test_make_kiss.py, scene by scene (scenes the pytest skips are left out)."""
    rng = np.random.default_rng(42)
    rows = []
    skipped = 0
    for _ in range(100):
        penetrance = float(rng.uniform(-0.01, 0.005))
        other_airborne = bool(rng.integers(0, 2))
        z2 = R + float(rng.uniform(0.0, 0.5 * R)) if other_airborne else R
        v2 = rng.standard_normal(3) if other_airborne else np.zeros(3)
        ob = _make_ball(
            (0.0, 0.0, z2),
            (float(v2[0]), float(v2[1]), float(v2[2])),
            const.airborne if other_airborne else const.stationary,
        )

        elevation = float(rng.uniform(-np.pi / 6, np.pi / 3))
        azimuth = float(rng.uniform(0, 2 * np.pi))
        direction = (
            float(np.cos(elevation) * np.cos(azimuth)),
            float(np.cos(elevation) * np.sin(azimuth)),
            float(np.sin(elevation)),
        )
        v1 = rng.standard_normal(3) * float(rng.uniform(0.1, 2.0))
        cb = _ball_offset_from(
            ob, direction, penetrance, (float(v1[0]), float(v1[1]), float(v1[2])), const.airborne
        )
        if cb.state.rvw[0, 2] < R:
            skipped += 1
            continue
        rows.append(_kiss_case(cb, ob))
    _write(out, "make_kiss_airborne_stress",
           {"note": "test_airborne_stress: ball1 = cb (airborne), ball2 = ob (resting or airborne); scenes with "
                    "cb below the table are left out as in the pytest; make_kiss of FrictionalInelastic3D()",
            "R": R, "min_dist": const.MIN_DIST, "skipped": skipped}, rows)


# ------------------------------------------------------------------------------ edge cases


def _edge_scenes() -> list[dict[str, Any]]:
    P = BallParams()
    snooker = BallParams(m=0.21, R=0.03075)
    light = BallParams(m=0.1, e_b=0.8, u_b=0.1)
    x = 0.5
    scenes: list[dict[str, Any]] = []

    def add(name, p1, v1, w1, s1, p2, v2, w2, s2, par1=P, par2=P, mathavan=True):
        rvw1 = np.array([p1, v1, w1], dtype=np.float64)
        rvw2 = np.array([p2, v2, w2], dtype=np.float64)
        scenes.append({"name": name, "mathavan": mathavan,
                       "ball1": ball_in("1", rvw1, s1, par1), "ball2": ball_in("2", rvw2, s2, par2)})

    z = (0.0, 0.0, 0.0)
    T = 2 * R
    add("head_on", (x, x, R), (1.0, 0, 0), z, const.sliding, (x + T, x, R), z, z, const.stationary)
    add("head_on_gap_1e-6", (x, x, R), (1.0, 0, 0), z, const.sliding, (x + T + 1e-6, x, R), z, z, const.stationary)
    add("head_on_z_spin", (x, x, R), (1.0, 0, 0), (0, 0, 10.0), const.sliding, (x + T, x, R), z, z, const.stationary)
    add("translating_head_on", (x, x, R), (1.0, 1.0, 0), z, const.sliding, (x + T, x, R), (0, 1.0, 0), z, const.sliding)
    add("rolling_cut", (x, x, R), (2.0, 0.5, 0), (-0.5 / R, 2.0 / R, 0), const.rolling,
        (x + T * 0.9, x + T * 0.4359, R), z, z, const.stationary)
    add("spinning_target", (x, x, R), (1.5, 0, 0), z, const.sliding, (x + T, x, R), z, (0, 0, 25.0), const.spinning)
    add("nearly_equal_velocity", (x, x, R), (1.0, 0, 0), z, const.sliding, (x + T, x, R), (1.0 - 1e-4, 0, 0), z, const.sliding)
    add("equal_velocity_continually_touching", (x, x, R), (1.0, 0, 0), z, const.sliding,
        (x + T, x, R), (1.0, 0, 0), z, const.sliding, mathavan=False)
    add("both_stationary_overlapping", (x, x, R), z, z, const.stationary, (x + T - 1e-7, x, R), z, z,
        const.stationary, mathavan=False)
    add("colocated", (x, x, R), (1.0, 0.2, 0), z, const.sliding, (x, x, R), z, z, const.stationary, mathavan=False)
    add("midair_no_relative_velocity", (0.5, 0.5, R + 0.3), z, z, const.airborne,
        (0.51, 0.5, R + 0.3 + float(np.sqrt((2 * R) ** 2 - 0.01**2))), z, z, const.airborne, mathavan=False)
    add("airborne_descending_onto_resting", (x - T / np.sqrt(2) - 1e-7, x, R + T / np.sqrt(2)), (2.0, 0, -2.0),
        z, const.airborne, (x, x, R), z, z, const.stationary)
    add("airborne_directly_above_resting", (x, x, R + T + 2e-5), (0, 0, -1.0), z, const.airborne,
        (x, x, R), z, z, const.stationary)
    add("launching_below_table", (x - T - 1e-7, x, R), (1.0, 0, 0.5), z, const.airborne, (x, x, R), z, z, const.stationary)
    add("grazing_separated", (x - T - 3e-6, x, R), (0.001, 1.0, 0), z, const.sliding, (x, x, R), z, z, const.stationary)
    add("tiny_overlap_moving_apart", (x, x, R), (-1.0, 0, 0), z, const.sliding, (x + T - 1e-7, x, R), (1.0, 0, 0), z,
        const.sliding)
    add("different_radius_and_mass", (x, x, R), (1.2, 0.3, 0), (0, 0, 5.0), const.sliding,
        (x + R + 0.03075 + 1e-6, x + 0.001, 0.03075), z, z, const.stationary, par2=snooker)
    add("different_u_b_e_b", (x, x, R), (1.0, 0, 0), (0, 3.0, 8.0), const.sliding, (x + T, x, R), z, z,
        const.stationary, par1=P, par2=light)
    add("fast_hit", (x, x, R), (12.0, 0.2, 0), (0, -5.0, 0), const.sliding, (x + T, x, R), z, z, const.stationary)
    add("pocketed_target_ignored_state", (x, x, R), (1.0, 0, 0), z, const.sliding, (x + T, x, R), z, z, const.pocketed)
    return scenes


def gen_edge_cases(out: Path) -> None:
    scenes = _edge_scenes()
    models = [("frictionless_elastic", ph.ball_ball_models), ("frictional_mathavan", ph.ball_ball_models),
              ("frictional_inelastic_2d", ph.ball_ball_models), ("frictional_inelastic_3d", ph.ball_ball_models)]
    for model_name, registry in models:
        model = {m.value: cls for m, cls in registry.items()}[model_name]()
        rows = []
        for sc in scenes:
            inp = {"ball1": sc["ball1"], "ball2": sc["ball2"]}
            row = {"name": sc["name"], "in": c.to_data(inp)}
            row["make_kiss"] = case_out(lambda: model.make_kiss(mk(inp["ball1"]), mk(inp["ball2"])))
            if model_name == "frictional_mathavan" and not sc["mathavan"]:
                row["solve"] = {"skipped": SKIP_MATHAVAN}
                row["resolve"] = {"skipped": SKIP_MATHAVAN}
            else:
                row["solve"] = case_out(lambda: model.solve(mk(inp["ball1"]), mk(inp["ball2"])))
                row["resolve"] = case_out(lambda: model.resolve(mk(inp["ball1"]), mk(inp["ball2"]), inplace=False))
            rows.append(row)
        _write(out, f"ball_ball_edge_cases__{model_name}",
               {"slot": "ball_ball", "model": dump_model(model),
                "note": "in: two balls {id,state,params}; name = the scene. make_kiss/solve/resolve outputs are "
                        "[ball1, ball2] {id,state}; solve runs on the raw input (no make_kiss first); resolve = "
                        "kiss + solve + continually-touching fix; error = exception class name; skipped = not "
                        "run (see the module docstring)."}, rows)


def generate(out: Path) -> None:
    gen_on_table_stress(out)
    gen_airborne_stress(out)
    gen_edge_cases(out)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
