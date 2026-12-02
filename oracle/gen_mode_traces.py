"""Mode traces (package O03) -> fixtures/gui/traces/.

Runs the real ``pooltool.ani.animate.Game`` / ``ShotViewer`` with scripted input and a fixed
clock and records, after every frame, the mode machinery, keymaps, camera, cue, HUD, overlays and
playback. One scenario = one process (Panda3D allows one ShowBase per process). Format and the
list of scenarios: ``fixtures/gui/traces/README.md``.

How the real program is driven (everything below is documented in the README of the traces):

* The scene is rendered into an offscreen buffer (``window_type="offscreen"``, 1400x875 like the
  real window). A buffer has no keyboard or mouse, so keys are thrown as Panda events into the
  global event queue (``queueEvent``), exactly what the ButtonThrower does, and the events are
  handled by Panda's own ``eventManager`` task at the start of the next frame. The pointer is a
  scripted position in Panda's units (x, y in [-1, 1], y up) behind an object that answers
  ``hasMouse/getMouseX/getMouseY``. Window focus and size go through a thin proxy of ``base.win``.
* The clock is ``ClockObject.MNonRealTime`` with ``dt = 1/45`` (the frame rate of the game), so
  ``task.time`` and every interval are a function of the frame number. The ``Mouse`` helper
  object (its own ClockObject) and the game log's wall-clock timer are bound to the same clock.
* The "simulation" task chain runs without a thread so the frame at which a shot is ready does
  not depend on how fast the machine is (``sim_delay_frames`` lets a scenario hold it back).
* ``pdb.set_trace`` (key ``i``) is replaced by a recorder.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

import oracle_env  # noqa: F401  (isolation check, must stay before any pooltool import)

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
OUT_SUB = Path("gui") / "traces"

DT = 1.0 / 45.0
MOUSE_READ_STEP = 1e-5
FORMAT_VERSION = 1

# ----------------------------------------------------------------------------------------------
# Script builder
# ----------------------------------------------------------------------------------------------


class Script:
    """Builds the per-frame input of a scenario.

    ``frame`` is the number of the next ``taskMgr.step()``. Everything added before a step is
    applied before it. Events are Panda event names (``n``, ``escape``, ``space-up``, ``mouse1``).
    """

    def __init__(self) -> None:
        self.frame = 0
        self.items: dict[int, dict[str, Any]] = {}

    def _at(self) -> dict[str, Any]:
        return self.items.setdefault(self.frame, {})

    def wait(self, n: int = 1) -> Script:
        self.frame += n
        return self

    def ev(self, *names: str) -> Script:
        self._at().setdefault("events", []).extend(names)
        return self

    def hold(self, key: str, frames: int, then_wait: int = 1) -> Script:
        """Press ``key`` now, release it ``frames`` frames later."""
        self.ev(key)
        self.wait(frames)
        self.ev(key + "-up")
        self.wait(then_wait)
        return self

    def tap(self, key: str, then_wait: int = 1) -> Script:
        """Press and release in the same frame (a very short key press)."""
        self.ev(key, key + "-up")
        self.wait(then_wait)
        return self

    def mouse(self, x: float, y: float) -> Script:
        self._at()["mouse"] = [x, y]
        return self

    def path(self, points: list[tuple[float, float]], per_frame: int = 1) -> Script:
        """One pointer position per frame (``per_frame`` frames each)."""
        for x, y in points:
            self.mouse(x, y)
            self.wait(per_frame)
        return self

    def slide(self, x0: float, y0: float, x1: float, y1: float, n: int) -> Script:
        """Move the pointer in a straight line, ``n`` frames, one position per frame."""
        for i in range(1, n + 1):
            self.mouse(x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n)
            self.wait(1)
        return self

    def focus(self, value: bool) -> Script:
        self._at()["focus"] = value
        self._at().setdefault("events", []).append("window-event")
        return self

    def resize(self, w: int, h: int) -> Script:
        self._at()["resize"] = [w, h]
        self._at().setdefault("events", []).append("window-event")
        return self

    def gui(self, op: str, target: str, value: Any = None) -> Script:
        d = {"op": op, "target": target}
        if value is not None:
            d["value"] = value
        self._at().setdefault("gui", []).append(d)
        return self

    def finish(self) -> list[dict[str, Any]]:
        return [dict(f=f, **v) for f, v in sorted(self.items.items())]


class Scenario:
    def __init__(
        self,
        name: str,
        kind: str,
        description: str,
        script: Script,
        frames: int | None,
        settings: dict[str, dict[str, Any]] | None = None,
        setup: str | None = None,
        sim_delay_frames: int = 0,
        covers: list[str] | None = None,
    ) -> None:
        self.name = name
        self.kind = kind  # "game" or "viewer"
        self.description = description
        self.script = script
        self.frames = frames if frames is not None else script.frame + 4
        self.settings = settings or {}
        self.setup = setup
        self.sim_delay_frames = sim_delay_frames
        self.covers = covers or []


# ----------------------------------------------------------------------------------------------
# Coverage of port/keys.md
# ----------------------------------------------------------------------------------------------

KEY_NAME = re.compile(
    r"^(?:[a-z0-9]|escape|space|enter|arrow_up|arrow_down|arrow_left|arrow_right|mouse1|wheel_up|wheel_down)"
    r"(?:-up|-down|-repeat)?$"
)


def keys_md_rows(path: Path) -> list[dict[str, Any]]:
    """The binding rows of port/keys.md B.1 as {id, mode, input, tokens}."""
    rows = []
    in_b1 = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("## B.1"):
            in_b1 = True
            continue
        if line.startswith("## B.2"):
            break
        if not in_b1 or not line.startswith("|"):
            continue
        cells = [x.strip() for x in line.strip().strip("|").split("|")]
        if len(cells) < 2 or cells[0] in ("Mode", "---") or set(cells[0]) <= {"-"}:
            continue
        mode, inp = cells[0], cells[1]
        tokens = []
        for tok in re.findall(r"`([^`]+)`", inp):
            tok = tok.strip()
            if KEY_NAME.match(tok):
                tokens.append(tok)
        rows.append({"mode": mode, "input": inp, "tokens": tokens})
    return rows


def row_id(i: int, row: dict[str, Any]) -> str:
    return f"{i:03d} {row['mode']} | {row['input']}"


def mode_matches(row_mode: str, mode: str, view_only: bool) -> bool:
    """Does a row of keys.md apply to ``mode`` (``view_only`` only matters for shot)?"""
    base = row_mode.split(" (")[0].strip()
    if base == "every mode with `shared_task`":
        return mode not in ("menu", "game_over")
    if row_mode == "shot (normal)":
        return mode == "shot" and not view_only
    if row_mode == "shot (view_only)":
        return mode == "shot" and view_only
    if row_mode.startswith("aim, view"):
        return mode in ("aim", "view")
    return base == mode


# Rows without any key token are covered by an explicit tag the scenarios claim (and the harness
# verifies that the situation really occurred): see TAGS.
TAGS = {
    "menu mouse hover/click": "gui events on menu widgets were sent",
    "aim mouse move": "mouse moved in aim",
    "view mouse move": "mouse moved in view",
    "stroke mouse dy": "mouse moved in stroke",
    "shot mouse move": "mouse moved in shot",
    "window focus loss": "focus lost in a non-menu, non-purgatory mode",
    "quit flag": "quit flag handled by shared_task",
}


# ----------------------------------------------------------------------------------------------
# The harness (runs inside the scenario process)
# ----------------------------------------------------------------------------------------------


_MISSING = object()


def flatten(d: dict[str, Any], prefix: str = "") -> dict[str, Any]:
    """Dotted paths -> leaves. Dicts are expanded, everything else (lists, scalars) is a leaf."""
    out: dict[str, Any] = {}
    for k, v in d.items():
        p = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict) and v:
            out.update(flatten(v, p))
        else:
            out[p] = v
    return out


def _f(x: float) -> float:
    """Python float of an f32/f64 value, as is (JSON keeps the shortest repr)."""
    return float(x)


def _vec(v: Any) -> list[float]:
    return [_f(x) for x in v]


class FakeWatcher:
    """What pooltool's ``Mouse`` needs from ``base.mouseWatcherNode``."""

    def __init__(self) -> None:
        self.x = 0.0
        self.y = 0.0

    def hasMouse(self) -> bool:  # noqa: N802
        return True

    def getMouseX(self) -> float:  # noqa: N802
        return self.x

    def getMouseY(self) -> float:  # noqa: N802
        return self.y

    def getMouse(self):  # noqa: N802
        from panda3d.core import LPoint2f

        return LPoint2f(self.x, self.y)


class FakeParam:
    """Stands in for a MouseWatcherParameter (hover info reads ``getMouse``)."""

    def __init__(self, watcher: FakeWatcher) -> None:
        self.watcher = watcher

    def getMouse(self):  # noqa: N802
        return self.watcher.getMouse()


class FakeWin:
    """Thin proxy of the offscreen buffer that answers the window questions pooltool asks."""

    def __init__(self, real: Any, harness: Harness) -> None:
        object.__setattr__(self, "_real", real)
        object.__setattr__(self, "_h", harness)

    def __getattr__(self, name: str) -> Any:
        return getattr(object.__getattribute__(self, "_real"), name)

    def get_properties(self):
        from panda3d.core import WindowProperties

        h = object.__getattribute__(self, "_h")
        p = WindowProperties()
        p.setOpen(True)
        p.setForeground(h.foreground)
        p.setSize(h.win_size[0], h.win_size[1])
        return p

    getProperties = get_properties  # noqa: N815

    def getXSize(self) -> int:  # noqa: N802
        return object.__getattribute__(self, "_h").win_size[0]

    def getYSize(self) -> int:  # noqa: N802
        return object.__getattribute__(self, "_h").win_size[1]

    get_x_size = getXSize
    get_y_size = getYSize

    def requestProperties(self, props: Any) -> None:  # noqa: N802
        h = object.__getattribute__(self, "_h")
        req: dict[str, Any] = {}
        if props.hasSize():
            size = [int(props.getXSize()), int(props.getYSize())]
            req["size"] = size
            h.pending_size = size
        if props.hasCursorHidden():
            req["cursor_hidden"] = bool(props.getCursorHidden())
            h.cursor_hidden = bool(props.getCursorHidden())
        if props.hasMouseMode():
            req["mouse_mode"] = int(props.getMouseMode())
            h.mouse_mode = {0: "absolute", 1: "relative", 2: "confined"}.get(
                int(props.getMouseMode()), str(int(props.getMouseMode()))
            )
        h.window_requests.append(req)

    request_properties = requestProperties


