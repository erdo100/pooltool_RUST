"""O02: reference screenshots of every screen of CONTRACT 10.3, rendered by real pooltool.

Run through the isolated runner (never with the venv's python directly):

    .\\oracle\\run.ps1 oracle\\gen_screenshots.py                  # all screens
    .\\oracle\\run.ps1 oracle\\gen_screenshots.py --only 3D-1 M-3  # a subset
    .\\oracle\\run.ps1 oracle\\gen_screenshots.py --list           # the screen list, no rendering
    .\\oracle\\run.ps1 oracle\\gen_screenshots.py --check          # PNGs on disk against the index
    .\\oracle\\run.ps1 oracle\\gen_screenshots.py --verify         # render again, compare pixels

Output
------
* ``fixtures/gui/screens/index.json`` (committed): the screen list with, for each screen, how
  the oracle reached it (settings, game type, table, steps), the camera state it was rendered
  from, the scene (balls, cue), HUD and mode facts, the size of the PNG and the SHA-256 of its
  pixels. The pixels hash is only meaningful on the reference machine (GPU and driver).
* ``target/oracle-screens/<id>.png`` (not versioned): 1400x875 RGB, one file per screen.

How the images are made
-----------------------
pooltool's own classes are used unchanged: ``Game`` (menus, aim mode, HUD, overlays),
``ShotViewer`` (``show()`` and the playback) and ``Interface`` (the bare scene). They open the
window the way the program does (``windowType="offscreen"`` gives a ``GraphicsBuffer`` with the
framebuffer properties of the onscreen window, 1400x875) and the same ``simplepbr`` pipeline.
Only things a window would supply from outside are replaced:

* no mouse: ``pooltool.ani.mouse`` gets a watcher that never has a mouse, so every
  ``mouse.get_dx()`` is 0 and the camera and cue stay where the state puts them;
* the frame rate meter is off (its numbers vary from frame to frame);
* the clock runs in ``MNonRealTime`` with a fixed step of 1/60 s, so animations (ball in
  hand glow, call-shot highlight, fade-ins) are in the same phase on every run;
* ``numpy.random`` and ``random`` are seeded (``SEED``) before every rack, so the sphere
  orientations of the balls are the same on every run;
* the game log's wall-clock stamps are replaced by a fixed sequence (``00:00:13``, ...);
* modes whose tasks would need real input are entered with ``change_mode`` and the keymap
  entries the key press would set (``Action.exec_shot``, ``Action.stroke``, ...).

Every screen needs its own state of the ShowBase singleton (settings read at pipeline setup,
``Game`` against ``ShotViewer``), so the generator starts one worker process per *group*
(``scenes``, ``pbr``, ``noshader``, ``game``, ``viewer``) with this same interpreter and the
same isolated environment.

The C-1 .. C-12 screens of CONTRACT 10.3 have no Python counterpart (carom tables); they are
listed in the index with ``"python": false`` and have no PNG.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import oracle_env  # noqa: F401  (isolation check, must run before pooltool is imported)

ORACLE_DIR = oracle_env.ORACLE_DIR
REPO_DIR = oracle_env.REPO_DIR
INDEX_PATH = REPO_DIR / "fixtures" / "gui" / "screens" / "index.json"
PNG_DIR = Path(os.environ.get("ORACLE_SCREENS_DIR") or REPO_DIR / "target" / "oracle-screens")

SIZE = (1400, 875)
SEED = 7
CLOCK_DT = 1.0 / 60.0

# --------------------------------------------------------------------------------------
# The screen list (CONTRACT.md 10.3)
# --------------------------------------------------------------------------------------

CAMERA_NAMES_3D = [
    "7_foot_corner_pocket_zoom",
    "7_foot_offcenter",
    "7_foot_overhead",
    "7_foot_overhead_zoom",
    "7_foot_side_pocket_zoom",
    "rack",
]

# game type -> default table (oracle/common.py GAME_TABLE); 3D-9a .. e in the order of GAMES
GAME_ROWS = [
    ("9a", "Eight Ball", "7 Ft Showood", True),
    ("9b", "Nine Ball", "7 Ft Showood", True),
    ("9c", "Three Cushion", "Billiard (work in progress)", False),
    ("9d", "Snooker", "Generic Snooker", True),
    ("9e", "Sum to Three", "Sum to Three (work in progress)", False),
]


def screen_list() -> list[dict]:
    """The screens in CONTRACT order. ``group`` says which worker renders them."""
    rows: list[dict] = []

    def add(sid, title, group, python=True, **extra):
        rows.append({"id": sid, "title": title, "group": group, "python": python, **extra})

    for i, name in enumerate(CAMERA_NAMES_3D, start=1):
        add(f"3D-{i}", f"nine-ball rack, 7 ft table, stored camera `{name}`", "scenes",
            camera_name=name)
    add("3D-7", "as 3D-2 with physical_based_rendering = true", "pbr",
        camera_name="7_foot_offcenter")
    add("3D-8", "as 3D-2 with shader = false", "noshader", camera_name="7_foot_offcenter")
    for suffix, game_type, table_name, table_on in GAME_ROWS:
        add(f"3D-{suffix}", f"{game_type} rack on `{table_name}` from `7_foot_overhead` "
            "(scaled for tables other than the 7 ft pocket table)"
            + ("" if table_on else ", graphics.table = false (the carom table has no Python model)"),
            "scenes", game_type=game_type, table_name=table_name, table_on=table_on)
    shadow_rows(add)
    add("M-1", "main menu", "game")
    add("M-2", "game setup menu", "game")
    add("M-3", "settings menu", "game")
    add("M-4", "settings menu with the info tooltip of the first element shown", "game")
    add("M-5", "game setup menu with the game type dropdown open", "game")
    add("H-1", "aim mode right after Start Game (HUD visible)", "game")
    add("H-2", "aim mode with help shown (`h`)", "game")
    add("H-3", "log window after two shots", "game")
    add("H-4", "ball-in-hand text", "game")
    add("O-1", "overlay: calculating", "game")
    add("O-2", "overlay: purgatory", "game")
    add("O-3", "overlay: camera save slots", "game")
    add("O-4", "overlay: camera load slots", "game")
    add("O-5", "overlay: game over", "game")
    add("O-6", "overlay: call shot instruction", "game")
    add("O-7", "overlay: ball in hand instruction", "game")
    add("O-8", "overlay: shot must be called", "game")
    add("O-9", "overlay: compiling simulation code (D3)", "game")
    add("V-1", "`show()` viewer with its title", "viewer")
    add("S-1", "shot playback paused at t = 0.5 s of the example shot", "viewer")
    for i in range(1, 13):
        add(f"C-{i}", "carom style x cloth (no Python counterpart; reviewed by the user)",
            "none", python=False)
    return rows


def shadow_rows(add) -> None:
    """P04: the screens with ``graphics.shadows = true`` (the Environment Shadows checkbox)."""
    for sid, name in (
        ("3D-10", "7_foot_offcenter"),
        ("3D-11", "7_foot_overhead"),
        ("3D-12", "7_foot_corner_pocket_zoom"),
        ("3D-13", "7_foot_overhead_zoom"),
        ("3D-14", "7_foot_side_pocket_zoom"),
        ("3D-15", "rack"),
    ):
        add(sid, f"as 3D-{CAMERA_NAMES_3D.index(name) + 1} with shadows = true", "shadows",
            camera_name=name)


GROUP_SETTINGS = {
    "scenes": {},
    "pbr": {"graphics.physical_based_rendering": True},
    "noshader": {"graphics.shader": False},
    "shadows": {"graphics.shadows": True},
    "game": {},
    "viewer": {},
}


def png_name(sid: str) -> str:
    return sid.lower() + ".png"


# --------------------------------------------------------------------------------------
# Orchestrator
# --------------------------------------------------------------------------------------


def run_workers(only: set[str] | None) -> dict[str, dict]:
    """Start one worker per group, return {screen id: entry}."""
    PNG_DIR.mkdir(parents=True, exist_ok=True)
    wanted = [s for s in screen_list() if s["python"] and (only is None or s["id"] in only)]
    results: dict[str, dict] = {}
    for group in GROUP_SETTINGS:
        ids = [s["id"] for s in wanted if s["group"] == group]
        if not ids:
            continue
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "result.json"
            cmd = [sys.executable, str(Path(__file__).resolve()), "--worker", group,
                   "--result", str(out), "--only", *ids]
            print(f"== group {group}: {' '.join(ids)}", flush=True)
            code = subprocess.call(cmd, cwd=str(REPO_DIR))
            if code != 0:
                raise SystemExit(f"worker {group} failed with exit code {code}")
            data = json.loads(out.read_text(encoding="utf-8"))
        for entry in data["screens"]:
            results[entry["id"]] = entry
        results.setdefault("__meta__", data["meta"])
    return results


def write_index(results: dict[str, dict], keep_old: bool) -> None:
    old = {}
    if keep_old and INDEX_PATH.exists():
        old = json.loads(INDEX_PATH.read_text(encoding="utf-8"))
    old_screens = {s["id"]: s for s in old.get("screens", [])}
    meta = results.pop("__meta__", old.get("meta"))
    screens = []
    for row in screen_list():
        if row["id"] in results:
            entry = results[row["id"]]
        elif row["id"] in old_screens:
            entry = old_screens[row["id"]]
        else:
            entry = {k: v for k, v in row.items() if k not in ("camera_name", "game_type",
                                                              "table_name", "table_on")}
            if row["python"]:
                continue
            entry["png"] = None
            entry["notes"] = "no Python counterpart: the carom tables exist only in the port"
        screens.append(entry)
    doc = {
        "meta": meta,
        "screens": screens,
    }
    INDEX_PATH.parent.mkdir(parents=True, exist_ok=True)
    INDEX_PATH.write_text(json.dumps(doc, indent=1, ensure_ascii=False) + "\n", encoding="utf-8",
                          newline="\n")
    print(f"wrote {INDEX_PATH} ({len(screens)} screens)")


def verify() -> int:
    """Render everything again (PNGs into a temporary directory) and compare the pixels."""
    global PNG_DIR
    index = {s["id"]: s for s in json.loads(INDEX_PATH.read_text(encoding="utf-8"))["screens"]}
    with tempfile.TemporaryDirectory() as tmp:
        os.environ["ORACLE_SCREENS_DIR"] = tmp
        PNG_DIR = Path(tmp)
        results = run_workers(None)
    results.pop("__meta__", None)
    bad = 0
    for sid, e in results.items():
        old = index.get(sid)
        if old is None or old["rgb_sha256"] != e["rgb_sha256"]:
            print(f"{sid}: pixels differ from the index")
            bad += 1
            continue
        for k in e:  # the rest of the entry must agree too
            if k != "camera_world_mat" and e[k] != old.get(k):
                print(f"{sid}: field {k} differs")
                bad += 1
    print("verify:", "ok, all pixels equal" if not bad else f"{bad} differences")
    return 1 if bad else 0


def check() -> int:
    import numpy as np
    from PIL import Image

    doc = json.loads(INDEX_PATH.read_text(encoding="utf-8"))
    bad = 0
    ids = [r["id"] for r in screen_list()]
    got = [s["id"] for s in doc["screens"]]
    if ids != got:
        print(f"index lists {got}, expected {ids}")
        bad += 1
    for s in doc["screens"]:
        if not s["python"]:
            continue
        p = PNG_DIR / s["png"]
        if not p.exists():
            print(f"missing {p}")
            bad += 1
            continue
        arr = np.asarray(Image.open(p).convert("RGB"))
        if arr.shape != (SIZE[1], SIZE[0], 3):
            print(f"{s['id']}: size {arr.shape}")
            bad += 1
        digest = hashlib.sha256(arr.tobytes()).hexdigest()
        if digest != s["rgb_sha256"]:
            print(f"{s['id']}: pixels differ from the index (other machine, or regenerated)")
            bad += 1
    print("check:", "ok" if not bad else f"{bad} problems")
    return 1 if bad else 0


# --------------------------------------------------------------------------------------
# Worker: everything below runs inside one process with one ShowBase
# --------------------------------------------------------------------------------------


class FakeMouseWatcher:
    """What ``MouseWatcher`` answers when the pointer is outside the window."""

    def hasMouse(self):  # noqa: N802
        return False

    def getMouseX(self):  # noqa: N802
        return 0.0

    def getMouseY(self):  # noqa: N802
        return 0.0


class FixedMouse:
    """Stands in for the watcher in ``MenuBase._display_button_info`` (render2d coordinates)."""

    def __init__(self, x, z):
        self.x, self.z = x, z

    def getMouse(self):  # noqa: N802
        return (self.x, self.z)


class Ctx:
    """State shared by the screens of one worker."""

    def __init__(self, group: str):
        self.group = group
        self.entries: list[dict] = []
        self.tex = None
        self.systems: dict[str, dict] = {}

    # -- setup -------------------------------------------------------------------------

    def settings_reset(self, overrides: dict) -> None:
        """Defaults + the group's overrides, written to the isolated config."""
        from pooltool.config import Settings, settings

        with settings.write() as s:
            d = Settings.default()
            s.graphics, s.gameplay, s.system = d.graphics, d.gameplay, d.system
            s.system.show_frame_rate = False
            for key, value in overrides.items():
                section, name = key.split(".")
                setattr(getattr(s, section), name, value)

    def fixed_clock(self) -> None:
        from panda3d.core import ClockObject

        from pooltool.ani.globals import Global

        Global.clock.setMode(ClockObject.MNonRealTime)
        Global.clock.setDt(CLOCK_DT)

    def settle(self, frames: int = 3) -> None:
        from pooltool.ani.globals import Global

        for _ in range(frames):
            self.fixed_clock()
            Global.task_mgr.step()

    def render_only(self, frames: int = 2) -> None:
        """Render without running tasks (the state a mode is in right after entering)."""
        from pooltool.ani.globals import Global

        for _ in range(frames):
            Global.base.graphicsEngine.renderFrame()

    # -- capture -----------------------------------------------------------------------

    def attach_texture(self) -> None:
        from pooltool.ani.image import get_graphics_texture

        self.tex = get_graphics_texture()

    def grab(self, sid: str, entry: dict) -> None:
        import numpy as np
        from PIL import Image

        from pooltool.ani.globals import Global
        from pooltool.ani.image import image_array_from_texture

        arr = image_array_from_texture(self.tex)
        # pooltool reverses BGRA into A,R,G,B; keep R,G,B
        rgb = np.ascontiguousarray(arr[..., 1:4] if arr.shape[2] == 4 else arr)
        assert rgb.shape == (SIZE[1], SIZE[0], 3), rgb.shape
        PNG_DIR.mkdir(parents=True, exist_ok=True)
        Image.fromarray(rgb).save(PNG_DIR / png_name(sid))
        entry.update(
            png=png_name(sid),
            size=list(SIZE),
            rgb_sha256=hashlib.sha256(rgb.tobytes()).hexdigest(),
            mean_rgb=[round(float(v), 3) for v in rgb.reshape(-1, 3).mean(axis=0)],
        )
        entry["camera_world_mat"] = mat4(Global.base.camera, Global.render)
        self.entries.append(entry)
        print(f"  {sid}: saved", flush=True)

    def entry(self, sid: str, **extra) -> dict:
        row = next(r for r in screen_list() if r["id"] == sid)
        keep = ("id", "title", "python")
        e = {k: row[k] for k in keep}
        e["group"] = row["group"]
        e.update(extra)
        return e


