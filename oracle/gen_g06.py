"""Reference data of work package G06 (camera) -> fixtures/g06/.

Two tables, produced by the upstream code at the pinned commit:

* ``g06/camera_state_files.json`` (case table): the six stored camera states as
  ``CameraState.from_json`` reads them (``in = {"name": ...}``), and what ``to_json``
  writes for each (``out.json_text``, LF line endings), plus ``CameraState.random``
  on the seven foot table for ten seeds of ``np.random.seed`` (``in = {"seed": ...}``,
  ``out.state`` is the state). Floats are Python floats (f64); the stored files carry
  f32 values widened to f64.
* ``g06/camera_ops.json`` (scenarios): a real ``Camera`` on an offscreen-free
  ``ShowBase(windowType="none")`` driven through scripted operations. A scenario is
  ``{"name", "fixate", "ops": [...], "steps": [...]}``; ``steps[i]`` is the snapshot after
  ``ops[i]`` (``error`` is the exception class name when the operation raised; the snapshot
  is still taken, because Python has already changed the node when it raises). The mouse
  of the camera module is replaced by a stub that reports the scripted ``dx`` and ``dy``.
  A snapshot holds ``pos``/``hpr`` of the camera node, ``fix_pos``/``fix_hpr`` of the
  fixation (``null`` before ``fixate``), ``phi``, ``theta``, ``obj_scale`` (the scale of the
  fixation object), ``states`` (stored names in order) and ``last_state``.

    .\\oracle\\run.ps1 oracle\\gen_g06.py                 -> fixtures/g06/
    .\\oracle\\run.ps1 oracle\\gen_g06.py --out some\\dir  -> some\\dir/g06/
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import common as c
import numpy as np

from panda3d.core import ClockObject, LVecBase3f, PerspectiveLens, loadPrcFileData

loadPrcFileData("", "window-type none\naudio-library-name null\nnotify-level fatal")

import pooltool as pt  # noqa: E402
import pooltool.ani.camera._camera as camera_module  # noqa: E402
from pooltool.ani.camera import Camera, CameraState, camera_states  # noqa: E402
from pooltool.objects.table.datatypes import Table  # noqa: E402

SUB = "g06"
R = 0.028575
STATE_NAMES = sorted(camera_states)


def _f32(x: float) -> float:
    """A value that the Rust mouse (f32) and Python agree on."""
    return float(np.float32(x))


class StubMouse:
    """Replaces ``pooltool.ani.camera._camera.mouse``: scripted dx and dy."""

    def __init__(self) -> None:
        self.dx = 0.0
        self.dy = 0.0

    def __enter__(self) -> "StubMouse":
        return self

    def __exit__(self, *args: Any) -> None:
        pass

    def get_dx(self) -> float:
        return self.dx

    def get_dy(self) -> float:
        return self.dy


def _tuple(v: Any) -> list[float]:
    return [float(v[0]), float(v[1]), float(v[2])]


def state_to_data(s: CameraState) -> dict[str, Any]:
    return {
        "cam_hpr": _tuple(s.cam_hpr),
        "cam_pos": _tuple(s.cam_pos),
        "fixation_hpr": None if s.fixation_hpr is None else _tuple(s.fixation_hpr),
        "fixation_pos": None if s.fixation_pos is None else _tuple(s.fixation_pos),
    }


def data_to_state(d: dict[str, Any]) -> CameraState:
    return CameraState(
        cam_hpr=tuple(d["cam_hpr"]),
        cam_pos=tuple(d["cam_pos"]),
        fixation_hpr=None if d["fixation_hpr"] is None else tuple(d["fixation_hpr"]),
        fixation_pos=None if d["fixation_pos"] is None else tuple(d["fixation_pos"]),
    )


def snapshot(cam: Camera) -> dict[str, Any]:
    fixated = cam.fixated
    return {
        "pos": _tuple(cam.node.getPos()),
        "hpr": _tuple(cam.node.getHpr()),
        "fix_pos": _tuple(cam.fixation.getPos()) if fixated else None,
        "fix_hpr": _tuple(cam.fixation.getHpr()) if fixated else None,
        "phi": float(cam.phi) if fixated else None,
        "theta": float(cam.theta) if fixated else None,
        "obj_scale": _tuple(cam.fixation_object.getScale()) if fixated else None,
        "states": list(cam.states.keys()),
        "last_state": cam.last_state,
    }


def apply(cam: Camera, mouse: StubMouse, op: dict[str, Any]) -> None:
    name = op["op"]
    if name == "zoom":
        cam.zoom(op["s"])
    elif name == "rotate":
        cam.rotate(phi=op["phi"], theta=op["theta"])
    elif name == "move_fixation":
        cam.move_fixation(tuple(op["pos"]))
    elif name == "store_state":
        cam.store_state(op["name"], overwrite=op["overwrite"])
    elif name == "load_saved_state":
        cam.load_saved_state(op["name"], ok_if_not_exists=op["ok_if_not_exists"])
    elif name == "load_state":
        cam.load_state(data_to_state(op["state"]))
    elif name in ("zoom_via_mouse", "rotate_via_mouse", "move_fixation_via_mouse"):
        mouse.dx, mouse.dy = op["dx"], op["dy"]
        if name == "zoom_via_mouse":
            cam.zoom_via_mouse()
        elif name == "rotate_via_mouse":
            cam.rotate_via_mouse(fine_control=op["fine"], theta_only=op["theta_only"])
        else:
            cam.move_fixation_via_mouse()
    else:
        raise ValueError(name)


def run_scenario(name: str, fixate: dict[str, Any] | None, ops: list[dict[str, Any]]) -> dict[str, Any]:
    from direct.showbase import ShowBaseGlobal

    base = ShowBaseGlobal.base
    cam = Camera()
    cam.init()
    mouse = StubMouse()
    camera_module.mouse = mouse
    if fixate is not None:
        cam.fixate(tuple(fixate["pos"]), base.render.attachNewNode("table"))
    initial = snapshot(cam)
    steps = []
    for op in ops:
        error = None
        try:
            apply(cam, mouse, op)
        except Exception as e:  # noqa: BLE001
            error = type(e).__name__
        step = snapshot(cam)
        if error is not None:
            step["error"] = error
        steps.append(step)
    return {"name": name, "fixate": fixate, "initial": initial, "ops": ops, "steps": steps}


def random_ops(rng: np.random.Generator, n: int) -> list[dict[str, Any]]:
    ops: list[dict[str, Any]] = []
    stored: list[str] = []
    for i in range(n):
        k = int(rng.integers(0, 12))
        if k <= 1:
            ops.append({"op": "zoom", "s": float(rng.uniform(-0.9, 0.9))})
        elif k <= 4:
            ops.append(
                {
                    "op": "rotate_via_mouse",
                    "dx": _f32(rng.uniform(-0.3, 0.3)),
                    "dy": _f32(rng.uniform(-0.4, 0.4)),
                    "fine": bool(rng.integers(0, 2)),
                    "theta_only": bool(rng.integers(0, 2)),
                }
            )
        elif k == 5:
            ops.append({"op": "zoom_via_mouse", "dx": 0.0, "dy": _f32(rng.uniform(-0.5, 0.5))})
        elif k <= 7:
            ops.append(
                {
                    "op": "move_fixation_via_mouse",
                    "dx": _f32(rng.uniform(-0.4, 0.4)),
                    "dy": _f32(rng.uniform(-0.4, 0.4)),
                }
            )
        elif k == 8:
            ops.append(
                {
                    "op": "rotate",
                    "phi": float(rng.uniform(-400, 400)) if rng.integers(0, 4) else None,
                    "theta": float(rng.uniform(-30, 120)) if rng.integers(0, 4) else None,
                }
            )
        elif k == 9:
            ops.append({"op": "move_fixation", "pos": [float(rng.uniform(0, 1)), float(rng.uniform(0, 2)), R]})
        elif k == 10:
            nm = f"slot{i}"
            stored.append(nm)
            ops.append({"op": "store_state", "name": nm, "overwrite": False})
        else:
            if stored:
                ops.append(
                    {"op": "load_saved_state", "name": stored[int(rng.integers(0, len(stored)))], "ok_if_not_exists": False}
                )
            else:
                ops.append({"op": "load_saved_state", "name": "nothing", "ok_if_not_exists": True})
    return ops


def camera_ops(out: Path) -> None:
    from direct.showbase import ShowBaseGlobal
    from direct.showbase.ShowBase import ShowBase

    if not hasattr(ShowBaseGlobal, "base"):
        ShowBase(windowType="none")
    base = ShowBaseGlobal.base
    if base.camera is None or base.camera.isEmpty():
        base.camera = base.render.attachNewNode("camera")
    if base.camLens is None:
        base.camLens = PerspectiveLens()
    clock = ClockObject.getGlobalClock()
    clock.setMode(ClockObject.MNonRealTime)

    centre = [0.4953, 0.9906, R]
    fixate = {"pos": centre}
    scenarios: list[dict[str, Any]] = []

    # Before fixate: zoom raises AttributeError after the node has moved; load_state of a
    # state without fixation works; store_state keeps a state with null fixation.
    scenarios.append(
        run_scenario(
            "not_fixated",
            None,
            [
                {"op": "load_state", "state": {"cam_hpr": [90, 0, 0], "cam_pos": [2.5, 0, 0], "fixation_hpr": None, "fixation_pos": None}},
                {"op": "zoom", "s": 0.2},
                {"op": "store_state", "name": "a", "overwrite": False},
                {"op": "store_state", "name": "a", "overwrite": False},
                {"op": "store_state", "name": "a", "overwrite": True},
                {"op": "load_saved_state", "name": "a", "ok_if_not_exists": False},
                {"op": "load_saved_state", "name": "missing", "ok_if_not_exists": False},
                {"op": "load_saved_state", "name": "missing", "ok_if_not_exists": True},
            ],
        )
    )

    # Every stored state loaded into a fixated camera, then a zoom and a rotate.
    for nm in STATE_NAMES:
        s = camera_states[nm]
        scenarios.append(
            run_scenario(
                f"stored_{nm}",
                fixate,
                [
                    {"op": "load_state", "state": state_to_data(s)},
                    {"op": "zoom", "s": 0.25},
                    {"op": "rotate", "phi": 123.0, "theta": 40.0},
                    {"op": "rotate", "phi": None, "theta": 77.5},
                    {"op": "rotate", "phi": -50.0, "theta": None},
                ],
            )
        )

    # A state with null fixation loaded into a fixated camera: Python raises TypeError
    # after node.setPos and node.setHpr.
    scenarios.append(
        run_scenario(
            "null_fixation_state_on_fixated_camera",
            fixate,
            [
                {"op": "load_state", "state": {"cam_hpr": [90, 0, 5], "cam_pos": [1.5, 0, 0], "fixation_hpr": None, "fixation_pos": None}},
            ],
        )
    )

    scenarios.append(
        run_scenario(
            "scripted",
            fixate,
            [
                {"op": "zoom", "s": 0.1},
                {"op": "zoom", "s": -0.5},
                {"op": "zoom", "s": 0.9},
                {"op": "zoom", "s": -3.0},
                {"op": "rotate", "phi": 0.0, "theta": 0.0},
                {"op": "rotate", "phi": 360.0, "theta": 90.0},
                {"op": "rotate", "phi": 540.5, "theta": -20.0},
                {"op": "rotate_via_mouse", "dx": 0.25, "dy": 0.125, "fine": False, "theta_only": False},
                {"op": "rotate_via_mouse", "dx": 0.25, "dy": 0.125, "fine": True, "theta_only": False},
                {"op": "rotate_via_mouse", "dx": 0.25, "dy": -2.0, "fine": False, "theta_only": True},
                {"op": "rotate_via_mouse", "dx": -0.5, "dy": 3.0, "fine": False, "theta_only": False},
                {"op": "zoom_via_mouse", "dx": 0.0, "dy": 0.125},
                {"op": "zoom_via_mouse", "dx": 0.0, "dy": -0.5},
                {"op": "move_fixation", "pos": [0.1, 0.2, 0.3]},
                {"op": "move_fixation_via_mouse", "dx": 0.25, "dy": 0.0},
                {"op": "move_fixation_via_mouse", "dx": 0.0, "dy": 0.25},
                {"op": "rotate", "phi": 33.0, "theta": 45.0},
                {"op": "move_fixation_via_mouse", "dx": 0.25, "dy": 0.5},
                {"op": "store_state", "name": "slot", "overwrite": False},
                {"op": "rotate", "phi": 0.0, "theta": 10.0},
                {"op": "load_saved_state", "name": "slot", "ok_if_not_exists": False},
            ],
        )
    )

    for seed in range(1, 4):
        rng = c.rng_for(f"g06/walk{seed}")
        scenarios.append(run_scenario(f"random_walk_{seed}", fixate, random_ops(rng, 150)))

    meta = {
        "function": "pooltool.ani.camera._camera.Camera (ShowBase windowType none)",
        "note": "mouse of the camera module is a stub; fixation under an identity node; floats are f32 widened",
        "n_cases": len(scenarios),
        "n_errors": 0,
    }
    c.write_table(out / SUB / "camera_ops.json", meta, scenarios)
    c.say(f"  {SUB}/camera_ops: {len(scenarios)} scenarios")


def state_files(out: Path) -> None:
    cases: list[dict[str, Any]] = []
    tmp = out / SUB / "_tmp_state.json"
    tmp.parent.mkdir(parents=True, exist_ok=True)
    for nm in STATE_NAMES:
        s = camera_states[nm]
        s.to_json(tmp)
        text = tmp.read_bytes().replace(b"\r\n", b"\n").decode("utf-8")
        cases.append({"in": {"name": nm}, "out": {"state": state_to_data(s), "json_text": text}})
    tmp.unlink()
    table = pt.Table.default()
    for seed in range(10):
        np.random.seed(seed)
        s = CameraState.random(table)
        cases.append({"in": {"seed": seed, "w": table.w, "l": table.l}, "out": {"state": state_to_data(s)}})
    meta = {
        "function": "CameraState.from_json / to_json / random",
        "note": "stored states by file name, then random(table) for np.random.seed(seed) on the default table",
        "n_cases": len(cases),
        "n_errors": 0,
    }
    c.write_table(out / SUB / "camera_state_files.json", meta, cases)
    c.say(f"  {SUB}/camera_state_files: {len(cases)} cases")


def generate(out: Path) -> None:
    state_files(out)
    camera_ops(out)


def main() -> None:
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