class Harness:
    def __init__(self, scenario: Scenario, out_dir: Path) -> None:
        self.scenario = scenario
        self.out_dir = out_dir
        self.foreground = True
        self.win_size = [1400, 875]
        self.pending_size: list[int] | None = None
        self.cursor_hidden = False
        self.mouse_mode = "absolute"
        self.window_requests: list[dict[str, Any]] = []
        self.watcher = FakeWatcher()
        self.mouse_reads = 0
        self.window_event_due = False
        self.last_mode_name = "none"
        self.introspect_calls = 0
        self.observed: set[tuple[str, str]] = set()
        self.tags: set[str] = set()
        self.exited = False
        self.stopped = False
        self.exception: str | None = None
        self.baseline: set[str] = set()

    # ---- environment -----------------------------------------------------------------------

    def patch_world(self) -> None:
        import datetime
        import random

        import numpy as np
        import pooltool.ani.animate as animate
        import pooltool.ani.modes.datatypes as mdt
        import pooltool.ani.mouse as pmouse
        import pooltool.utils as putils
        from direct.showbase.ShowBase import ShowBase
        from panda3d.core import ClockObject, GraphicsBuffer, GraphicsWindow, loadPrcFileData

        loadPrcFileData("", "audio-library-name null")
        random.seed(20260101)
        np.random.seed(20260101)

        harness = self

        # 1. A buffer counts as a window for mouse setup; the Mouse reads the scripted watcher.
        animate.GraphicsWindow = (GraphicsWindow, GraphicsBuffer)

        def mouse_init(self_m: Any) -> None:
            from pooltool.ani.globals import Global

            Global.base.disableMouse()
            self_m.mouse = harness.watcher
            self_m.touch()
            self_m.initialized = True

        pmouse.Mouse.init = mouse_init

        # 2. The mouse's own ClockObject follows the fixed clock (its dt is what stroke uses).
        def mouse_time(self_m: Any) -> float:
            # The real helper clock is the wall clock: two readings in one frame differ by a few
            # microseconds, which is what keeps ``dx / dt`` of the first stroke frame finite.
            # Model: frame time plus MOUSE_READ_STEP for every reading since the frame began.
            harness.mouse_reads += 1
            return ClockObject.getGlobalClock().getFrameTime() + harness.mouse_reads * MOUSE_READ_STEP

        pmouse.Mouse.getRealTime = mouse_time
        pmouse.Mouse.getDt = lambda self_m: 0.0

        # 3. The game log's wall-clock timer follows the fixed clock too.
        epoch = datetime.datetime(2000, 1, 1, tzinfo=datetime.timezone.utc)
        putils.Timer.timestamp = lambda self_t: epoch + datetime.timedelta(
            seconds=ClockObject.getGlobalClock().getFrameTime()
        )

        # 3b. The stroke is timed with a ClockObject of its own (wall clock); it follows the frames.
        import pooltool.objects.cue.render as cue_render

        class StrokeClock:
            def __init__(self_s) -> None:
                self_s.t0 = 0.0

            def reset(self_s) -> None:
                self_s.t0 = ClockObject.getGlobalClock().getFrameTime()

            def getRealTime(self_s) -> float:  # noqa: N802
                return ClockObject.getGlobalClock().getFrameTime() - self_s.t0

        orig_cue_init = cue_render.CueRender.__init__

        def cue_init(self_c: Any, *a: Any, **k: Any) -> None:
            orig_cue_init(self_c, *a, **k)
            self_c.stroke_clock = StrokeClock()

        cue_render.CueRender.__init__ = cue_init

        # 4. Key "i": pdb is replaced by a recorder.
        class _Pdb:
            @staticmethod
            def set_trace() -> None:
                harness.introspect_calls += 1

        mdt.pdb = _Pdb

        # 5. closeWindow gets the real window, not the proxy.
        orig_close = ShowBase.closeWindow

        def close_window(self_b: Any, win: Any, *a: Any, **k: Any) -> Any:
            was_main = win is self_b.win
            if isinstance(win, FakeWin):
                win = object.__getattribute__(win, "_real")
            result = orig_close(self_b, win, *a, **k)
            if was_main:
                self_b.win = None
            return result

        ShowBase.closeWindow = close_window

        # 5b. The proxy goes in once simplepbr has taken the real window (init_modes comes right
        # after it in Interface.__init__ and before the first mode, whose enter() touches the
        # cursor through base.win).
        orig_init_modes = mdt.ModeManager.init_modes

        def init_modes(self_m: Any) -> None:
            harness.install_win()
            orig_init_modes(self_m)

        mdt.ModeManager.init_modes = init_modes

        # 6. Fixed clock. pooltool asks for MLimited and a frame rate (Interface.__init__, the
        # frame rate setting, purgatory); those requests go to a recorder, the real clock keeps
        # running at one frame = 1/45 s.
        from pooltool.ani.globals import Global

        clock = ClockObject.getGlobalClock()
        clock.setMode(ClockObject.MNonRealTime)
        clock.setDt(DT)
        clock.reset()  # frame time 0.0; every task started later is relative to it
        self.clock = clock
        self.clock_requests: dict[str, Any] = {"mode": None, "frame_rate": None}

        class ClockProxy:
            def setMode(self_c, mode: Any) -> None:  # noqa: N802
                harness.clock_requests["mode"] = {
                    ClockObject.MNormal: "normal", ClockObject.MNonRealTime: "non_real_time",
                    ClockObject.MLimited: "limited",
                }.get(mode, str(mode))

            def setFrameRate(self_c, rate: float) -> None:  # noqa: N802
                harness.clock_requests["frame_rate"] = float(rate)

            def __getattr__(self_c, name: str) -> Any:
                return getattr(clock, name)

        Global.clock = ClockProxy()

    def apply_settings(self) -> None:
        """Every scenario starts from the default settings plus its own overrides.

        ``settings`` is a proxy that reads the YAML file in the (isolated) home on every access,
        so the values go through ``settings.write()``."""
        from pooltool.config import GameplayConfig, GraphicsConfig, SystemConfig, settings
        from pooltool.game.datatypes import GameType
        from pooltool.objects.table.collection import TableName

        # One settings file per scenario: scenario processes run side by side and the proxy
        # re-reads its file on every access.
        own = Path.home() / ".config" / f"pooltool_o03_{self.scenario.name}" / "general.yaml"
        own.parent.mkdir(parents=True, exist_ok=True)
        if own.exists():
            own.unlink()
        settings.path = own
        settings._valid_cache = False
        with settings.write() as s:
            s.graphics = GraphicsConfig()
            s.gameplay = GameplayConfig()
            s.system = SystemConfig()
            for cat, values in self.scenario.settings.items():
                obj = getattr(s, cat)
                for k, v in values.items():
                    if k == "game_type":
                        v = GameType(v)
                    elif k == "table_name":
                        v = TableName(v)
                    setattr(obj, k, v)

    # ---- scenario construction -------------------------------------------------------------

    def build(self) -> None:
        from panda3d.core import loadPrcFileData  # noqa: F401
        from pooltool.ani.animate import DEFAULT_FBF_CONFIG, Game, ShotViewer
        from pooltool.ani.globals import Global

        self.patch_world()
        self.apply_settings()
        self.Global = Global

        if self.scenario.kind == "game":
            self.gui = Game(DEFAULT_FBF_CONFIG)
            self.gui.start = lambda: None
            # No thread for the simulation chain (deterministic frame count).
            Global.task_mgr.setupTaskChain("simulation", numThreads=0)
            if self.scenario.sim_delay_frames:
                self.delay_simulation(self.scenario.sim_delay_frames)
            self.baseline = set(Global.base.messenger.get_events())
            if self.scenario.setup:
                getattr(self, "setup_" + self.scenario.setup)()
        else:
            self.gui = ShotViewer(DEFAULT_FBF_CONFIG)
            orig_start = ShotViewer._start

            def start(self_v: Any) -> None:
                orig_start(self_v)
                self.install_win()

            ShotViewer._start = start
            self.gui.stop_called = False
            self.baseline = set(Global.base.messenger.get_events())

    def install_win(self) -> None:
        base = self.Global.base
        if not isinstance(base.win, FakeWin):
            base.win = FakeWin(base.win, self)
        self.win_size = [int(base.win.getXSize()), int(base.win.getYSize())]

    def delay_simulation(self, frames: int) -> None:
        from pooltool.ani.modes.calculate import CalculateMode

        orig = CalculateMode.run_simulation

        def run_simulation(self_c: Any, system: Any, task: Any) -> Any:
            if task.time < frames * DT - 1e-9:
                return task.cont
            return orig(self_c, system, task)

        CalculateMode.run_simulation = run_simulation

    # ---- initial conditions that the Game builds from settings (see README) -----------------

    def setup_game_over(self) -> None:
        """Nine ball, rules enforced, only the cue ball and the 9 ball; the 9 is pottable."""
        import numpy as np
        from pooltool.game.datatypes import GameType
        from pooltool.layouts import get_rack
        from pooltool.objects.cue.datatypes import Cue
        from pooltool.objects.table.collection import prebuilt_specs
        from pooltool.objects.table.datatypes import Table
        from pooltool.ruleset import get_ruleset
        from pooltool.ruleset.datatypes import Player
        from pooltool.system.datatypes import System

        game = get_ruleset(GameType.NINEBALL, enforce_rules=True)()
        game.players = [Player("Player 1"), Player("Player 2")]
        table = Table.from_table_specs(prebuilt_specs(self.gui_table_name()))
        balls = get_rack(GameType.NINEBALL, table, ball_params=None, ballset=None, spacing_factor=1e-3)
        keep = {"cue", "9"}
        balls = {k: v for k, v in balls.items() if k in keep}
        geo = game_over_geometry()
        R = geo["R"]
        balls["9"].state.rvw[0] = [geo["nine"][0], geo["nine"][1], R]
        balls["cue"].state.rvw[0] = [geo["cue"][0], geo["cue"][1], R]
        cue = Cue.from_game_type(GameType.NINEBALL)
        cue.cue_ball_id = game.shot_constraints.cueball(balls)
        shot = System(table=table, balls=balls, cue=cue)
        self.gui.attach_system(shot)
        self.gui.attach_ruleset(game)
        self.setup_info = {
            "game_type": "Nine Ball",
            "enforce_rules": True,
            "balls": {k: [float(v.state.rvw[0][0]), float(v.state.rvw[0][1])] for k, v in balls.items()},
            "aim_phi_deg": geo["phi"],
        }

    def gui_table_name(self) -> Any:
        from pooltool.config import settings

        return settings.gameplay.table_name

    # ---- inputs ----------------------------------------------------------------------------

    def queue_event(self, name: str) -> None:
        from panda3d.core import Event, EventQueue

        EventQueue.getGlobalEventQueue().queueEvent(Event(name))

    def find_menu_item(self, target: str) -> Any:
        from pooltool.ani.menu import MenuRegistry
        from pooltool.ani.menu._datatypes import (
            MenuBackButton,
            MenuButton,
            MenuCheckbox,
            MenuDropdown,
            MenuInput,
        )

        menu = MenuRegistry.get_current_menu()
        assert menu is not None, "no menu is shown"
        for el in menu.elements.elements:
            if isinstance(el, MenuButton):
                if target == el.text:
                    return el, el.button
                if target == "info:" + el.text and el.info_button is not None:
                    return el, el.info_button
            elif isinstance(el, MenuBackButton) and target == "back":
                return el, el.button
            elif isinstance(el, (MenuCheckbox, MenuDropdown, MenuInput)):
                name = getattr(el, "name", None) or getattr(el, "text", None)
                if target == name:
                    widget = getattr(el, "checkbox", None) or getattr(el, "dropdown", None) or getattr(el, "direct_entry", None)
                    return el, widget
                if target == "info:" + str(name) and getattr(el, "info_button", None) is not None:
                    return el, el.info_button
        raise KeyError(f"menu item {target!r} not found")

    def do_gui(self, item: dict[str, Any]) -> dict[str, Any]:
        """One scripted widget interaction (what the MouseWatcher would have caused).

        A buffer has no MouseWatcher, so the C++ part of the pointer handling is replayed here:
        the PGItem state (``rollover``, ``depressed``) is set and the events the item would throw
        (``enter-<id>``, ``within-<id>``, ``press-mouse1-<id>``, ``click-mouse1-<id>``, ...) are
        sent. The Python handlers of pooltool and DirectGui then run unchanged. The parameter that
        comes with the events is a stand-in whose pointer position is the scripted one."""
        from panda3d.core import MouseButton

        op, target = item["op"], item["target"]
        rec = {"op": op, "target": target}
        param = FakeParam(self.watcher)
        if target.startswith("slot:"):
            mode = self.Global.mode_mgr.modes[self.Global.mode_mgr.mode]
            overlay = getattr(mode, "cam_save_slots", None) or getattr(mode, "cam_load_slots")
            buttons = [c.node() for c in overlay.titleMenu.getChildren() if type(c.node()).__name__ == "PGButton"]
            gi = buttons[int(target.split(":")[1]) - 1]
            widget = None
        else:
            el, widget = self.find_menu_item(target)
            gi = widget.guiItem
        b1 = MouseButton.one()
        if op in ("enter", "within"):
            gi.setState(2)
            self.send_now(gi.getEnterEvent(), [param])
            self.send_now(gi.getWithinEvent(), [param])
        elif op in ("exit", "without"):
            gi.setState(0)
            self.send_now(gi.getExitEvent(), [param])
            self.send_now(gi.getWithoutEvent(), [param])
        elif op == "click":
            gi.setState(2)
            self.send_now(gi.getEnterEvent(), [param])
            self.send_now(gi.getWithinEvent(), [param])
            gi.setState(1)
            self.send_now(gi.getPressEvent(b1), [param])
            gi.setState(2)
            self.send_now(gi.getReleaseEvent(b1), [param])
            self.send_now(gi.getClickEvent(b1), [param])
        elif op == "select":
            names = [str(x) for x in widget["items"]]
            widget.set(names.index(item["value"]))
            rec["value"] = item["value"]
        elif op == "focus":
            widget["focus"] = bool(item.get("value", True))
        elif op == "set_text":
            widget.set(str(item["value"]))
            rec["value"] = str(item["value"])
        elif op == "commit":
            from panda3d.core import KeyboardButton

            self.send_now(gi.getAcceptEvent(KeyboardButton.enter()), [param])
        else:
            raise ValueError(op)
        self.tags.add("menu mouse hover/click")
        return rec

    def queue_param_event(self, name: str) -> None:
        # Handlers of the widget events take the parameter as their last argument.
        self.send_now(name, [FakeParam(self.watcher)])

    def send_now(self, name: str, args: list[Any]) -> None:
        self.Global.base.messenger.send(name, args)

    def apply_inputs(self, f: int, inp: dict[str, Any]) -> dict[str, Any]:
        rec: dict[str, Any] = {}
        mode_before = self.mode_name()
        if "mouse" in inp:
            self.watcher.x, self.watcher.y = inp["mouse"]
            if mode_before in ("aim", "view", "stroke", "shot", "calculate"):
                self.tags.add(f"{mode_before} mouse move" if mode_before != "stroke" else "stroke mouse dy")
        if "focus" in inp:
            self.foreground = bool(inp["focus"])
            if not self.foreground and mode_before not in ("menu", "purgatory"):
                self.tags.add("window focus loss")
        if "resize" in inp:
            self.win_size = list(inp["resize"])
        gui_recs = []
        for g in inp.get("gui", []):
            gui_recs.append(self.do_gui(g))
        if gui_recs:
            rec["gui"] = gui_recs
        for name in inp.get("events", []):
            if name == "window-event":
                # Thrown by the window with the window as its parameter.
                self.send_now(name, [self.Global.base.win])
                continue
            self.queue_event(name)
            g = self.Global.game
            if name == "escape" and g is not None and getattr(getattr(g, "shot_info", None), "game_over", False):
                self.tags.add("game_over escape")
            self.observed.add((mode_before + ("(view_only)" if self.is_view_only() else ""), name))
        return rec

    # ---- state -----------------------------------------------------------------------------

    def mode_name(self) -> str:
        m = self.Global.mode_mgr.mode
        return str(m) if m is not None else "none"

    def is_view_only(self) -> bool:
        from pooltool.ani.modes import Mode

        mgr = self.Global.mode_mgr
        try:
            return bool(mgr.modes[Mode.shot].view_only) and mgr.mode == Mode.shot
        except Exception:
            return False

    def snapshot(self, f: int, extra: dict[str, Any]) -> dict[str, Any]:
        G = self.Global
        mgr = G.mode_mgr
        s: dict[str, Any] = {}
        s["f"] = f
        s["t"] = _f(G.clock.getFrameTime())
        s["clock_request"] = dict(self.clock_requests)
        s["mode"] = self.mode_name()
        s["last_mode"] = str(mgr.last_mode) if mgr.last_mode is not None else None
        s["stroked_from"] = str(mgr.mode_stroked_from) if mgr.mode_stroked_from is not None else None
        if mgr.mode is not None:
            s["keymap"] = {str(k): bool(v) for k, v in mgr.get_keymap().items()}
        else:
            s["keymap"] = None
        s["tasks"] = sorted({t.name for t in G.task_mgr.getAllTasks()})
        s["events"] = self.events_list()
        s["mouse"] = {
            "x": self.watcher.x,
            "y": self.watcher.y,
            "mode": self.mouse_mode,
            "cursor_hidden": self.cursor_hidden,
        }
        s["window"] = {"foreground": self.foreground, "size": list(self.win_size)}
        if self.window_requests:
            extra["window_requests"] = list(self.window_requests)
            self.window_requests.clear()
        s["camera"] = self.camera_state()
        s["scene"] = self.scene_state()
        s["game"] = self.game_state()
        s["hud"] = self.hud_state()
        s["ui2d"] = self.ui2d()
        s["introspect_calls"] = self.introspect_calls
        try:
            from pooltool.ani.modes import Mode

            s["shot_view_only"] = bool(mgr.modes[Mode.shot].view_only)
        except Exception:
            pass
        if self.last_mode_name not in ("menu", "none") and s["mode"] == "menu":
            self.tags.add("quit flag")
        self.last_mode_name = s["mode"]
        s.update(extra)
        return s

    def events_list(self) -> list[str]:
        names = []
        for e in self.Global.base.messenger.get_events():
            if KEY_NAME.match(e) or e in ("close-scene", "toggle-help", "enter-game", "stop", "window-event"):
                names.append(e)
        return sorted(names)

    def camera_state(self) -> Any:
        from pooltool.ani.camera import cam

        if not getattr(cam, "fixated", False):
            return None
        return {
            "pos": _vec(cam.node.getPos()),
            "hpr": _vec(cam.node.getHpr()),
            "fix_pos": _vec(cam.fixation.getPos()),
            "fix_hpr": _vec(cam.fixation.getHpr()),
            "phi": _f(cam.phi),
            "theta": _f(cam.theta),
            "saved": sorted(cam.states.keys()),
            "last_saved": cam.last_state,
        }

    def scene_state(self) -> Any:
        from pooltool.ani.collision import cue_avoid
        from pooltool.ani.scene import visual
        from pooltool.system.datatypes import multisystem

        if not visual.systems or not len(multisystem):
            return {"rendered": False, "systems": len(multisystem)}
        out: dict[str, Any] = {"rendered": True}
        out["systems"] = len(multisystem)
        out["active_index"] = multisystem.active_index
        out["simulated"] = [bool(s.simulated) for s in multisystem]
        out["parallel"] = bool(visual.is_parallel_mode)
        out["playback_speed"] = _f(visual.playback_speed)
        cue = visual.cue
        sc = multisystem.active.cue
        out["cue_system"] = {
            "V0": _f(sc.V0), "phi": _f(sc.phi), "theta": _f(sc.theta), "a": _f(sc.a), "b": _f(sc.b),
            "cue_ball_id": sc.cue_ball_id,
        }
        try:
            V0, phi, theta, a, b, ball_id = cue.get_render_state()
            rs = {"V0": _f(V0), "phi": _f(phi), "theta": _f(theta), "a": _f(a), "b": _f(b), "ball": ball_id}
        except Exception as e:  # noqa: BLE001
            rs = {"error": type(e).__name__}
        out["cue_render"] = rs
        out["cue_visible"] = bool(cue.visible)
        try:
            stick = cue.get_node("cue_stick")
            focus = cue.get_node("cue_stick_focus")
            out["cue_nodes"] = {
                "stick_pos": _vec(stick.getPos()),
                "focus_pos": _vec(focus.getPos()),
                "focus_hpr": _vec(focus.getHpr()),
            }
        except Exception:
            out["cue_nodes"] = None
        out["min_theta"] = _f(cue_avoid.min_theta)
        cb = visual.balls.get(sc.cue_ball_id)
        if cb is not None:
            out["cue_ball_pos"] = _vec(cb.get_node("pos").getPos())
        if self.mode_name() != "shot":
            out["balls"] = {
                bid: _vec(br.get_node("pos").getPos()) + [_f(br.get_node("pos").getScale()[0])]
                for bid, br in visual.balls.items()
            }
        pb = visual.playback
        if pb is not None:
            out["playback"] = {
                "state": str(pb.state), "t": _f(pb.t), "speed": _f(pb.speed), "loop": bool(pb.loop),
                "start": _f(pb.start), "duration": _f(pb.duration), "finished": bool(pb.finished),
            }
        else:
            out["playback"] = None
        # Mode-internal numbers that the port has to reproduce.
        mm = self.Global.mode_mgr
        modes = mm.modes or {}
        for name in ("aim", "view"):
            md = modes.get(name)
            if md is not None:
                out.setdefault("magnet", {})[name] = bool(md.magnet_theta)
        return out

    def game_state(self) -> Any:
        g = self.Global.game
        if g is None:
            return None
        out: dict[str, Any] = {"ruleset": type(g).__name__}

        def part(name: str, fn: Any) -> None:
            try:
                out[name] = fn()
            except Exception as e:  # noqa: BLE001
                out[name] = {"error": type(e).__name__}

        part("players", lambda: [p.name for p in g.players])
        part("active_idx", lambda: int(g.active_idx))
        part("score", lambda: {k: int(v) for k, v in g.score.items()})

        def constraints() -> Any:
            sc = g.shot_constraints
            return {
                "ball_in_hand": str(sc.ball_in_hand),
                "movable": None if sc.movable is None else list(sc.movable),
                "hittable": list(sc.hittable),
                "call_shot": bool(sc.call_shot),
                "ball_call": sc.ball_call,
                "pocket_call": sc.pocket_call,
                "can_shoot": bool(sc.can_shoot()),
            }

        part("constraints", constraints)

        def shot_info() -> Any:
            si = getattr(g, "shot_info", None)
            if si is None:
                return None
            return {
                "legal": bool(si.legal), "turn_over": bool(si.turn_over), "game_over": bool(si.game_over),
                "winner": None if si.winner is None else si.winner.name, "reason": str(si.reason),
            }

        part("shot_info", shot_info)
        part("log", lambda: [m["msg"] for m in g.log.msgs])
        return out

    def hud_state(self) -> Any:
        from pooltool.ani.hud import HUDElement, hud

        if not hud.initialized:
            return {"initialized": False}
        el = hud.elements
        out: dict[str, Any] = {"initialized": True}
        out["english_text"] = el[HUDElement.english].text.getText()
        out["english_cross"] = _vec(el[HUDElement.english].crosshairs.getPos())
        out["english_tip"] = {
            "pos": _vec(el[HUDElement.english].tip_circle.getPos()),
            "scale": _vec(el[HUDElement.english].tip_circle.getScale()),
        }
        out["jack_text"] = el[HUDElement.jack].text.getText()
        out["jack_r"] = _f(el[HUDElement.jack].rotational_point.getR())
        out["power_text"] = el[HUDElement.power].text.getText()
        out["power_fg_scale"] = _f(el[HUDElement.power].fg.getScale()[0])
        out["help_node_hidden"] = bool(el[HUDElement.help_text].help_node.is_hidden())
        out["help_hint_hidden"] = bool(el[HUDElement.help_text].help_hint.is_hidden())
        out["bih_visible"] = bool(el[HUDElement.ball_in_hand].visible)
        return out

    # The visible 2D scene: texts, widgets and images under render2d, in scene-graph order.
    def ui2d(self) -> dict[str, Any]:
        from panda3d.core import GeomNode, PGItem, TextNode

        G = self.Global
        out: list[Any] = []

        def num(v: float) -> float:
            return float(v)

        def visit(np_: Any, depth: int) -> None:
            for child in np_.getChildren():
                if child.isHidden():
                    continue
                n = child.node()
                pos = child.getPos(G.render2d)
                if isinstance(n, TextNode):
                    txt = n.getText()
                    if txt:
                        # OnscreenText keeps its position and scale in the TextNode's own
                        # transform, not on the NodePath.
                        m = n.getTransform() * child.getMat(G.render2d)
                        col = n.getTextColor()
                        out.append(["t", txt, num(m.getCell(3, 0)), num(m.getCell(3, 2)),
                                    num(m.getRow3(0).length()), num(m.getRow3(2).length()),
                                    [num(c) for c in col], num(child.getColorScale()[3])])
                    continue
                if isinstance(n, PGItem):
                    st = n.getState()
                    fr = n.getFrame()
                    out.append(["g", type(n).__name__, child.getName(), int(st),
                                [num(x) for x in fr], num(pos[0]), num(pos[2])])
                    try:
                        visit(n.getStateDef(st), depth + 1)
                    except Exception:
                        pass
                elif isinstance(n, GeomNode):
                    tex = None
                    try:
                        from panda3d.core import ColorAttrib, TextureAttrib

                        st = n.getGeomState(0) if n.getNumGeoms() else None
                        ta = child.getState().getAttrib(TextureAttrib) or (st.getAttrib(TextureAttrib) if st else None)
                        if ta is not None and ta.getTexture() is not None:
                            tex = os.path.basename(ta.getTexture().getFullpath().getBasename())
                        color = None
                        ca = child.getState().getAttrib(ColorAttrib) or (st.getAttrib(ColorAttrib) if st else None)
                        if ca is not None and ca.getColorType() == ColorAttrib.TFlat:
                            color = [num(x) for x in ca.getColor()]
                    except Exception:
                        color = None
                    sc = child.getScale(G.render2d)
                    out.append(["i", child.getName(), tex, color, num(pos[0]), num(pos[2]), num(sc[0]), num(sc[2]),
                                num(child.getColorScale()[3])])
                visit(child, depth + 1)

        visit(G.render2d, 0)
        keyed: dict[str, Any] = {}
        seen: dict[str, int] = {}
        for e in out:
            label = e[1] if e[0] == "t" else e[2] if e[0] == "g" else e[1]
            base = f"{e[0]}/{label}"
            k = seen.get(base, 0)
            seen[base] = k + 1
            keyed[f"{base}/{k}"] = e[2:] if e[0] == "t" else e
        return keyed

    # ---- the run ---------------------------------------------------------------------------

    def run(self) -> dict[str, Any]:
        sc = self.scenario
        self.build()
        G = self.Global
        inputs = {d["f"]: d for d in sc.script.finish()}
        frames: list[dict[str, Any]] = []
        prev: dict[str, Any] = {}

        if sc.kind == "viewer":
            self.run_viewer(inputs, frames)
        else:
            for f in range(sc.frames):
                extra = {}
                stop = self.step(extra, f, inputs.get(f))
                frames.append(self.snapshot_delta(f, extra, prev))
                prev = frames[-1]["_full"]
                if stop:
                    break
        return self.finish(frames, inputs)

    def step(self, extra: dict[str, Any], f: int = 0, inp: dict[str, Any] | None = None) -> bool:
        G = self.Global
        if not os.environ.get("O03_RENDER"):
            # Nothing in the traces depends on pixels; skipping the draw makes a run several times
            # faster. O03_RENDER=1 draws every frame (the traces must come out the same).
            engine = G.base.graphicsEngine
            for i in range(engine.getNumWindows()):
                engine.getWindow(i).setActive(False)
        self.mouse_reads = 0
        try:
            if self.window_event_due:
                # The window system reports the resize it was asked for, a frame later.
                self.window_event_due = False
                self.send_now("window-event", [G.base.win])
            if inp:
                extra.update(self.apply_inputs(f, inp))
            G.task_mgr.step()
        except SystemExit:
            self.exited = True
            extra["exit"] = "SystemExit"
            return True
        except Exception as e:  # noqa: BLE001
            self.exception = f"{type(e).__name__}: {e}"
            if isinstance(e, NotImplementedError):
                self.tags.add("pick_ball raised")
            extra["exception"] = self.exception
            return True
        if self.pending_size is not None:
            # The window system applies a resize and tells the program afterwards.
            self.win_size = list(self.pending_size)
            self.pending_size = None
            self.window_event_due = True
        return False

    def snapshot_delta(self, f: int, extra: dict[str, Any], prev: dict[str, Any]) -> dict[str, Any]:
        """Frame record: ``set`` = changed paths of the flattened state, ``del`` = vanished paths."""
        full = flatten(self.snapshot(f, extra))
        for k in ("exit", "exception", "gui", "window_requests", "f"):
            full.pop(k, None)
        out: dict[str, Any] = {"f": f}
        changed = {k: v for k, v in full.items() if prev.get(k, _MISSING) != v}
        gone = [k for k in prev if k not in full]
        if changed:
            out["set"] = changed
        if gone:
            out["del"] = gone
        for k in ("exit", "exception", "gui", "window_requests"):
            if k in extra:
                out[k] = extra[k]
        out["_full"] = full
        return out

    def run_viewer(self, inputs: dict[int, Any], frames: list[dict[str, Any]]) -> None:
        """ShotViewer: ``show()`` ends in ``task_mgr.run()``; here that runs the scripted frames."""
        from pooltool.ani.globals import Global

        sc = self.scenario
        harness = self
        state: dict[str, Any] = {"f": 0, "prev": {}}

        def scripted_run() -> None:
            for f in range(sc.frames):
                state["f"] = f
                extra: dict[str, Any] = {}
                stop = harness.step(extra, f, inputs.get(f))
                snap = harness.snapshot_delta(f, extra, state["prev"])
                state["prev"] = snap["_full"]
                frames.append(snap)
                if stop or harness.stopped:
                    break

        Global.task_mgr.run = scripted_run
        orig_stop = Global.task_mgr.stop

        def stop() -> None:
            # ShotViewer._stop ends with Global.task_mgr.stop(): the viewer is done.
            harness.stopped = True
            orig_stop()

        Global.task_mgr.stop = stop
        shots = build_viewer_shots(sc.setup or "single")
        self.gui.show(shots, title="Press <esc> to continue program execution")

    def finish(self, frames: list[dict[str, Any]], inputs: dict[int, Any]) -> dict[str, Any]:
        for fr in frames:
            fr.pop("_full", None)
        sc = self.scenario
        covered_tags = sorted(self.tags)
        return {
            "meta": {
                "format": FORMAT_VERSION,
                "name": sc.name,
                "kind": sc.kind,
                "description": sc.description,
                "dt": DT,
                "frames_run": len(frames),
                "frames_planned": sc.frames,
                "settings": sc.settings,
                "setup": sc.setup,
                "setup_info": getattr(self, "setup_info", None),
                "sim_delay_frames": sc.sim_delay_frames,
                "window": [1400, 875],
                "ended_by": "exit" if self.exited else "exception" if self.exception else "stop" if self.stopped else "frames",
                "tags": covered_tags,
                "observed": sorted(f"{m} {e}" for m, e in self.observed),
            },
            "input": sc.script.finish(),
            "frames": frames,
        }