def mat4(np_, other):
    m = np_.getMat(other)
    return [[m.getCell(r, c) for c in range(4)] for r in range(4)]


def camera_dict(state) -> dict:
    return {
        "cam_hpr": list(state.cam_hpr),
        "cam_pos": list(state.cam_pos),
        "fixation_hpr": None if state.fixation_hpr is None else list(state.fixation_hpr),
        "fixation_pos": None if state.fixation_pos is None else list(state.fixation_pos),
    }


def dump_system(system) -> dict:
    """Balls and cue of a system, enough to rebuild the scene in the port."""
    balls = {}
    for bid, b in system.balls.items():
        balls[bid] = {
            "rvw": [[float(v) for v in row] for row in b.state.rvw],
            "s": int(b.state.s),
            "R": float(b.params.R),
            "ballset": b.ballset.name if b.ballset else None,
            "initial_orientation": {
                "pos": [float(v) for v in b.initial_orientation.pos],
                "sphere": [float(v) for v in b.initial_orientation.sphere],
            },
        }
    cue = system.cue
    return {
        "table": {"w": float(system.table.w), "l": float(system.table.l),
                  "height": float(system.table.height)},
        "balls": balls,
        "cue": {"cue_ball_id": cue.cue_ball_id, "V0": float(cue.V0), "phi": float(cue.phi),
                "theta": float(cue.theta), "a": float(cue.a), "b": float(cue.b),
                "model_name": cue.model_name},
    }


