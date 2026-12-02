"""Reference data of work package G04 (scene numerics) -> fixtures/g04/.

Three tables, all produced by the upstream code at the pinned commit:

* ``g04/as_quaternion_histories.json`` (case table, Unit): ``pooltool.ani.utils.as_quaternion``
  on 50 continuized ball histories. Each history is ``history_cts`` of a ball after
  ``continuize(shot, dt)`` on a short simulated shot (eight ball, three cushion,
  snooker; 3D engine for some shots). ``in = {"w": (N,3), "t": (N,)}`` is the angular
  velocity of each state and its time, exactly as ``as_quaternion`` receives them from
  ``BallRender``; ``out`` is the kernel's result.
* ``g04/as_quaternion_upstream_reference.json`` (case table, Unit input, GuiF32 output):
  the 400-sample trajectory of ``tests/ani/test_utils.py`` (numpy ``default_rng(7)``) with
  the Panda3D ``Quat`` reference implementation of that test file, copied here
  unchanged. ``out`` is the Panda reference (single precision Quat products).
* ``g04/vector_helpers.json`` (case table): ``get_quat_from_vector``, ``normalize`` and
  ``multiply_cw`` of ``pooltool.ani.utils``, computed by Panda3D's single-precision
  ``Quat``/``LVector3``. ``in = {"fn": ..., ...}``; ``out`` is a list of floats.

    .\\oracle\\run.ps1 oracle\\gen_g04.py                 -> fixtures/g04/
    .\\oracle\\run.ps1 oracle\\gen_g04.py --out some\\dir  -> some\\dir/g04/
"""

from __future__ import annotations

from pathlib import Path

import common as c
import numpy as np

import pooltool as pt
from gen_simulation import aim_random, small_scene
from pooltool.ani import utils as autils
from pooltool.evolution import continuize
from pooltool.evolution.engine import SimulationEngine
from pooltool.game.datatypes import GameType
from pooltool.physics.resolve.resolver import default_resolver_3d
from panda3d.core import Quat, Vec4

SUB = "g04"
N_HISTORIES = 50


def _reference_as_quaternion(w: np.ndarray, t: np.ndarray) -> np.ndarray:
    """The original implementation of ``as_quaternion``, from tests/ani/test_utils.py"""
    w_norm = np.linalg.norm(w, axis=1)
    w_unit = np.divide(
        w, w_norm[:, None], out=np.zeros_like(w), where=w_norm[:, None] != 0
    )

    theta = w_norm[1:] * np.diff(t)
    dQ = np.hstack(
        [np.cos(theta / 2)[:, None], w_unit[1:] * np.sin(theta / 2)[:, None]]
    )
    dQ = np.vstack([np.array([1.0, 0.0, 0.0, 0.0]), dQ])

    dquats = []
    for row in dQ:
        quat = Quat(Vec4(*row))
        quat.normalize()
        dquats.append(quat)

    quats = [dquats[0]]
    for i in range(1, len(dquats)):
        quats.append(quats[i - 1] * dquats[i])

    return np.array([list(quat) for quat in quats])


def histories(out: Path) -> None:
    """50 continuized histories from short shots (three games, some 3D)"""
    games = [GameType.EIGHTBALL, GameType.THREECUSHION, GameType.SNOOKER]
    cases: list[dict] = []
    shot_index = 0
    while len(cases) < N_HISTORIES:
        name = f"g04/shot{shot_index}"
        rng = c.rng_for(name)
        c.seed_globals(c.seed_for(name))
        game = games[shot_index % len(games)]
        is_3d = shot_index % 4 == 3
        system, _ = small_scene(rng, game, 4)
        engine = SimulationEngine(is_3d=True, resolver=default_resolver_3d()) if is_3d else SimulationEngine()
        theta = float(rng.uniform(15, 40)) if is_3d else 0.0
        aim_random(system, rng, 2.5, 6.0, theta=theta)
        shot = pt.simulate(system, engine=engine)
        dt = [0.01, 0.0333333333333333, 0.05][shot_index % 3]
        cont = continuize(shot, dt=dt)
        for bid in sorted(cont.balls):
            if len(cases) >= N_HISTORIES:
                break
            rvws, _ss, ts = cont.balls[bid].history_cts.vectorize()
            w = np.ascontiguousarray(rvws[:, 2, :], dtype=np.float64)
            t = np.ascontiguousarray(ts, dtype=np.float64)
            cases.append({
                "in": {"w": w, "t": t},
                "shot": name,
                "ball": bid,
                "dt": dt,
                "game": game.value,
                "is_3d": is_3d,
            })
        shot_index += 1

    # the call only sees "in"; the provenance fields travel as "meta" of each case below
    rows = c.case_table(
        out,
        SUB,
        "as_quaternion_histories",
        "pooltool.ani.utils.as_quaternion",
        [{"w": k["in"]["w"], "t": k["in"]["t"]} for k in cases],
        lambda d: autils.as_quaternion(d["w"], d["t"]),
        note=(
            "continuized histories (history_cts of continuize(shot, dt)) of 4-ball shots; "
            "in = angular velocity per state and the state time; out = kernel result"
        ),
        echo=True,
    )
    # provenance kept in a sidecar so the case file stays in the Unit layout
    prov = [
        {"shot": k["shot"], "ball": k["ball"], "dt": k["dt"], "game": k["game"], "is_3d": k["is_3d"]}
        for k in cases
    ]
    c.write_json(out / SUB / "as_quaternion_histories_provenance.json", prov)
    assert len(rows) == N_HISTORIES