def build_viewer_shots(setup: str) -> Any:
    """Simulated systems the ShotViewer scenarios show (deterministic): the library's example
    shot at three cue speeds."""
    import pooltool as pt
    from pooltool.system.datatypes import MultiSystem

    speeds = (2.0,) if setup == "single" else (1.5, 3.0, 2.2)
    shots = []
    for V0 in speeds:
        s = pt.System.example()
        s.cue.set_state(V0=V0)
        pt.simulate(s, inplace=True)
        shots.append(s)
    if setup == "single":
        return shots[0]
    ms = MultiSystem()
    for s in shots:
        ms.append(s)
    return ms


# ----------------------------------------------------------------------------------------------
# Scenarios
# ----------------------------------------------------------------------------------------------

def _begin(s: Script, hold: int = 2) -> Script:
    """From the main menu into a game: the key ``n`` (menu: new game)."""
    return s.wait(2).hold("n", hold)


def _low_power(s: Script, y: float = -0.9) -> Script:
    """Power by the mouse: ``x`` held, pointer jumps down; V0 = 2 + 2 * y."""
    s.ev("x").mouse(0.0, y).wait(1).ev("x-up").wait(1)
    return s


def game_over_geometry() -> dict[str, Any]:
    """Nine ball potted in a corner pocket by a 15 degree cut, so that the cue ball stays on the table.

    Returns the positions of the 9 ball and of the cue ball and the cue direction phi (degrees)."""
    import numpy as np
    from pooltool.objects.ball.datatypes import BallParams
    from pooltool.objects.table.collection import TableName, prebuilt_specs
    from pooltool.objects.table.datatypes import Table

    table = Table.from_table_specs(prebuilt_specs(TableName.SEVEN_FOOT_SHOWOOD))
    R = BallParams.default().R
    corner = max((np.array(p.center[:2]) for p in table.pockets.values()), key=lambda c: c[0] + c[1])
    center = np.array([table.w / 2, table.l / 2])
    u = (corner - center) / np.linalg.norm(corner - center)       # 9 ball runs along u into the pocket
    nine = corner - u * 0.30
    ghost = nine - 2 * R * u
    cut = np.deg2rad(15.0)
    rot = np.array([[np.cos(cut), -np.sin(cut)], [np.sin(cut), np.cos(cut)]])
    v = rot @ u                                                    # direction of the cue ball's travel
    cue = ghost - 0.45 * v
    phi = float(np.rad2deg(np.arctan2(v[1], v[0])) % 360)
    return {"nine": nine, "cue": cue, "phi": phi, "R": R}