def scene_facts() -> dict:
    """Facts of the live scene that the port needs to reproduce it."""
    from pooltool.ani.globals import Global
    from pooltool.config import settings

    lens = Global.base.camLens

    def lens_d(l):
        return {"hfov": l.getHfov(), "vfov": l.getVfov(), "near": l.getNear(),
                "far": l.getFar(), "aspect_ratio": l.getAspectRatio(),
                "film_size": list(l.getFilmSize()), "focal_length": l.getFocalLength()}

    g = settings.graphics
    return {
        "graphics": {k: getattr(g, k) for k in
                     ("room", "floor", "table", "shadows", "shader", "lights", "max_lights",
                      "physical_based_rendering", "fps", "hud")},
        "camera_lens": lens_d(lens),
    }


def constraints_dump() -> dict | None:
    from pooltool.ani.globals import Global

    game = Global.game
    if game is None:
        return None
    c = game.shot_constraints
    return {"ball_in_hand": str(c.ball_in_hand), "movable": c.movable, "cueable": c.cueable,
            "hittable": list(c.hittable), "call_shot": c.call_shot,
            "players": [p.name for p in game.players], "active_idx": game.active_idx}


def tick_game_log_clock() -> None:
    """Replace the wall-clock stamps of the game log by a fixed sequence."""
    import datetime
    import itertools

    import pooltool.utils as pu

    counter = itertools.count(1)

    def fixed(self):
        return self.format_time(datetime.timedelta(seconds=13 * next(counter)))

    pu.Timer.time_elapsed = fixed


