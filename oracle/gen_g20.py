"""Reference data of the offscreen image export (package G20) -> fixtures/gui/g20/.

Renders the example shot with pooltool's own ``image_stack`` (``pooltool.ani.image.interface``)
through a ``FrameStepper``, the offscreen interface, and records what the Rust port has to
reproduce:

    .\\oracle\\run.ps1 oracle\\gen_g20.py

Panda3D and Bevy rasterize differently (anti-aliasing, shader math), so pixels are compared
by a tolerance, not exactly (CONTRACT.md 10). The frame COUNT, the shape, the orientation
(rows top to bottom, RGB order) and the content are what the test checks.

Variants (every one needs its own process: a ``ShowBase`` is a singleton):

* ``main``   230 x 144, 30 fps, camera ``7_foot_offcenter``, no HUD, colour
* ``hud``    160 x 100, 10 fps, camera ``7_foot_overhead``, HUD on, gray

Written to ``fixtures/gui/g20/``:

* ``cases.json``            per variant: arguments, the shot (what it was made of), the shape
                            of the stack, the frame count, the time of the shot
* ``<variant>_grid.npy``    uint8 (N, 16, 23, C) block means of every frame (9 x 10 pixel
                            blocks for ``main``, the block grid scales with the size)
* ``<variant>_f<k>.png``    some full frames (first, quarter, half, three quarters, last)
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

import oracle_env  # noqa: F401  (isolation check, must run before pooltool is imported)

REPO_DIR = oracle_env.REPO_DIR
OUT = REPO_DIR / "fixtures" / "gui" / "g20"

V0 = 1.5

VARIANTS = {
    "main": dict(size=(230, 144), fps=30.0, camera="7_foot_offcenter", gray=False, show_hud=False),
    "hud": dict(size=(160, 100), fps=10.0, camera="7_foot_overhead", gray=True, show_hud=True),
}

GRID = (16, 23)  # rows, columns of the block means


def block_means(stack):
    import numpy as np

    n, h, w = stack.shape[:3]
    rows, cols = GRID
    out = np.zeros((n, rows, cols) + stack.shape[3:], dtype=np.uint8)
    ys = [round(i * h / rows) for i in range(rows + 1)]
    xs = [round(i * w / cols) for i in range(cols + 1)]
    for r in range(rows):
        for c in range(cols):
            block = stack[:, ys[r] : ys[r + 1], xs[c] : xs[c + 1]]
            m = block.reshape(n, -1, *stack.shape[3:]).mean(axis=1)
            out[:, r, c] = np.floor(m + 0.5).astype(np.uint8)
    return out


def render(variant: str) -> None:
    import numpy as np
    from PIL import Image

    import pooltool as pt
    from pooltool.ani.animate import FrameStepper
    from pooltool.ani.camera import camera_states
    from pooltool.ani.image.interface import image_stack

    spec = VARIANTS[variant]
    shot = pt.System.example()
    shot.cue.set_state(V0=V0)
    pt.simulate(shot, inplace=True)

    # QUIRK (environment): Panda's offscreen GraphicsBuffer of this Windows build is not
    # created with BF_resizeable, so `win.setSize(...)` in `_resize_offscreen_window`
    # raises an AssertionError. The buffer is made at the right size through the
    # `win-size` config variable instead, and the resize becomes a check.
    import pooltool.ani.animate as animate
    from panda3d.core import loadPrcFileData

    loadPrcFileData("", f"win-size {spec['size'][0]} {spec['size'][1]}")
    from pooltool.ani.globals import Global

    def _resize_offscreen_window(size):
        assert (Global.base.win.getXSize(), Global.base.win.getYSize()) == tuple(size)

    animate._resize_offscreen_window = _resize_offscreen_window

    stepper = FrameStepper()
    stack = image_stack(
        shot,
        stepper,
        size=spec["size"],
        fps=spec["fps"],
        camera_state=camera_states[spec["camera"]],
        gray=False,
        show_hud=spec["show_hud"],
    )
    # QUIRK (environment): the Windows buffer has an alpha channel, so the texture has 4
    # components (BGRA) and `array[::-1, :, ::-1]` gives ARGB, which is not what the
    # code means to return. The framebuffer properties of `FBF_FBP` ask for no alpha
    # (8, 8, 8, 0), which gives 3 components and RGB. The stack is reduced to what that
    # configuration gives: RGB; `gray` is then applied the way `image_array_from_texture`
    # does (`rgb2gray` of the RGB array).
    native_shape = list(stack.shape)
    if stack.shape[-1] == 4:
        stack = np.ascontiguousarray(stack[..., 1:])
    if spec["gray"]:
        from pooltool.ani.image.utils import rgb2gray

        stack = np.array([rgb2gray(frame) for frame in stack], dtype=np.uint8)
    OUT.mkdir(parents=True, exist_ok=True)
    np.save(OUT / f"{variant}_grid.npy", block_means(stack))
    n = stack.shape[0]
    picks = sorted({0, n // 4, n // 2, (3 * n) // 4, n - 1})
    for k in picks:
        Image.fromarray(stack[k]).save(OUT / f"{variant}_f{k}.png")
    info = {
        "variant": variant,
        "args": {**spec, "size": list(spec["size"])},
        "native_shape": native_shape,
        "shape": list(stack.shape),
        "frames": int(n),
        "duration": float(shot.events[-1].time),
        "picks": picks,
        "mean_first": float(stack[0].mean()),
        "mean_last": float(stack[-1].mean()),
    }
    (OUT / f"{variant}_info.json").write_text(json.dumps(info, indent=1) + "\n", newline="\n")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--variant", choices=sorted(VARIANTS))
    args = parser.parse_args()
    if args.variant:
        render(args.variant)
        return
    OUT.mkdir(parents=True, exist_ok=True)
    run = Path(__file__).resolve()
    for variant in VARIANTS:
        subprocess.run([sys.executable, str(run), "--variant", variant], check=True)
    cases = {
        "meta": {
            "function": "pooltool.ani.image.interface.image_stack",
            "shot": f"System.example() with V0={V0}, pt.simulate(inplace=True)",
            "grid": list(GRID),
            "note": "grid.npy: block means (rows x columns) of every frame; PNGs: full frames",
        },
        "variants": {
            v: json.loads((OUT / f"{v}_info.json").read_text()) for v in VARIANTS
        },
    }
    for v in VARIANTS:
        (OUT / f"{v}_info.json").unlink()
    (OUT / "cases.json").write_text(json.dumps(cases, indent=1) + "\n", newline="\n")


if __name__ == "__main__":
    main()