def _game_over_dx() -> float:
    """Pointer x that turns the camera (and the cue) from phi 90 to the cue direction."""
    return (90.0 - game_over_geometry()["phi"]) / 19.0   # aim: dphi = -19 * dx per frame


def _scenarios() -> list[Scenario]:
    out: list[Scenario] = []

    # -- menus ----------------------------------------------------------------------------
    s = Script().wait(2)
    s.gui("enter", "New Game").wait(1).gui("exit", "New Game").wait(1)
    s.gui("enter", "info:New Game").wait(2).gui("exit", "info:New Game").wait(1)
    s.ev("wheel_down").wait(2).ev("wheel_up").wait(2)
    s.ev("mouse1").wait(1).ev("mouse1-up").wait(2)
    s.gui("click", "Settings").wait(2)
    s.ev("wheel_down").wait(2).ev("wheel_down").wait(2).ev("wheel_up").wait(2)
    s.gui("enter", "info:Room").wait(2).gui("exit", "info:Room").wait(1)
    s.gui("click", "Room").wait(2)
    s.gui("click", "Room").wait(2)
    s.gui("focus", "Frame Rate", True).wait(2)
    s.gui("set_text", "Frame Rate", "30").gui("commit", "Frame Rate").wait(2)
    s.gui("focus", "Frame Rate", True).wait(1)
    s.gui("set_text", "Frame Rate", "2").gui("commit", "Frame Rate").wait(2)
    s.gui("focus", "Frame Rate", True).wait(1)
    s.gui("set_text", "Frame Rate", "77").wait(1)
    s.hold("escape", 2, 2)  # unfocuses the entry and puts the old value back
    s.gui("click", "back").wait(2)
    s.gui("click", "New Game").wait(2)
    s.gui("select", "Game Type", "Eight Ball").wait(2)
    s.gui("select", "Table", "Generic Snooker").wait(2)
    s.gui("click", "Enforce Rules").wait(2)
    s.gui("click", "3D Physics").wait(2)
    s.gui("click", "back").wait(2)
    s.gui("click", "New Game").wait(2)
    s.gui("select", "Table", "7 Ft Showood").wait(2)
    s.gui("click", "Start Game").wait(3)
    s.wait(4)
    out.append(Scenario(
        "menu_gui", "game",
        "Main menu, settings menu and game setup menu through widget events; the settings the "
        "menu writes (frame rate, checkboxes, dropdowns); Start Game button into aim mode.",
        s, 90, covers=["menu_gui"]))

    s = _begin(Script()).wait(6)
    s.hold("escape", 2, 6)  # aim: quit -> close-scene -> menu
    s.hold("mouse1-up", 1, 2)
    s.hold("escape", 2, 3)  # menu: sys.exit() inside a task
    out.append(Scenario(
        "menu_escape_quit", "game",
        "n into a game and escape back to the main menu; a click in the menu; escape in the menu "
        "quits the program (SystemExit inside a task).", s, 60))

    # -- aim ------------------------------------------------------------------------------
    s = _begin(Script()).wait(3)
    s.slide(0, 0, 0.1, 0.02, 4)                  # mouse: camera rotation, cue follows
    s.hold("j", 6, 2).hold("k", 4, 2)            # keys: cue rotation, 2 degrees a frame
    s.ev("f").wait(1).hold("j", 3, 1).slide(0.1, 0.02, 0.2, 0.02, 3).ev("f-up").wait(2)  # fine control
    s.ev("t").wait(1).slide(0.2, 0.02, 0.2, 0.3, 4).ev("t-up").wait(2)                    # raise head
    s.ev("mouse1").wait(1).slide(0.2, 0.3, 0.2, 0.1, 4).ev("mouse1-up").wait(2)           # zoom
    s.ev("e").wait(1).slide(0.2, 0.1, 0.5, 0.3, 4).ev("e-up").wait(2)                      # english
    s.ev("e").wait(1).slide(0.5, 0.3, -0.9, -0.9, 3).ev("e-up").wait(2)                    # english limit
    s.ev("b").wait(1).slide(-0.9, -0.9, -0.9, -0.8, 3).ev("b-up").wait(2)                  # elevation
    s.ev("b").wait(1).slide(-0.9, -0.8, -0.9, -0.95, 3).ev("b-up").wait(2)                 # back to the cushion minimum
    s.ev("x").wait(1).slide(-0.9, -0.95, -0.9, -0.6, 3).ev("x-up").wait(2)                 # power
    s.hold("h", 2, 3).hold("h", 2, 3)            # help on, off
    s.hold("i", 2, 3)                            # introspect (pdb replaced by a recorder)
    s.ev("space", "space-up").wait(1)            # quick tap: exec flag is cleared again before the task
    out.append(Scenario(
        "aim_controls", "game",
        "Aim mode: mouse and key rotation (j, k, fine control f), raise head t, zoom mouse1, "
        "english e, elevation b, power x, help h, introspect i; HUD texts follow.",
        s, 130))

    # -- a full shot cycle with every playback control -------------------------------------
    s = _begin(Script()).wait(3)
    _low_power(s)
    s.hold("space", 2, 1)                        # shot (V0 0.2): aim -> calculate -> shot
    s.wait(10)
    s.ev("space").wait(4)                        # pause
    s.hold("arrow_left", 4, 2)                   # rewind while paused
    s.hold("arrow_right", 6, 2)                  # fast forward
    s.ev("f").wait(1).hold("arrow_right", 3, 1).hold("arrow_left", 2, 1).ev("f-up").wait(1)  # fine scrub
    s.ev("space").wait(4)                        # play
    s.hold("arrow_up", 2, 4)                     # speed 2, loops
    s.hold("arrow_down", 2, 4)                   # speed 1
    s.hold("arrow_down", 2, 4)                   # speed 0.5
    s.hold("arrow_up", 2, 4)
    s.hold("r", 2, 6)                            # restart, loop on
    s.ev("v").wait(1).slide(0, -0.9, 0.2, -0.7, 3).ev("v-up").wait(1)   # move fixation
    s.ev("mouse1").wait(1).slide(0.2, -0.7, 0.2, -0.8, 3).ev("mouse1-up").wait(1)  # zoom
    s.wait(16)
    s.slide(0.2, -0.8, 0.3, -0.8, 4)             # rotation by mouse (after the 0.3 s downtime)
    s.hold("h", 2, 3).hold("i", 2, 3)
    s.hold("n-up", 1, 3).hold("p-up", 1, 3)      # next / previous shot (one system)
    s.hold("a", 2, 3)                            # next shot: advance (new system), aim mode again
    s.hold("p-up", 1, 6)                         # aim: previous shot -> shot mode
    s.hold("n-up", 1, 4)
    s.hold("a", 2, 6)                            # aim
    s.hold("space", 2, 1)                        # second shot
    s.wait(24)
    s.hold("z", 2, 6)                            # undo the shot: back to aim, shot unsimulated
    s.hold("escape", 2, 6)                       # quit to the menu
    out.append(Scenario(
        "shot_cycle", "game",
        "A shot at low power: aim, calculate, shot; pause, scrub, fine scrub, speeds, restart, "
        "move, zoom, rotate, help, introspect, next/previous shot, advance, previous shot from "
        "aim, undo with z, escape.", s, None))

    # -- stroke ----------------------------------------------------------------------------
    s = _begin(Script()).wait(3)
    s.ev("s").wait(3).ev("s-up").wait(3)               # stroke mode left without a hit
    s.ev("s").wait(1)
    s.ev("f", "escape").wait(1)                       # fine control flag; escape is not bound in stroke
    s.slide(0.0, 0.0, 0.0, -0.4, 12)                   # backstroke (mouse down)
    s.wait(3)
    s.slide(0.0, -0.4, 0.0, 0.2, 10)                   # forward stroke: the tip reaches the ball
    s.ev("s-up", "f-up").wait(2)
    s.wait(300)
    out.append(Scenario(
        "stroke", "game",
        "Stroke mode: s held and released without a stroke, then a full stroke with the mouse "
        "(backstroke, forward, strike -> calculate -> shot -> aim).", s, None))

    # -- calculate -------------------------------------------------------------------------
    s = _begin(Script()).wait(3)
    _low_power(s)
    s.hold("space", 2, 1)
    s.ev("mouse1").wait(1).slide(0, -0.9, 0, -0.7, 3).ev("mouse1-up").wait(1)   # zoom
    s.ev("v").wait(1).slide(0, -0.7, 0.2, -0.5, 3).ev("v-up").wait(1)           # move
    s.hold("a", 1, 1).hold("h", 2, 2)
    s.slide(0.2, -0.5, 0.3, -0.5, 4)                                           # rotate (0.3 s downtime)
    s.wait(20)
    out.append(Scenario(
        "calculate_keys", "game",
        "Calculate mode held open for 30 frames: zoom, move, a, h, rotation after the 0.3 s "
        "downtime, the 'Calculating shot...' overlay after 0.25 s, then the shot.",
        s, None, sim_delay_frames=30))

    s = _begin(Script()).wait(3)
    _low_power(s)
    s.hold("space", 2, 1).wait(8)
    s.hold("escape", 2, 6)                      # quit while the simulation is still running
    s.wait(30)
    out.append(Scenario(
        "calculate_escape", "game",
        "Escape in calculate mode while the simulation task is still queued.",
        s, None, sim_delay_frames=30))

    # -- view ------------------------------------------------------------------------------
    s = _begin(Script()).wait(3)
    s.ev("v").wait(2)                                         # view with move_active
    s.slide(0, 0, 0.2, 0.2, 4)                                # move the fixation
    s.ev("v-up").wait(2)
    s.ev("v").wait(1).slide(0.2, 0.2, 0.25, 0.2, 2).ev("v-up").wait(2)       # v again, inside view
    s.slide(0.25, 0.2, 0.3, 0.3, 4)                           # mouse: rotate
    s.ev("mouse1").wait(1).slide(0.3, 0.3, 0.3, 0.1, 3).ev("mouse1-up").wait(2)
    s.ev("b").wait(1).slide(0.3, 0.1, 0.3, 0.15, 3).ev("b-up").wait(3)       # elevation, then hide_cue
    s.ev("e").wait(1).slide(0.3, 0.15, 0.4, 0.2, 3).ev("e-up").wait(3)       # english
    s.ev("x").wait(1).slide(0.4, 0.2, 0.4, 0.1, 3).ev("x-up").wait(3)        # power
    s.hold("h", 2, 3).hold("i", 2, 3)
    s.ev("s").wait(3).ev("s-up").wait(3)                      # stroke from view and back
    s.hold("a", 2, 4)                                         # back to aim (load_prev_cam)
    s.ev("v").wait(3).ev("v-up").wait(2)
    s.hold("g", 3, 3)                                         # ball in hand from view
    s.hold("c", 3, 3)                                         # call shot from view (not required in free play)
    s.ev("q").wait(1)                                         # pick ball (broken)
    out.append(Scenario(
        "view_mode", "game",
        "View mode: move, rotate, zoom, elevation/english/power with hide_cue on release, help, "
        "introspect, stroke and back, a to aim, g and c from view, q into the broken pick-ball mode "
        "(the task raises NotImplementedError; D4 of CONTRACT.md 12.2 replaces the crash).",
        s, None))

    s = _begin(Script()).wait(3)
    _low_power(s)
    s.ev("v").wait(3).ev("v-up").wait(1)
    s.hold("space", 2, 1)                                     # exec from view
    s.wait(150)
    s.ev("v").wait(3).ev("v-up").wait(2)                      # view (two systems now)
    s.hold("p-up", 1, 6)                                      # previous shot -> shot mode without rebuilding
    s.hold("a", 2, 6)
    s.hold("v", 2, 2)
    s.hold("escape", 2, 6)                                    # quit from view
    out.append(Scenario(
        "view_shots", "game",
        "Shots taken from view mode (space), the playback ending into aim, then p-up in view "
        "(previous shot, no rebuild) and escape in view.", s, None))

    # -- pick ball (broken upstream) -----------------------------------------------------
    s = _begin(Script()).wait(3)
    s.ev("q").wait(1)
    out.append(Scenario(
        "pick_ball_aim", "game",
        "q in aim mode: pick-ball mode is entered and its task raises NotImplementedError.",
        s, None))

    # -- camera slots ----------------------------------------------------------------------
    s = _begin(Script()).wait(3)
    s.slide(0, 0, 0.1, 0.05, 3)
    s.ev("1").wait(2).gui("within", "slot:3").wait(2).ev("1-up").wait(3)          # save slot 3 (from aim)
    s.slide(0.1, 0.05, 0.3, 0.25, 4)                                               # camera moves
    s.ev("2").wait(2).gui("within", "slot:5").wait(2).gui("without", "slot:5").wait(1)
    s.gui("within", "slot:3").wait(1).ev("2-up").wait(4)                           # load slot 3: last mode aim -> view
    s.slide(0.3, 0.25, 0.5, 0.2, 4)
    s.ev("2").wait(2).gui("within", "slot:5").wait(2).ev("2-up").wait(3)           # load an empty slot: nothing
    s.ev("1").wait(2).gui("within", "slot:7").wait(2).ev("1-up").wait(3)           # save slot 7 from view
    s.ev("1").wait(2).hold("escape", 2, 3).ev("1-up").wait(3)                     # escape inside cam_save: nothing
    out.append(Scenario(
        "cam_slots", "game",
        "Camera slots: 1 saves and 2 loads with the pointer over a slot button when the key is "
        "released; cam_load rewrites aim to view; empty slot; escape inside cam_save does nothing.",
        s, None))

    s = _begin(Script()).wait(3)
    _low_power(s)
    s.hold("space", 2, 6)
    s.ev("1").wait(2).gui("within", "slot:2").wait(2).ev("1-up").wait(3)           # in shot mode
    s.slide(0, -0.9, 0.2, -0.8, 3)
    s.ev("2").wait(2).gui("within", "slot:2").wait(2).ev("2-up").wait(3)
    s.hold("escape", 2, 5)
    out.append(Scenario(
        "cam_slots_shot", "game", "Camera slots from shot mode.", s, None))

    s = _begin(Script()).wait(3)
    s.ev("2").wait(2).hold("escape", 2, 3).ev("2-up").wait(3)                      # escape inside cam_load: nothing
    s.ev("v").wait(2).ev("v-up").wait(1)
    out.append(Scenario(
        "cam_load_escape", "game", "Escape inside cam_load mode does nothing; releasing 2 leaves the mode (aim becomes view).",
        s, None))

    # -- menu corner cases --------------------------------------------------------------------
    s = Script().wait(2)
    s.gui("click", "Settings").wait(2)
    s.gui("focus", "Frame Rate", True).wait(2)
    s.gui("set_text", "Frame Rate", "abc").wait(1)
    s.gui("commit", "Frame Rate").wait(2)       # int(float("abc")) raises inside the wrapper (Q-GU2)
    s.wait(2)
    out.append(Scenario(
        "menu_fps_error", "game",
        "Frame rate entry with a non-numeric value: the wrapper in settings.py raises before the "
        "entry's own error handling (inventory quirk 2); the exception leaves the event handler.",
        s, None))

    s = Script().wait(2)
    s.gui("click", "Settings").wait(2)
    s.gui("focus", "Frame Rate", True).wait(2)
    s.gui("set_text", "Frame Rate", "45n").wait(1)   # what typing an n into the focused entry leaves
    s.hold("n", 2, 2)                                # Q-GU15: the key event is thrown while an entry has focus
    s.wait(3)
    out.append(Scenario(
        "menu_n_in_entry", "game",
        "Q-GU15: the key n typed into a focused entry. Panda's MouseWatcher does not suppress key "
        "events while a PGEntry has focus (PGMouseWatcherBackground has no suppress flags, DirectEntry "
        "suppressKeys is 0), so the event n is thrown and the menu starts the game. The trace "
        "delivers the event; whether Panda throws it is established from the Panda3D sources (README).",
        s, None))

    # -- ball in hand ----------------------------------------------------------------------
    s = _begin(Script()).wait(3)
    s.ev("g").wait(2)                                   # free play: any ball may be moved, pick one first
    s.ev("mouse1-up").wait(2)                           # the ball under the fixation (the cue ball) is picked
    s.slide(0, 0, 0, 1.65, 8)                           # fixation onto the 1 ball (relative mouse, no limit)
    s.ev("mouse1-up").wait(2)                           # invalid: overlapping
    s.wait(10)
    s.slide(0, 1.65, 0.4, 0.4, 8)                       # an empty place
    s.ev("mouse1-up").wait(3)                           # valid; free play lets the player pick the next ball
    s.slide(0.4, 0.4, 0.4, 0.4, 2)
    s.ev("g-up").wait(3)                                # release: back to aim
    out.append(Scenario(
        "ball_in_hand_free", "game",
        "Ball in hand in free play (nobody enforces rules, any ball movable): select, place "
        "invalid (overlap message and its 1.5 s reset task), place valid, release g.", s, None))

    s = _begin(Script()).wait(3)
    s.ev("g").wait(2)
    s.slide(0, 0, 0.3, 0.2, 5)
    s.ev("mouse1-up").wait(4)                           # one movable ball: placed, back to aim
    s.ev("g-up").wait(2)
    s.ev("g").wait(2).hold("escape", 2, 5)              # quit inside ball in hand
    out.append(Scenario(
        "ball_in_hand_nine", "game",
        "Nine ball with rules: the cue ball is the only movable ball, so g goes straight to "
        "placement; one click places it and leaves the mode; escape inside the mode.",
        s, None, settings={"gameplay": {"game_type": "Nine Ball", "enforce_rules": True}}))

    # -- call shot (eight ball, rules) -----------------------------------------------------
    s = _begin(Script()).wait(3)
    s.hold("c", 3, 3)                                   # break: calling is not required (message each frame)
    _low_power(s, 1.8)                                  # a hard break (V0 5.6) so that it is a legal break
    s.hold("space", 2, 1)
    s.wait(268)                                         # playback ends -> next shot (call required)
    s.hold("space", 2, 3)                               # cannot shoot: no call yet
    s.ev("s").wait(3).ev("s-up").wait(3)                # stroke mode shows 'Shot must be called'
    s.ev("c").wait(2)
    s.slide(0, 1.8, 0, 2.5, 6)                          # fixation toward a ball
    s.ev("mouse1-up").wait(3)                           # ball called
    s.slide(0, 2.5, 0.8, 2.5, 6)                        # fixation toward a pocket
    s.ev("mouse1-up").wait(3)                           # pocket called, back to aim
    s.ev("c-up").wait(2)
    s.hold("space", 2, 1)                               # may shoot now (V0 default)
    s.wait(5)
    out.append(Scenario(
        "call_shot_eight", "game",
        "Eight ball with rules: c on the break (not required), a first shot, then the shot must be "
        "called: space refused, stroke message, ball call, pocket call, then the shot is allowed.",
        s, None, settings={"gameplay": {"game_type": "Eight Ball", "enforce_rules": True}}))

    # -- window: focus, purgatory, resize --------------------------------------------------
    s = Script().wait(2)
    s.focus(False).wait(2).focus(True).wait(2)          # focus changes in the menu are ignored
    s.hold("n", 2, 4)
    s.slide(0, 0, 0.1, 0, 3)
    s.resize(1400, 700).wait(4)                         # off the 1.6 ratio: window_task asks for a new size
    s.resize(1500, 940).wait(3)                         # within 5 %: left alone
    s.focus(False).wait(4)                              # aim -> purgatory (overlay, low frame rate)
    s.ev("escape").wait(2)                              # no binding in purgatory
    s.focus(True).wait(3)                               # still purgatory: only a click gets out
    s.ev("mouse1-down").wait(1).ev("mouse1-up").wait(3)
    out.append(Scenario(
        "purgatory", "game",
        "Window events: focus loss in the menu (ignored), resize that window_task corrects, "
        "focus loss in aim (purgatory), regaining focus without a click, the click that resumes.",
        s, None))

    s = _begin(Script()).wait(3)
    _low_power(s)
    s.hold("space", 2, 1).wait(6)
    s.focus(False).wait(5)                              # calculate -> purgatory
    s.ev("mouse1-down").wait(1).ev("mouse1-up").wait(40)   # back into calculate: a second simulation task starts (quirk 16)
    out.append(Scenario(
        "purgatory_calculate", "game",
        "Focus loss while the simulation runs; the click re-enters calculate mode without "
        "arguments, which queues the simulation again (inventory quirk 16).",
        s, None, sim_delay_frames=30))

    # -- escape from every mode (new game each time) ---------------------------------------
    s = _begin(Script()).wait(3)
    s.hold("escape", 2, 4)                              # aim
    s.hold("n", 2, 3).wait(2)
    s.ev("v").wait(3).ev("v-up").wait(1).hold("escape", 2, 4)   # view
    s.hold("n", 2, 3).wait(2)
    _low_power(s)
    s.hold("space", 2, 6).hold("escape", 2, 4)          # shot (normal)
    s.hold("n", 2, 3).wait(2)
    s.ev("s").wait(2).hold("escape", 2, 3).ev("s-up").wait(3)   # stroke: escape has no effect
    out.append(Scenario(
        "quit_flows", "game",
        "Escape in aim, view, shot and stroke mode; after each, n starts "
        "a new game (the old multisystem was reset by close-scene).", s, None))

    s = _begin(Script()).wait(3)
    s.ev("c").wait(2)
    s.slide(0, 0, 0, 0.3, 4)
    s.hold("escape", 2, 5)                              # quit inside call shot
    out.append(Scenario(
        "call_shot_escape", "game",
        "Escape inside call-shot mode (free play: calling not required).", s, None))

    # -- game over (Q-GU12) ----------------------------------------------------------------
    s = Script().wait(2)
    s.hold("n", 2, 2)
    dx = _game_over_dx()
    s.mouse(dx / 2, 0).wait(1).mouse(dx, 0).wait(3)       # aim at the corner pocket by mouse rotation
    s.hold("space", 2, 1)
    s.wait(300)
    s.hold("escape", 2, 6)
    s.wait(4)
    out.append(Scenario(
        "game_over", "game",
        "Q-GU12: nine ball with rules, only the cue ball and the 9 ball left; the 9 goes into the "
        "corner pocket, the shot ends and ShotMode.exit changes into game_over inside the change "
        "to aim. Setup: Game.attach_system / attach_ruleset before enter-game.",
        s, None, settings={"gameplay": {"game_type": "Nine Ball", "enforce_rules": True}},
        setup="game_over"))

    # -- ShotViewer ----------------------------------------------------------------------
    s = Script().wait(3)
    s.hold("space", 2, 3).hold("arrow_left", 3, 2).hold("arrow_right", 4, 2)
    s.ev("f").wait(1).hold("arrow_right", 3, 1).ev("f-up").wait(1)
    s.hold("space", 2, 3)
    s.hold("arrow_up", 2, 4).hold("arrow_down", 2, 4)
    s.hold("r", 2, 4)
    s.ev("v").wait(1).slide(0, 0, 0.2, 0.1, 3).ev("v-up").wait(1)
    s.ev("mouse1").wait(1).slide(0.2, 0.1, 0.2, 0.0, 3).ev("mouse1-up").wait(1)
    s.wait(16).slide(0.2, 0.0, 0.3, 0.0, 4)
    s.hold("h", 2, 3).hold("i", 2, 3)
    s.hold("a", 2, 2).hold("z", 2, 2)                    # not bound in the viewer
    s.hold("1", 3, 2)
    s.hold("escape", 2, 3)
    out.append(Scenario(
        "viewer_single", "viewer",
        "ShotViewer.show() with one simulated shot (the library's example): looping playback, "
        "pause, scrub, speed, restart, move, zoom, rotate, keys that are not bound in view_only, "
        "escape closes the scene and stops the viewer.", s, None, setup="single"))

    s = Script().wait(3)
    s.hold("n-up", 1, 4).hold("n-up", 1, 4).hold("n-up", 1, 4)      # next shot, wraps around
    s.hold("p-up", 1, 4).hold("p-up", 1, 4)
    s.hold("enter-up", 1, 6)                                       # parallel mode on
    s.hold("n-up", 1, 6).hold("p-up", 1, 6)
    s.hold("space", 2, 4).hold("arrow_right", 3, 2).hold("space", 2, 4)
    s.hold("enter-up", 1, 6)                                       # parallel mode off
    s.hold("1", 2, 2).hold("2", 2, 2).hold("escape", 2, 3)
    out.append(Scenario(
        "viewer_multi", "viewer",
        "ShotViewer.show() with a MultiSystem of three shots: n and p, parallel mode with enter, "
        "playback keys in parallel mode, escape.", s, None, setup="multi"))

    return out