def install_fake_mouse() -> None:
    from pooltool.ani.mouse import mouse

    mouse.mouse = FakeMouseWatcher()
    mouse.touch()
    # ShotViewer._start() calls mouse.init(), which would read the missing watcher node
    mouse.init = lambda: None


def make_config():
    from pooltool.ani.animate import ShowBaseConfig

    return ShowBaseConfig(window_type="offscreen", window_size=SIZE, fb_prop=None, monitor=False)


def seed_all() -> None:
    import random

    import numpy as np

    np.random.seed(SEED)
    random.seed(SEED)


def renderer_info() -> dict:
    from panda3d.core import PandaSystem

    from pooltool.ani.globals import Global

    gsg = Global.base.win.getGsg()
    return {
        "panda3d": PandaSystem.getVersionString(),
        "gl_renderer": gsg.getDriverRenderer() if gsg else None,
        "gl_vendor": gsg.getDriverVendor() if gsg else None,
        "gl_version": gsg.getDriverVersion() if gsg else None,
        "window_fbprops": str(Global.base.win.getFbProperties()),
    }


# -- scenes (3D-x) ----------------------------------------------------------------------


def scaled_overhead(state, table) -> tuple:
    """The `7_foot_overhead` state scaled to a table of other size.

    The camera looks straight down at the table centre. The distance grows with the larger
    of the length and width ratios to the 7 ft Showood table (w = 0.9906, l = 1.9812); the
    fixation point is the table centre at the same height above the playing surface.
    """
    from pooltool.ani.camera import CameraState

    w7, l7 = 0.9906, 1.9812
    s = max(table.l / l7, table.w / w7)
    return CameraState(
        cam_hpr=state.cam_hpr,
        cam_pos=(state.cam_pos[0] * s, state.cam_pos[1], state.cam_pos[2]),
        fixation_hpr=state.fixation_hpr,
        fixation_pos=(table.w / 2, table.l / 2, state.fixation_pos[2]),
    ), s