def upstream_reference(out: Path) -> None:
    """The trajectory of tests/ani/test_utils.py and its Panda3D reference"""
    rng = np.random.default_rng(7)
    num = 400
    w = rng.normal(scale=30.0, size=(num, 3))
    w[100:150] = 0.0
    t = np.concatenate([[0.0], np.cumsum(rng.uniform(0.005, 0.02, size=num - 1))])

    kernel = autils.as_quaternion(w, t)
    reference = _reference_as_quaternion(w, t)
    meta = {
        "function": "tests/ani/test_utils.py::_reference_as_quaternion",
        "note": (
            "rng default_rng(7), 400 samples, w[100:150] = 0; out = the Panda3D Quat "
            "reference (single precision). The kernel's own output is in the case "
            "as_quaternion_histories and is compared with abs 1e-5 (the upstream test's tolerance)."
        ),
        "n_cases": 1,
        "n_errors": 0,
    }
    row = {
        "in": {"w": w, "t": t},
        "out": reference,
        "kernel": kernel,
    }
    c.write_table(out / SUB / "as_quaternion_upstream_reference.json", meta, [c.to_data(row)])


def vector_helpers(out: Path) -> None:
    rng = np.random.default_rng(c.seed_for("g04/vectors"))
    quat_inputs = [
        [0.0, 0.0, 0.0, 0.0],
        [1e-5, 0.0, 0.0, 0.0],
        [0.5, 0.5, 0.5, 0.5],
        [1.0, 0.0, 0.0, 0.0],
        [3.0, 4.0, 0.0, 0.0],
        [-2.0, 1.0, -0.5, 0.25],
        [1e-30, 1e-30, 0.0, 0.0],
        [1e8, 2e8, -3e8, 4e8],
    ] + [list(rng.normal(size=4)) for _ in range(12)]

    cases = []
    for v in quat_inputs:
        for normalize in (True, False):
            cases.append({"fn": "get_quat_from_vector", "v": v, "normalize": normalize})
    vec_inputs = [
        [0.0, 0.0, 0.0],
        [1e-30, 0.0, 0.0],
        [3.0, 4.0, 12.0],
        [1.0, 1.0, 1.0],
        [-0.0, 0.0, 2.0],
    ] + [list(rng.normal(size=3) * 10.0 ** rng.integers(-3, 4)) for _ in range(10)]
    for v in vec_inputs:
        cases.append({"fn": "normalize", "v": v})
    for v in vec_inputs[:5]:
        cases.append({"fn": "multiply_cw", "v": v, "c": 0.37})
        cases.append({"fn": "multiply_cw", "v": v, "c": -2.0})

    def call(d: dict):
        fn = d["fn"]
        if fn == "get_quat_from_vector":
            return list(autils.get_quat_from_vector(d["v"], d["normalize"]))
        if fn == "normalize":
            return list(autils.normalize(*d["v"]))
        return list(autils.multiply_cw(d["v"], d["c"]))

    c.case_table(
        out,
        SUB,
        "vector_helpers",
        "pooltool.ani.utils (get_quat_from_vector, normalize, multiply_cw)",
        cases,
        call,
        note="Panda3D single precision: Vec4/LVector3 construction rounds the inputs to f32",
    )


def generate(out: Path) -> None:
    histories(out)
    upstream_reference(out)
    vector_helpers(out)


def main() -> None:
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