SCENARIOS = _scenarios()


def run_scenario(name: str, out: Path) -> int:
    sc = next(s for s in SCENARIOS if s.name == name)
    out.mkdir(parents=True, exist_ok=True)
    h = Harness(sc, out)
    result = h.run()
    write_trace(out / f"{name}.json", result)
    print(f"{name}: {result['meta']['frames_run']} frames, ended by {result['meta']['ended_by']}")
    return 0


def write_trace(path: Path, result: dict[str, Any]) -> None:
    """One frame per line, floats as Python's shortest repr (exact round trip)."""
    lines = ["{"]
    lines.append('"meta": ' + json.dumps(result["meta"], sort_keys=False) + ",")
    lines.append('"input": [')
    inp = result["input"]
    for i, it in enumerate(inp):
        lines.append(json.dumps(it) + ("," if i + 1 < len(inp) else ""))
    lines.append("],")
    lines.append('"frames": [')
    frames = result["frames"]
    for i, fr in enumerate(frames):
        lines.append(json.dumps(fr, allow_nan=False) + ("," if i + 1 < len(frames) else ""))
    lines.append("]")
    lines.append("}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def generate(out: Path) -> None:
    """Entry point for gen_all-style callers: writes ``out/gui/traces``."""
    import concurrent.futures as cf

    target = Path(out) / OUT_SUB
    target.mkdir(parents=True, exist_ok=True)
    names = [s.name for s in SCENARIOS]

    def one(name: str) -> tuple[str, int, str]:
        p = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "--scenario", name, "--out", str(target)],
            capture_output=True, text=True, env=os.environ.copy(), cwd=str(HERE),
        )
        return name, p.returncode, p.stdout + p.stderr[-3000:]

    with cf.ThreadPoolExecutor(max_workers=3) as ex:
        results = list(ex.map(one, names))
    bad = [(n, rc, o) for n, rc, o in results if rc != 0]
    for n, rc, o in results:
        print(o.strip().splitlines()[-1] if o.strip() else n)
    if bad:
        for n, rc, o in bad:
            print(f"--- {n} failed ({rc})\n{o}")
        raise SystemExit(f"{len(bad)} scenario(s) failed")
    write_index(target, SCENARIOS)