def run_scenes(ctx: Ctx, ids: list[str]) -> None:
    from pooltool.ani.animate import Interface
    from pooltool.ani.camera import cam, camera_states
    from pooltool.ani.globals import Global
    from pooltool.config import settings
    from pooltool.layouts import get_rack
    from pooltool.objects.cue.datatypes import Cue
    from pooltool.objects.table.collection import prebuilt_specs
    from pooltool.objects.table.datatypes import Table
    from pooltool.ruleset import get_ruleset
    from pooltool.system.datatypes import System, multisystem

    interface = Interface(make_config())
    Global.base.setFrameRateMeter(False)
    ctx.fixed_clock()
    ctx.attach_texture()
    built = False
    rows = {r["id"]: r for r in screen_list()}

    for sid in ids:
        row = rows[sid]
        game_type = row.get("game_type", "Nine Ball")
        table_name = row.get("table_name", "7 Ft Showood")
        table_on = row.get("table_on", True)
        from pooltool.game.datatypes import GameType
        from pooltool.objects.table.collection import TableName

        gt = GameType(game_type)
        tn = TableName(table_name)

        with settings.write() as s:
            s.graphics.table = table_on
        if built:
            interface.close_scene()

        seed_all()
        game = get_ruleset(gt, enforce_rules=settings.gameplay.enforce_rules)()
        table = Table.from_table_specs(prebuilt_specs(tn))
        balls = get_rack(game_type=gt, table=table, ball_params=None, ballset=None,
                         spacing_factor=1e-3)
        cue = Cue.from_game_type(gt)
        cue.cue_ball_id = game.shot_constraints.cueball(balls)
        system = System(table=table, balls=balls, cue=cue)
        multisystem.reset()
        multisystem.append(system)
        interface.create_scene()
        built = True
        if cam.fixation_object is not None:
            cam.fixation_object.removeNode()
        from pooltool.ani.scene import visual

        visual.cue.hide()

        if "camera_name" in row:
            state = camera_states[row["camera_name"]]
            camera_note = {"stored_state": row["camera_name"]}
        else:
            base = camera_states["7_foot_overhead"]
            if tn == TableName.SEVEN_FOOT_SHOWOOD:
                state, factor = base, 1.0
            else:
                state, factor = scaled_overhead(base, table)
            camera_note = {"stored_state": "7_foot_overhead", "scale_factor": factor,
                           "scaled": tn != TableName.SEVEN_FOOT_SHOWOOD}
        cam.load_state(state)
        ctx.settle(3)

        e = ctx.entry(
            sid,
            settings=settings_snapshot(),
            game_type=game_type,
            table_name=table_name,
            hud=False,
            mode=None,
            fixation_object_removed=True,
            cue_visible=False,
            seed=SEED,
            camera=camera_dict(state),
            camera_info=camera_note,
            scene=dump_system(system),
            facts=scene_facts(),
            steps=["settings reset to defaults, then the group's overrides",
                   "np.random.seed(SEED); get_rack; System(table, balls, cue)",
                   "Interface.create_scene(); fixation object removed; cue hidden; HUD not created",
                   "cam.load_state(camera); 3 frames"],
        )
        ctx.grab(sid, e)


def settings_snapshot() -> dict:
    from pooltool.config import settings

    return {
        "graphics": {k: getattr(settings.graphics, k) for k in
                     ("room", "floor", "table", "shadows", "shader", "lights", "max_lights",
                      "physical_based_rendering", "fps", "fps_inactive", "debug", "hud")},
        "gameplay": {"game_type": str(settings.gameplay.game_type),
                     "table_name": str(settings.gameplay.table_name),
                     "enforce_rules": settings.gameplay.enforce_rules,
                     "three_dimensional": settings.gameplay.three_dimensional,
                     "cue_collision": settings.gameplay.cue_collision},
        "system": {"window_width": settings.system.window_width,
                   "aspect_ratio": settings.system.aspect_ratio,
                   "show_frame_rate": settings.system.show_frame_rate},
    }


# -- game (M, H, O) ---------------------------------------------------------------------