ENTRY_KEYS = {"pick_ball": {"q"}, "call_shot": {"c"}, "ball_in_hand": {"g"}, "cam_save": {"1"},
              "cam_load": {"2"}, "stroke": {"s"}}

TOKENLESS = {
    "mouse hover/click": "menu mouse hover/click",
    "mouse move (default)": None,   # decided by mode below
    "mouse dy": "stroke mouse dy",
    "mouse move": "shot mouse move",
    "`quit` flag": "quit flag",
}


def coverage(target: Path) -> list[dict[str, Any]]:
    """Which scenarios exercise each binding row of port/keys.md B.1 (checked, not claimed).

    A row with key tokens is covered when every token was fed in a matching mode (in some
    scenario); ``scenarios`` lists those that fed at least one of them. A row without key tokens
    (mouse movement, hover, the quit flag) is covered by the tag the harness sets when the
    situation occurred."""
    metas = {}
    for f in sorted(target.glob("*.json")):
        if f.name == "index.json":
            continue
        meta = read_meta(f)
        metas[meta["name"]] = meta
    rows = keys_md_rows(REPO / "port" / "keys.md")
    result = []
    for i, row in enumerate(rows):
        rid = row_id(i, row)
        base = row["mode"].split(" (")[0]
        hit: list[str] = []
        if not row["tokens"] or base in ("game_over", "pick_ball"):
            key = row["input"]
            tag = TOKENLESS.get(key)
            if key == "mouse move (default)":
                tag = f"{row['mode']} mouse move"
            if base == "game_over":
                tag = "game_over escape"      # game_over is never the mode of a frame (Q-GU12)
            if base == "pick_ball":
                tag = "pick_ball raised"      # the mode raises in the frame it is entered: no input reaches it
            hit = [n for n, m in metas.items() if tag and tag in m["tags"]]
            result.append({"row": rid, "scenarios": hit})
            continue
        entry = ENTRY_KEYS.get(base, set())
        fed: dict[str, set[str]] = {tok: set() for tok in row["tokens"]}
        for name, meta in metas.items():
            for x in meta["observed"]:
                m, e = x.split(" ", 1)
                vo = m.endswith("(view_only)")
                mode = m.replace("(view_only)", "")
                for tok in row["tokens"]:
                    # A release (`x-up`) is fed after every press and mostly in another mode; it
                    # counts when the press was fed in this mode.
                    same = e == tok or (tok.endswith("-up") and e == tok[:-3] and tok[:-3] != "mouse1")
                    if same and (mode_matches(row["mode"], mode, vo) or tok in entry):
                        fed[tok].add(name)
        if all(fed.values()):
            hit = sorted(set().union(*fed.values()))
        result.append({"row": rid, "scenarios": hit})
    return result


def read_meta(path: Path) -> dict[str, Any]:
    """The meta object sits on the second line of a trace file."""
    line = path.read_text(encoding="utf-8").split("\n", 2)[1]
    return json.loads(line[len('"meta": '):].rstrip(","))


def write_index(target: Path, scenarios: list[Scenario]) -> None:
    cov = coverage(target)
    missing = [c["row"] for c in cov if not c["scenarios"]]
    entries = []
    for sc in scenarios:
        meta = read_meta(target / f"{sc.name}.json")
        entries.append(
            {k: meta[k] for k in ("name", "kind", "description", "frames_run", "ended_by", "settings", "setup", "sim_delay_frames")}
            | {"file": f"{sc.name}.json"}
        )
    index = {
        "format": FORMAT_VERSION, "dt": DT, "mouse_read_step": MOUSE_READ_STEP,
        "window": [1400, 875], "scenarios": entries, "coverage": cov,
    }
    (target / "index.json").write_text(json.dumps(index, indent=1) + "\n", encoding="utf-8", newline="\n")
    table = "".join(
        f"* `{e['name']}` ({e['kind']}, {e['frames_run']} frames, ended by {e['ended_by']}): {e['description']}\n"
        for e in entries
    )
    (target / "README.md").write_text(README + table + README_SCENARIOS, encoding="utf-8", newline="\n")
    if missing:
        raise SystemExit("rows of port/keys.md without a scenario:\n  " + "\n  ".join(missing))