def run_game(ctx: Ctx, ids: list[str]) -> None:
    import attrs
    from panda3d.core import NodePath, Point3

    import pooltool.ani.animate as animate_mod
    import pooltool.ani.tasks as tasks
    from pooltool.ani.action import Action
    from pooltool.ani.camera import CameraState, cam, camera_states
    from pooltool.ani.globals import Global
    from pooltool.ani.hud import HUDElement, hud
    from pooltool.ani.menu import MenuRegistry
    from pooltool.ani.modes import Mode
    from pooltool.config import settings
    from pooltool.ruleset.datatypes import BallInHandOptions
    from pooltool.system.datatypes import multisystem

    install_fake_mouse()
    tick_game_log_clock()
    game = animate_mod.Game(make_config())
    Global.base.setFrameRateMeter(False)
    ctx.fixed_clock()
    ctx.attach_texture()
    want = set(ids)

    def shot(sid, steps, **extra):
        """Grab ``sid`` if it was asked for."""
        if sid not in want:
            return
        e = ctx.entry(sid, settings=settings_snapshot(), steps=steps, **extra)
        ctx.grab(sid, e)

    def scene_extra(mode_name, **more):
        active = multisystem.active
        return dict(
            hud=bool(hud.initialized),
            mode=mode_name,
            seed=SEED,
            game_type=str(settings.gameplay.game_type),
            ruleset=Global.game.__class__.__name__,
            constraints=constraints_dump(),
            camera=camera_dict(cam.state),
            scene=dump_system(active),
            facts=scene_facts(),
            **more,
        )

    # --- menus ---------------------------------------------------------------------------
    ctx.settle(3)
    shot("M-1", ["Game(offscreen); the menu mode shows `main_menu`", "3 frames"],
         menu="main_menu", hud=False, mode="menu", camera=None, scene=None, facts=scene_facts())

    MenuRegistry.show_menu("settings")
    ctx.settle(3)
    shot("M-3", ["MenuRegistry.show_menu('settings')", "3 frames"], menu="settings", hud=False,
         mode="menu", camera=None, scene=None, facts=scene_facts())

    if "M-4" in want:
        menu = MenuRegistry.get_current_menu()
        first = next(el for el in menu.elements.elements if getattr(el, 'info_button', None))
        info = first.info_button
        pos = Global.render2d.getRelativePoint(NodePath(info), Point3(0, 0, 0))
        menu._display_button_info(first.description, FixedMouse(pos[0], pos[2]))
        ctx.settle(3)
        shot("M-4",
             ["MenuRegistry.show_menu('settings')",
              "BaseMenu._display_button_info(description of the first element, mouse on its "
              "info button), the call DGG.ENTER makes",
              "3 frames"],
             menu="settings", hud=False, mode="menu", camera=None, scene=None,
             facts=scene_facts(),
             tooltip={"element": first.name, "text": first.description,
                      "mouse_render2d": [float(pos[0]), float(pos[2])]})
        menu._destroy_button_info(None)

    MenuRegistry.show_menu("game_setup")
    ctx.settle(3)
    shot("M-2", ["MenuRegistry.show_menu('game_setup')", "3 frames"], menu="game_setup",
         hud=False, mode="menu", camera=None, scene=None, facts=scene_facts())

    if "M-5" in want:
        menu = MenuRegistry.get_current_menu()
        dd = next(el for el in menu.elements.elements if type(el).__name__ == "MenuDropdown")
        dd.dropdown.showPopupMenu()
        ctx.settle(3)
        shot("M-5",
             ["MenuRegistry.show_menu('game_setup')",
              "first MenuDropdown (game type).dropdown.showPopupMenu(), what a click does",
              "3 frames"],
             menu="game_setup", hud=False, mode="menu", camera=None, scene=None,
             facts=scene_facts(), dropdown={"name": dd.name, "options": list(dd.options)})
        dd.dropdown.hidePopupMenu()
        ctx.settle(1)

    if not (want & {"H-1", "H-2", "H-3", "H-4", "O-1", "O-2", "O-3", "O-4", "O-5", "O-6",
                    "O-7", "O-8", "O-9"}):
        return

    # --- enter the game: the compile overlay is shown by Game._enter_game around boop(2) ----
    real_boop = animate_mod.boop

    def capturing_boop(frames=1):
        real_boop(frames)
        if "O-9" in want and not any(e["id"] == "O-9" for e in ctx.entries):
            e = ctx.entry("O-9", settings=settings_snapshot(),
                          steps=["Game._enter_game(): create scene, cue hidden, HUD init, "
                                 "TextOverlay('Compiling simulation code...').show()",
                                 "boop(2) renders 2 frames; this is the capture, before any "
                                 "task ran"],
                          **scene_extra("menu"))
            ctx.grab("O-9", e)

    animate_mod.boop = capturing_boop
    seed_all()
    game._enter_game()
    animate_mod.boop = real_boop
    cam_aim_default = cam.state
    ctx.settle(5)

    aim_steps = ["Game._enter_game() (as `Start Game` does)", "5 frames in aim mode"]
    shot("H-1", aim_steps, **scene_extra("aim", help_shown=False))

    if "H-2" in want:
        Global.base.messenger.send("toggle-help")
        ctx.settle(3)
        shot("H-2", aim_steps + ["messenger 'toggle-help' (key `h`)", "3 frames"],
             **scene_extra("aim", help_shown=True))
        Global.base.messenger.send("toggle-help")
        ctx.settle(2)

    if "H-4" in want:
        constraints = Global.game.shot_constraints
        old = constraints.ball_in_hand
        constraints.ball_in_hand = BallInHandOptions.ANYWHERE
        ctx.settle(8)
        shot("H-4", aim_steps + ["shot_constraints.ball_in_hand = ANYWHERE (the sandbox ruleset "
                                 "of the default settings has it from the start, as H-1 shows)",
                                 "8 frames (the glow animation phase is 8 / 60 s)"],
             **scene_extra("aim", ball_in_hand=str(BallInHandOptions.ANYWHERE),
                           glow_frames=8))
        constraints.ball_in_hand = old
        ctx.settle(2)

    def back_to_aim():
        Global.mode_mgr.change_mode(Mode.aim)
        ctx.settle(2)

    if "O-1" in want:
        Global.mode_mgr.change_mode(Mode.calculate)
        Global.mode_mgr.modes[Mode.calculate].shot_sim_overlay.show()
        ctx.render_only(2)
        shot("O-1", aim_steps + ["change_mode(calculate): its enter() queues the simulation",
                                 "shot_sim_overlay.show() (the task shows it after 0.25 s)",
                                 "2 frames rendered without running tasks"],
             **scene_extra("calculate"))
        tasks.remove("run_simulation")
        back_to_aim()

    if "O-2" in want:
        Global.mode_mgr.change_mode(Mode.purgatory)
        ctx.render_only(2)
        shot("O-2", aim_steps + ["change_mode(purgatory)", "2 frames without tasks"],
             **scene_extra("purgatory"))
        back_to_aim()

    if want & {"O-3", "O-4"}:
        for slot, name in ((1, "7_foot_overhead"), (2, "7_foot_offcenter"), (5, "rack")):
            cam.states[f"save_{slot}"] = camera_states[name]
        saved = {k: v for k, v in sorted(cam.states.items()) if k.startswith("save_")}
        slots = {k: camera_dict(v) for k, v in saved.items()}
        if "O-3" in want:
            Global.mode_mgr.change_mode(Mode.cam_save)
            ctx.render_only(2)
            shot("O-3", aim_steps + ["cam.states: save_1, save_2, save_5 filled",
                                     "change_mode(cam_save)", "2 frames without tasks"],
                 **scene_extra("cam_save", saved_slots=slots))
            back_to_aim()
        if "O-4" in want:
            Global.mode_mgr.change_mode(Mode.cam_load)
            ctx.render_only(2)
            shot("O-4", aim_steps + ["cam.states: save_1, save_2, save_5 filled",
                                     "change_mode(cam_load)", "2 frames without tasks"],
                 **scene_extra("cam_load", saved_slots=slots))
            back_to_aim()

    if "O-6" in want:
        Global.game.shot_constraints.call_shot = True
        Global.mode_mgr.change_mode(Mode.call_shot)
        ctx.settle(3)
        shot("O-6", aim_steps + ["shot_constraints.call_shot = True",
                                 "change_mode(call_shot); 3 frames with tasks"],
             **scene_extra("call_shot", call_shot=True))
        back_to_aim()
        Global.game.shot_constraints.call_shot = False

    if "O-7" in want:
        Global.mode_mgr.change_mode(Mode.ball_in_hand)
        ctx.settle(3)
        shot("O-7", aim_steps + ["change_mode(ball_in_hand); 3 frames with tasks"],
             **scene_extra("ball_in_hand"))
        back_to_aim()

    if "O-8" in want:
        Global.game.shot_constraints.call_shot = True
        Global.mode_mgr.change_mode(Mode.stroke)
        Global.mode_mgr.modes[Mode.stroke].keymap[Action.stroke] = True
        ctx.settle(2)
        shot("O-8", aim_steps + ["shot_constraints.call_shot = True (nothing called)",
                                 "change_mode(stroke); keymap[Action.stroke] = True (key `s`)",
                                 "2 frames with tasks"],
             **scene_extra("stroke", call_shot=True))
        Global.mode_mgr.modes[Mode.stroke].keymap[Action.stroke] = False
        ctx.settle(2)
        Global.game.shot_constraints.call_shot = False
        if Global.mode_mgr.mode != Mode.aim:
            back_to_aim()

    # --- two shots, then the log, then game over ---------------------------------------
    if not (want & {"H-3", "O-5"}):
        return

    def aim_at(target):
        import math

        active = multisystem.active
        cb = active.balls[active.cue.cue_ball_id].xyz
        tb = active.balls[target].xyz
        return math.degrees(math.atan2(tb[1] - cb[1], tb[0] - cb[0]))

    def choose_shot(targets, speeds):
        """The first (target, V0) whose shot pockets an object ball and not the cue ball.

        Tried on a copy of the live system with the cue exactly as the aim mode left it
        (elevation, english), so the real shot that follows repeats the trial.
        """
        from pooltool.evolution import simulate
        from pooltool.ruleset.utils import get_pocketed_ball_ids_during_shot

        active = multisystem.active
        for target in targets:
            if target not in active.balls or active.balls[target].state.s == 4:
                continue
            for V0 in speeds:
                trial = active.copy()
                trial.cue.set_state(phi=aim_at(target) % 360, V0=V0)
                trial.strike()
                simulate(trial, inplace=True)
                potted = get_pocketed_ball_ids_during_shot(trial)
                if potted and "cue" not in potted:
                    return target, V0
        raise AssertionError("no shot pockets a ball")

    def take_shot(targets, speeds):
        """Aim the cue ball at a target ball and play the shot as the keys do."""
        modes = Global.mode_mgr.modes
        active = multisystem.active
        ctx.settle(3)
        target, V0 = choose_shot(targets, speeds)
        taken.append({"target": target, "V0": V0})
        cam.rotate(phi=aim_at(target))
        active.cue.set_state(V0=V0)
        ctx.settle(3)
        # the cue as the aim mode left it when the key is pressed: what the strike uses
        # (theta and the others follow the camera and the balls, so the port plays the
        # same shot only with these)
        c = active.cue
        taken[-1]["cue"] = {"phi": float(c.phi), "theta": float(c.theta), "a": float(c.a),
                            "b": float(c.b), "V0": float(c.V0)}
        modes[Mode.aim].keymap[Action.exec_shot] = True
        steps = 0
        while Global.mode_mgr.mode != Mode.shot:
            import time

            ctx.settle(1)
            time.sleep(0.01)
            steps += 1
            assert steps < 5000, "simulation did not finish"
        ctx.settle(2)
        modes[Mode.shot].keymap[Action.aim] = True
        ctx.settle(2)
        assert Global.mode_mgr.mode == Mode.aim, Global.mode_mgr.mode

    taken: list[dict] = []
    # The system the shots start from. The earlier screens of this run (ball in hand, the
    # overlays) have moved balls on the way, so it is not the rack of H-1; the port starts
    # its game from this and plays the recorded shots.
    before_shots = dump_system(multisystem.active)
    take_shot(["1"], [6.0, 4.0, 8.0])
    take_shot(["2", "3", "5", "6", "7", "8", "9"], [2.0, 3.0, 4.0])
    ctx.settle(2)
    for fade in list(hud.elements[HUDElement.log_win].fades.values()):
        fade.finish()
    ctx.settle(2)
    log_texts = [m["msg"] for m in Global.game.log.msgs if not m["quiet"]]
    shot("H-3", aim_steps + ["twice: the first (target, V0) of a candidate list whose trial shot on a "
                             "copy pockets an object ball is chosen (`shots`); camera phi set "
                             "towards the target, cue.V0 set, 3 frames; aim mode: "
                             "keymap[exec_shot] = True; wait for the simulation; shot mode: "
                             "keymap[aim] = True (key `a`)",
                             "log fades finished; 2 frames"],
         **scene_extra("aim", shots_taken=2, shots=taken, log=log_texts,
                       scene_before_shots=before_shots))

    if "O-5" in want:
        from collections import Counter

        info = Global.game.shot_info
        Global.game.shot_info = attrs.evolve(info, game_over=True,
                                             winner=Global.game.players[0])
        Global.game.score = Counter({Global.game.players[0].name: 3,
                                     Global.game.players[1].name: 1})
        Global.mode_mgr.change_mode(Mode.game_over)
        ctx.settle(3)
        shot("O-5", aim_steps + ["two shots taken (as H-3)",
                                 "shot_info.game_over = True, winner = Player 1; "
                                 "score Player 1: 3, Player 2: 1",
                                 "change_mode(game_over); 3 frames"],
             **scene_extra("game_over", shots_taken=2, shots=taken,
                           scene_before_shots=before_shots,
                           score={p.name: int(Global.game.score[p.name])
                                  for p in Global.game.players}))