README = """# Mode traces (package O03)

Reference data for the GUI packages G06, G12 to G16: what the real pooltool `Game` and `ShotViewer`
do, frame by frame, when scripted input is fed to them. Written by `oracle/gen_mode_traces.py`;
never edit by hand. Regenerate (about 15 minutes, three scenario processes at a time):

    .\\oracle\\run.ps1 oracle\\gen_mode_traces.py              # all scenarios, writes fixtures/gui/traces/
    .\\oracle\\run.ps1 oracle\\gen_mode_traces.py --scenario shot_cycle --out <dir>   # one scenario
    .\\oracle\\run.ps1 oracle\\gen_mode_traces.py --list

Files: `index.json` (scenarios, timing constants, coverage of `port/keys.md`), one `<scenario>.json`
per scenario, this README. The tests of the format and of the settled quirks are
`crates/pooltool/tests/o03.rs` (it also holds a reference decoder, `Replay`).

## What a trace is

    {
    "meta": {...},            // one line
    "input": [ {...}, ... ],  // the script, one line per frame that has input
    "frames": [ {...}, ... ]  // one line per frame
    }

`meta`: `name`, `kind` (`game` = `Game`, `viewer` = `ShotViewer.show()`), `description`, `dt`,
`frames_run`, `frames_planned`, `settings` (overrides of the default settings), `setup` (see below),
`setup_info`, `sim_delay_frames`, `ended_by` (`frames`, `exit` = SystemExit, `exception`, `stop` = the
viewer stopped), `tags`, `observed` (the pairs `<mode> <event>` that were fed).

### Input (`input`)

One object per frame `f` that has input; frame `f` is the `f`-th call of `taskMgr.step()` (0 based).
Everything of frame `f` is applied before that step, in this order: `mouse`, `focus`, `resize`,
`gui`, then `events`.

* `events`: Panda event names as the ButtonThrower throws them (`n`, `n-up`, `escape`, `space`,
  `arrow_left`, `mouse1`, `mouse1-up`, `wheel_up`, `enter-up`, `window-event`, ...), put on the event
  queue. They are handled by Panda's `eventManager` task at the start of the step, before the
  tasks of pooltool (registration order, `port/gui.md` 1). A key that is held is `key` at the frame it
  goes down and `key-up` at the frame it goes up; there are no `-repeat` events in the scripts. A
  press and a release in the same frame cancel each other before a task sees the flag.
* `mouse`: `[x, y]`, the pointer in Panda's units (x, y in [-1, 1], y up). It stays until the next
  `mouse`. The game reads it through `hasMouse/getMouseX/getMouseY` (`ani/mouse.py`) and works on the
  difference to the position at the last `mouse.touch()`. In relative mouse mode (aim, view, stroke, shot,
  calculate, call shot, ball in hand) a few scripts use values outside [-1, 1]: the pointer
  accumulates, like Panda's relative mode. The first frame of a mode starts from the position of
  the frame before.
* `focus`: `false` or `true`, the foreground state of the window; always together with the event
  `window-event` (thrown with the window as its parameter).
* `resize`: `[w, h]`, the size the window system reports; with `window-event`. When pooltool
  asks for another size (`window_task`), the new size is applied after the step and reported
  by a `window-event` at the start of the next step (also in `window_requests`).
* `gui`: widget interactions on menu widgets and on the nine camera slot buttons, see below.

### Frames (`frames`)

Each frame is `{"f": n, "set": {...}, "del": [...], ...}`. The state after the step is a flat
map from paths to values. `set` gives the paths whose value changed since the frame before (frame 0:
all paths), `del` the paths that disappeared. Paths are dotted names; the part behind `ui2d.` is an
opaque key (texts contain dots). Values are JSON; a path whose value is a dict is split into its
entries, lists and scalars are leaves. Extra fields of a frame that are not state:
`exit` (`"SystemExit"`), `exception` (`"<Class>: <message>"`, the frame in which a task raised; the
trace ends there), `gui` (what was done), `window_requests` (what pooltool asked of the window).

State paths (floats are Python's repr, f32 values from Panda are widened to f64 as is):

| path | content |
|---|---|
| `t` | `globalClock.getFrameTime()` after the step; frame 0 is already 3 ticks (`Game`) or 4 ticks (`ShotViewer`) of 1/45 s: start-up ticks the clock before the first scripted step |
| `clock_request.mode`, `.frame_rate` | what pooltool last asked of `Global.clock` (`setMode`, `setFrameRate`); the real clock stays fixed |
| `mode`, `last_mode`, `stroked_from` | `ModeManager.mode`, `.last_mode`, `.mode_stroked_from` (`none` between modes) |
| `keymap.<action>` | the keymap of the current mode, all actions |
| `tasks` | sorted names of all tasks |
| `events` | sorted key, mouse and pooltool message events that are registered |
| `mouse.x`, `.y`, `.mode`, `.cursor_hidden` | pointer and what `ani/mouse.py` asked of the window |
| `window.foreground`, `.size` | what the scripts set |
| `camera.pos/hpr/fix_pos/fix_hpr/phi/theta/saved/last_saved` | camera node, fixation node, derived angles, stored state names |
| `scene.*` | `rendered`, `systems`, `active_index`, `simulated`, `parallel`, `playback_speed`; `cue_system.*` (the `Cue` of the active system), `cue_render.*` (`CueRender.get_render_state`), `cue_visible`, `cue_nodes.*`, `min_theta`, `magnet.aim/view`, `cue_ball_pos`, `balls.<id>` (position and scale, except during `shot`), `playback.*` (`state`, `t`, `speed`, `loop`, `start`, `duration`, `finished`) |
| `game.*` | ruleset class, players, active index, score, shot constraints (`can_shoot` included), shot info, log |
| `hud.*` | texts and positions of the HUD elements (the same texts are also in `ui2d`) |
| `ui2d.t/<text>/<n>` | every visible `TextNode` under `render2d`: `[x, z, sx, sz, [r,g,b,a], alpha_scale]`, position and scale in `render2d` coordinates (aspect2d x is render2d x times 1.6) |
| `ui2d.g/<name>/<n>` | visible `PGItem` (DirectGui widget): `[type, name, state, frame, x, z]`; the widget's text is the `ui2d.t` entries that follow it |
| `ui2d.i/<name>/<n>` | visible geometry: `[node name, texture file, flat colour, x, z, sx, sz, alpha_scale]` |
| `shot_view_only`, `introspect_calls` | `ShotMode.view_only`; how often key `i` called the (replaced) `pdb.set_trace` |

`<n>` numbers entries with the same label in scene-graph order.

## How the real program was driven (and where it differs from a run on a screen)

The package runs the real `pooltool.ani.animate.Game` and `ShotViewer` (pinned commit) in an offscreen
buffer of 1400 x 875 pixels. A buffer has no keyboard, mouse or MouseWatcher, so:

1. Key and mouse button events are thrown into Panda's event queue (what the ButtonThrower does).
2. The pointer is a scripted object behind `Mouse.mouse` (`hasMouse`, `getMouseX/Y`). `base.win` is a
   thin proxy that answers `get_properties()` (foreground, size, open), `getXSize/getYSize` and records
   `requestProperties` (cursor hidden, mouse mode, size).
3. DirectGui widgets: the C++ part of the pointer handling (the MouseWatcher regions) is replayed in the
   script step `gui`: the PGItem state is set (`rollover` = 2, `depressed` = 1, `ready` = 0) and the events
   the item would throw are sent (`enter-`, `exit-`, `within-`, `without-`, `press-mouse1-`,
   `release-mouse1-`, `click-mouse1-<id>`, entry accept). The Python handlers of DirectGui and pooltool
   run unchanged. The parameter that travels with the events reports the pointer at the scripted
   position (hover bubbles use it). Dropdown selection is `DirectOptionMenu.set(index)`, checkboxes are
   a click, `set_text` is `DirectEntry.set`. Key `n` typed into an entry (Q-GU15) is the event `n`;
   that Panda throws it follows from the Panda3D sources: `PGMouseWatcherBackground` has no suppress
   flags, `DirectEntry` has `suppressKeys = 0`, and `PGEntry::keystroke` passes the key on, so the
   MouseWatcher gives the button event to the ButtonThrower while an entry has focus.
4. The clock is `ClockObject.MNonRealTime` with `dt = 1/45 s` (the game's frame rate), reset to 0
   before the game is created. pooltool's own `setMode(MLimited)` and `setFrameRate` calls are recorded
   (`clock_request`) instead of applied. `Task.time`, intervals, `doMethodLater` and the playback are
   therefore a function of the frame number.
5. Three wall clocks of pooltool are bound to the frame clock: the helper clock of `ani/mouse.py`
   (reading it returns frame time plus 10 microseconds per reading since the frame began; without
   that the first stroke frame would divide by zero, because tasks that are added during a frame run
   in the same frame), the stroke recording clock of the cue, and the game log's timer (log lines read
   `(hh:mm:ss)` of frame time).
6. The "simulation" task chain has no thread: the simulation runs in the first poll after the shot is
   struck, so `calculate` lasts one frame. Scenarios with `sim_delay_frames` hold `run_simulation` back
   for that many frames (the real game's duration depends on the machine).
7. Key `i` calls `pdb.set_trace`, which is replaced by a counter (`introspect_calls`). Frames are not
   drawn (`setActive(False)` on every buffer); `O03_RENDER=1` draws them, with the same result.
8. Seeds: `random.seed(20260101)` and `np.random.seed(20260101)` before the game is built. Every scenario
   starts from the default settings (written through `settings.write()` into the isolated home) plus its
   own `settings` overrides.
9. `setup`: `game_over` attaches a prepared system and ruleset with `Game.attach_system` /
   `attach_ruleset` before `enter-game` (nine ball with rules, only the cue ball and the 9 ball; positions
   in `setup_info`). `single` and `multi` are the systems shown by `ShotViewer` (`System.example()` at
   V0 2.0, or at 1.5, 3.0 and 2.2 in a `MultiSystem`).

Not covered, because a buffer cannot produce it: Panda's real hit testing of widgets, pointer capture and
the cursor warp of relative mouse mode, key repeat, modifier keys, the window close button.

## Findings the traces settle

* Q-GU12 (`game_over` scenario): `ShotMode.exit` calls `change_mode(game_over)` while `change_mode(aim)` is in
  progress. No frame has the mode `game_over`; the game over overlay ("Game over! Player 1 wins!", the
  points table) is shown over the aim mode, `last_mode` is `shot`, and the overlay is never hidden, not even
  when escape returns to the main menu (it stays behind the menu).
* Q-GU15 (`menu_n_in_entry`): the key `n` starts the game although a menu entry has focus.
* Escape does nothing in the camera slot modes `cam_save` and `cam_load` (`cam_slots`): they are entered from
  the `shared_task` of the previous mode, `tasks.add` finds the old task still registered and adds none.
  The same happens in the menu after leaving a game: the menu has no `shared_task`.
* Escape in call-shot or ball-in-hand mode raises (`call_shot_escape`, `ball_in_hand_nine`): `close-scene`
  removes the scene, then leaving the mode touches removed nodes (`cam.fixation` is `None`, `KeyError: 'pos'`).
* `q` enters pick-ball mode and its task raises `NotImplementedError` in the very frame the mode is entered (a task added
  during a frame runs in that frame), so no key can reach the mode; D4 replaces the crash.
* `cam_load` rewrites `last_mode` from aim to view, so a load from aim ends in view mode (`cam_slots`).
* A non-numeric frame rate raises out of the entry's accept handler (`menu_fps_error`, inventory quirk 2).
* Focus lost during `calculate` goes to purgatory and the click re-enters `calculate`, which queues the
  simulation again (`purgatory_calculate`, inventory quirk 16).
* An illegal eight-ball break is a rerack, so the next shot does not need a call; the call-shot
  scenario uses a hard break (V0 5.6) that is legal.

## Scenarios

"""

README_SCENARIOS = """
Frame counts are in `index.json`. Coverage of every binding row of `port/keys.md` B.1 is computed from what
was fed in each mode (`coverage` in `index.json`); the generator fails if a row has no scenario.
"""


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--scenario")
    ap.add_argument("--out", default=str(REPO / "fixtures" / OUT_SUB))
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--index", action="store_true", help="rebuild index.json and README.md from the traces in --out")
    a = ap.parse_args()
    if a.list:
        for s in SCENARIOS:
            print(s.name)
        return
    if a.index:
        write_index(Path(a.out), SCENARIOS)
        return
    if a.scenario:
        raise SystemExit(run_scenario(a.scenario, Path(a.out)))
    generate(Path(a.out).parents[1] if Path(a.out).name == "traces" else Path(a.out))


if __name__ == "__main__":
    main()