# -- viewer (V-1, S-1) ------------------------------------------------------------------


def run_viewer(ctx: Ctx, ids: list[str]) -> None:
    import pooltool.ani.animate as animate_mod
    from pooltool.ani.camera import cam
    from pooltool.ani.globals import Global
    from pooltool.ani.hud import hud
    from pooltool.ani.scene import visual
    from pooltool.evolution import simulate
    from pooltool.system.datatypes import System

    install_fake_mouse()
    viewer = animate_mod.ShotViewer(make_config())
    # show() ends in Global.task_mgr.run(), which blocks until the window closes: take it out.
    Global.task_mgr.run = lambda: None

    seed_all()
    system = System.example()
    simulate(system, inplace=True)
    title = "Press <esc> to continue program execution"
    viewer.show(system, title=title)
    Global.base.setFrameRateMeter(False)
    ctx.fixed_clock()
    ctx.attach_texture()
    playback = visual.playback
    playback.pause()

    for sid, t in (("V-1", 0.0), ("S-1", 0.5)):
        if sid not in ids:
            continue
        playback.seek(t)
        ctx.settle(3)
        e = ctx.entry(
            sid,
            settings=settings_snapshot(),
            hud=bool(hud.initialized),
            mode="shot",
            seed=SEED,
            title=title,
            playback={"t": t, "state": str(playback.state), "duration": playback.duration,
                      "speed": playback.speed, "loop": bool(playback.loop)},
            camera=camera_dict(cam.state),
            scene=dump_system(system),
            facts=scene_facts(),
            steps=["System.example() simulated (np.random.seed(SEED) before)",
                   "ShotViewer(offscreen).show(system, title) with task_mgr.run() disabled",
                   f"playback.pause(); playback.seek({t}); 3 frames"],
        )
        ctx.grab(sid, e)


# -- worker main ------------------------------------------------------------------------


DEFAULT_UPSTREAM_SRC = "D:/Programming/pooltool_RUST_Work/upstream/pooltool-05297116"


def use_upstream_source() -> str:
    """Import pooltool from an extracted upstream checkout instead of the installed wheel.

    The pip-installed wheel of the oracle environment leaves out the ``*_pbr.glb`` models
    (room, floor, tables), which ``physical_based_rendering = true`` loads. The extracted
    checkout at the pinned commit has them (and the same Python code). Set
    ``ORACLE_UPSTREAM_SRC`` to its root (the directory that contains ``pooltool/``).
    """
    src = Path(os.environ.get("ORACLE_UPSTREAM_SRC", DEFAULT_UPSTREAM_SRC))
    if not (src / "pooltool" / "models" / "room" / "room_pbr.glb").exists():
        raise SystemExit(f"ORACLE_UPSTREAM_SRC={src} has no pooltool/models/room/room_pbr.glb")
    sys.dont_write_bytecode = True  # the checkout is read only by convention
    sys.path.insert(0, str(src))
    return "extracted upstream checkout at the pinned commit (ORACLE_UPSTREAM_SRC)"


def worker(group: str, result: Path, ids: list[str]) -> None:
    ctx = Ctx(group)
    source = use_upstream_source() if group == "pbr" else "installed wheel (oracle/.venv)"
    try:
        ctx.settings_reset(GROUP_SETTINGS[group])
        from pooltool.ani.globals import Global  # noqa: F401

        {"scenes": run_scenes, "pbr": run_scenes, "noshader": run_scenes, "shadows": run_scenes,
         "game": run_game,
         "viewer": run_viewer}[group](ctx, ids)
        import pooltool

        meta = {
            "size": list(SIZE),
            "seed": SEED,
            "clock": {"mode": "MNonRealTime", "dt": CLOCK_DT},
            "pooltool": pooltool.__version__,
            "upstream_commit": oracle_env.UPSTREAM_SHA,
            "renderer": renderer_info(),
            "note": "rgb_sha256 and mean_rgb belong to the reference machine's GPU and driver",
        }
        # keep the order of the requested ids
        for e in ctx.entries:
            e["pooltool_source"] = source
        order = {i: n for n, i in enumerate(ids)}
        ctx.entries.sort(key=lambda e: order[e["id"]])
        result.write_text(json.dumps({"meta": meta, "screens": ctx.entries}), encoding="utf-8")
    finally:
        # leave the isolated config at the defaults
        ctx.settings_reset({})
        from pooltool.config import Settings, settings

        with settings.write() as s:
            s.system.show_frame_rate = Settings.default().system.show_frame_rate
    sys.stdout.flush()
    os._exit(0)  # ShowBase teardown can hang or exit with a stray code; the result is written


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--only", nargs="*", help="screen ids (default: all)")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--verify", action="store_true")
    ap.add_argument("--worker")
    ap.add_argument("--result")
    args = ap.parse_args()

    if args.worker:
        worker(args.worker, Path(args.result), args.only or [])
        return 0
    if args.list:
        for r in screen_list():
            print(f"{r['id']:7} {'py ' if r['python'] else '-- '} {r['group']:9} {r['title']}")
        return 0
    if args.check:
        return check()
    if args.verify:
        return verify()

    only = set(args.only) if args.only else None
    if only:
        unknown = only - {r["id"] for r in screen_list()}
        if unknown:
            raise SystemExit(f"unknown screen ids: {sorted(unknown)}")
    results = run_workers(only)
    write_index(results, keep_old=only is not None)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
