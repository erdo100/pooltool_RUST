"""GUI layout dumps (package O01) -> fixtures/gui/layout/.

Runs the real pooltool GUI (Panda3D 1.11, offscreen, no visible window) and writes the scene graph numbers
that the Rust port must reproduce: for every menu, the HUD, every ``TextOverlay`` of the modes, a widget
sampler, sample strings in the three fonts, and the racked table of every game.

Run through the isolated-home runner (never directly):

    .\\oracle\\run.ps1 oracle\\gen_all.py --only gui_layout

Format (``fixtures/README.md``, section ``gui/layout``): every ``nodes`` file is
``{"meta": {...}, "nodes": [ one node per line ]}``. A node is a dict with ``name`` (pooltool's ``-pgN`` counters
removed), ``type`` (Panda node class), ``parent`` (index into ``nodes`` or -1 for a root), ``attach`` (for a root:
the path of the NodePath it hangs under in the full graph), local ``pos``/``hpr``/``scale`` (f32 values widened to
f64), ``hidden`` (the node's own hidden flag), ``visible`` (not hidden by itself or an ancestor), ``bounds``
(``[min, max]`` tight bounds, in the frame named by ``meta.bounds_in``; ``null`` if the subtree has no geometry)
and optional ``text`` (TextNode), ``pg`` (PGItem and subclasses), ``geom``, ``color`` and ``state`` blocks.
A PGItem's state definitions are listed right after the item as nodes with ``"kind": "state"`` (Panda keeps them
outside the scene graph; their bounds are in the item's own frame, and ``bounds_a2d`` gives the same box through
the item's transform to aspect2d).
"""

from __future__ import annotations

import math
import re
import sys
from pathlib import Path
from typing import Any

import common as c
import numpy as np

SUB = "gui/layout"
SEED = 0

_STATE: dict[str, Any] = {}


# --------------------------------------------------------------------------------------
# Boot: one offscreen Game per process (the real application object, menu mode active)
# --------------------------------------------------------------------------------------


def boot() -> Any:
    if "game" in _STATE:
        return _STATE["game"]

    import os

    from panda3d.core import loadPrcFileData

    # Panda needs an OpenGL context for its offscreen buffer. On a machine without a display set ORACLE_PANDA_DISPLAY
    # (e.g. ``p3headlessgl`` for a headless Linux build of Panda) before the run.
    display = os.environ.get("ORACLE_PANDA_DISPLAY")
    if display:
        loadPrcFileData("", f"load-display {display}")

    from pooltool.ani.animate import DEFAULT_FBF_CONFIG, Game, ShowBaseConfig
    from pooltool.config import settings

    # The generator only means anything with the shipped defaults (the isolated home has no user file).
    assert settings.graphics.fps == 45 and settings.graphics.hud and settings.graphics.shader
    assert settings.system.window_width == 1400 and abs(settings.system.aspect_ratio - 1.6) < 1e-12

    cfg = ShowBaseConfig(window_type="offscreen", monitor=False, fb_prop=DEFAULT_FBF_CONFIG.fb_prop)
    game = Game(cfg)
    _STATE["game"] = game
    boop(3)
    return game


def boop(n: int = 1) -> None:
    from pooltool.ani.globals import Global

    for _ in range(n):
        Global.base.graphicsEngine.renderFrame()


# --------------------------------------------------------------------------------------
# Value conversion
# --------------------------------------------------------------------------------------

_PG_SUFFIX = re.compile(r"-pg\d+")


def _pkg_variants() -> list[str]:
    import pooltool

    p = Path(pooltool.__file__).resolve().parent
    s = str(p)
    out = {s, s.replace("\\", "/"), str(Path(pooltool.__file__).absolute().parent), str(Path(pooltool.__file__).absolute().parent).replace("\\", "/")}
    if len(s) > 2 and s[1] == ":":  # Panda's Filename.from_os_specific form: /d/...
        out.add("/" + s[0].lower() + s[2:].replace("\\", "/"))
    return sorted(out, key=len, reverse=True)


def clean_str(s: str) -> str:
    """Remove machine-specific paths and pooltool's ``-pgN`` widget counters from a string."""
    for v in _pkg_variants():
        s = re.sub(re.escape(v), "<pooltool>", s, flags=re.IGNORECASE)
    s = re.sub(r"(?:[A-Za-z]:)?[/\\][^\"]*?site-packages[/\\]pooltool", "<pooltool>", s)  # any other spelling of the install path
    s = s.replace("\\", "/")
    return _PG_SUFFIX.sub("", s)


def fl(v: Any) -> Any:
    """A Panda vector/matrix/tuple as nested Python lists of floats; scalars unchanged."""
    if isinstance(v, bool | int | str) or v is None:
        return clean_str(v) if isinstance(v, str) else v
    if isinstance(v, float):
        return v
    if hasattr(v, "getNumRows"):  # LMatrix
        return [[float(v.getCell(r, col)) for col in range(v.getNumCols())] for r in range(v.getNumRows())]
    try:
        return [fl(x) for x in v]
    except TypeError:
        return float(v)


def round_f32(x: float) -> float:
    return float(np.float32(x))


# --------------------------------------------------------------------------------------
# Node dump
# --------------------------------------------------------------------------------------

_PG_CALLS: dict[str, list[str]] = {
    "PGItem": ["getFrame", "getActive", "getState"],
    "PGButton": [],
    "PGEntry": ["getText", "getCursorPosition", "getMaxChars", "getMaxWidth", "getNumLines", "getOverflowMode", "getNumRows"],
    "PGSliderBar": ["getMinValue", "getMaxValue", "getValue", "getRatio", "getScrollSize", "getPageSize", "getAxis"],
    "PGScrollFrame": ["getManagePieces", "getAutoHide"],
    "PGVirtualFrame": ["getClipFrame", "getCanvasFrame"],
}
_PG_BASES = {
    "PGButton": ["PGItem", "PGButton"],
    "PGEntry": ["PGItem", "PGEntry"],
    "PGSliderBar": ["PGItem", "PGSliderBar"],
    "PGScrollFrame": ["PGItem", "PGVirtualFrame", "PGScrollFrame"],
    "PGVirtualFrame": ["PGItem", "PGVirtualFrame"],
    "PGItem": ["PGItem"],
    "PGTop": ["PGItem"],
}


def pg_block(node: Any) -> dict[str, Any]:
    tname = node.getType().getName()
    d: dict[str, Any] = {}
    for base in _PG_BASES.get(tname, ["PGItem"]):
        for meth in _PG_CALLS.get(base, []):
            f = getattr(node, meth, None)
            if f is None:
                continue
            try:
                d[meth] = fl(f())
            except Exception:
                pass
    return d


def font_name_of(font: Any) -> str | None:
    """Panda gives these fonts no name; identify them by their (line height, space advance), which differ between the three."""
    if font is None:
        return None
    if "font_ids" not in _STATE:
        from pooltool.ani.fonts import font_paths, load_font

        ids = {}
        for n in font_paths:
            f = load_font(n)
            key = (round(float(f.getLineHeight()), 6), round(float(f.getSpaceAdvance()), 6))
            assert key not in ids, "the fonts are no longer distinguishable by metrics"
            ids[key] = n
        _STATE["font_ids"] = ids
    return _STATE["font_ids"].get((round(float(font.getLineHeight()), 6), round(float(font.getSpaceAdvance()), 6)), font.getName() or "other")


def text_block(tn: Any, *, full: bool = False) -> dict[str, Any]:
    """TextNode layout numbers. ``full`` adds the redundant ones (width, height, 3d corners, flags)."""
    font = tn.getFont()
    d: dict[str, Any] = {
        "text": tn.getText(),
        "font": font_name_of(font),
        "align": int(tn.getAlign()),
        "text_color": fl(tn.getTextColor()),
    }
    if tn.getText() != "":
        # the extents of an empty TextNode are uninitialised memory in Panda: they differ from run to run, so they are not recorded
        d.update({"left": float(tn.getLeft()), "right": float(tn.getRight()), "bottom": float(tn.getBottom()), "top": float(tn.getTop()),
                  "num_rows": int(tn.getNumRows())})
    if tn.hasWordwrap():
        d["wordwrap"] = float(tn.getWordwrap())
    tr = fl(tn.getTransform())
    if tr != IDENTITY4:
        d["transform"] = tr
    if tn.hasShadow():
        d["shadow"] = fl(tn.getShadow())
        d["shadow_color"] = fl(tn.getShadowColor())
    if tn.hasCard():
        d["card_as_set"] = fl(tn.getCardAsSet())
        d["card_color"] = fl(tn.getCardColor())
    if tn.hasFrame():
        d["frame_as_set"] = fl(tn.getFrameAsSet())
    if full:
        d.update({"line_height": float(tn.getLineHeight()), "width": float(tn.getWidth()), "height": float(tn.getHeight()),
                  "upper_left_3d": fl(tn.getUpperLeft3d()), "lower_right_3d": fl(tn.getLowerRight3d()),
                  "slant": float(tn.getSlant()), "glyph_scale": float(tn.getGlyphScale()), "glyph_shift": float(tn.getGlyphShift())})
    return d


IDENTITY4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]


def font_block(font: Any) -> dict[str, Any]:
    d: dict[str, Any] = {
        "name": font.getName(),
        "line_height": float(font.getLineHeight()),
        "space_advance": float(font.getSpaceAdvance()),
    }
    for meth, key in (
        ("getPixelsPerUnit", "pixels_per_unit"),
        ("getScaleFactor", "scale_factor"),
        ("getTextureMargin", "texture_margin"),
        ("getPolyMargin", "poly_margin"),
        ("getPageXSize", "page_x_size"),
        ("getPageYSize", "page_y_size"),
        ("getNumPages", "num_pages"),
        ("getNativeAntialias", "native_antialias"),
        ("getRenderMode", "render_mode"),
        ("getMinfilter", "minfilter"),
        ("getMagfilter", "magfilter"),
        ("getAnisotropicDegree", "anisotropic_degree"),
    ):
        f = getattr(font, meth, None)
        if f is not None:
            try:
                d[key] = fl(f())
            except Exception:
                pass
    return d


def geom_block(node: Any, with_vertices_max: int = 128) -> dict[str, Any]:
    from panda3d.core import GeomVertexReader, Texture, TextureAttrib

    geoms = []
    total = 0
    for i in range(node.getNumGeoms()):
        g = node.getGeom(i)
        vd = g.getVertexData()
        nv = vd.getNumRows()
        total += nv
        faces = sum(g.getPrimitive(k).getNumFaces() for k in range(g.getNumPrimitives()))
        ent: dict[str, Any] = {"vertices": nv, "faces": faces}
        st = node.getGeomState(i)
        ta = st.getAttrib(TextureAttrib)
        if ta is not None and ta.getNumOnStages() > 0:
            tex = ta.getOnTexture(ta.getOnStage(0))
            fn = tex.getFilename()
            ent["texture"] = {"file": clean_str(fn.getBasename()) if fn else "", "size": [tex.getXSize(), tex.getYSize()],
                              "wrap": [int(tex.getWrapU()), int(tex.getWrapV())]}
            if Texture.WMBorderColor in (tex.getWrapU(), tex.getWrapV()):
                ent["texture"]["border_color"] = fl(tex.getBorderColor())
        if nv <= with_vertices_max:
            names = [vd.getFormat().getColumn(j).getName().getName() for j in range(vd.getFormat().getNumColumns())]
            cols: dict[str, Any] = {}
            for colname in ("vertex", "texcoord", "color"):
                if colname in names:
                    rd = GeomVertexReader(vd, colname)
                    vals = []
                    while not rd.isAtEnd():
                        vals.append(fl(rd.getData4f() if colname == "color" else (rd.getData2f() if colname == "texcoord" else rd.getData3f())))
                    if colname == "color" and all(v == vals[0] for v in vals):
                        cols["color_all"] = vals[0]
                    else:
                        cols[colname] = vals
            ent.update(cols)
        geoms.append(ent)
    return {"num_vertices": total, "geoms": geoms}


def light_block(np_: Any) -> dict[str, Any] | None:
    from panda3d.core import AmbientLight, DirectionalLight, LightLensNode, PointLight, Spotlight

    node = np_.node()
    if isinstance(node, AmbientLight | DirectionalLight | PointLight | Spotlight):
        d: dict[str, Any] = {"color": fl(node.getColor()), "priority": int(node.getPriority())}
        for meth, key in (("getSpecularColor", "specular_color"), ("getAttenuation", "attenuation"), ("getExponent", "exponent"),
                          ("getMaxDistance", "max_distance"), ("getDirection", "direction"), ("getPoint", "point")):
            f = getattr(node, meth, None)
            if f is not None:
                try:
                    d[key] = fl(f())
                except Exception:
                    pass
        if isinstance(node, LightLensNode):
            lens = node.getLens()
            d["shadow_caster"] = bool(node.isShadowCaster())
            d["lens"] = {"fov": fl(lens.getFov()), "near": float(lens.getNear()), "far": float(lens.getFar()),
                         "focal_length": float(lens.getFocalLength()), "film_size": fl(lens.getFilmSize()),
                         "aspect_ratio": float(lens.getAspectRatio())}
            if node.isShadowCaster():
                d["shadow_buffer_size"] = fl(node.getShadowBufferSize())
        return d
    return None


def light_attrib_block(np_: Any) -> dict[str, Any] | None:
    from panda3d.core import LightAttrib

    st = np_.getState()
    la = st.getAttrib(LightAttrib)
    if la is None:
        return None
    # sorted: Panda orders the lights of an attrib by pointer, which differs from run to run
    return {"on": sorted(clean_str(la.getOnLight(i).getName()) for i in range(la.getNumOnLights())),
            "off": sorted(clean_str(la.getOffLight(i).getName()) for i in range(la.getNumOffLights())),
            "all_off": bool(la.hasAllOff())}


def render_state_block(np_: Any) -> dict[str, Any]:
    from panda3d.core import (
        ColorAttrib,
        ColorScaleAttrib,
        CullBinAttrib,
        CullFaceAttrib,
        DepthTestAttrib,
        DepthWriteAttrib,
        TransparencyAttrib,
    )

    st = np_.getState()
    d: dict[str, Any] = {}
    cs = st.getAttrib(ColorScaleAttrib)
    if cs is not None:
        d["color_scale"] = fl(cs.getScale())
    ca = st.getAttrib(ColorAttrib)
    if ca is not None:
        d["color_type"] = int(ca.getColorType())
        if ca.getColorType() == ColorAttrib.TFlat:
            d["color"] = fl(ca.getColor())
    ta = st.getAttrib(TransparencyAttrib)
    if ta is not None:
        d["transparency"] = int(ta.getMode())
    cb = st.getAttrib(CullBinAttrib)
    if cb is not None:
        d["bin"] = [cb.getBinName(), int(cb.getDrawOrder())]
    dw = st.getAttrib(DepthWriteAttrib)
    if dw is not None:
        d["depth_write"] = int(dw.getMode())
    dt = st.getAttrib(DepthTestAttrib)
    if dt is not None:
        d["depth_test"] = int(dt.getMode())
    cf = st.getAttrib(CullFaceAttrib)
    if cf is not None:
        d["cull_face"] = int(cf.getActualMode())
    return d


def bounds_of(np_: Any, rel: Any) -> list[Any] | None:
    b = np_.getTightBounds(rel) if rel is not None else np_.getTightBounds(np_)
    if b is None:
        return None
    return [fl(b[0]), fl(b[1])]


class Dumper:
    """Collects nodes of a scene graph into a flat list (depth-first, parents before children)."""

    def __init__(self, rel: Any, *, three_d: bool = False, skip_children_of: tuple[str, ...] = (),
                 before: int | None = None, bounds: bool = True, a2d: Any = None, max_depth: int | None = None,
                 states: bool = True) -> None:
        self.max_depth = max_depth
        self.states = states
        self._geom_seen: dict[str, int] = {}
        self.rel = rel
        self.three_d = three_d
        self.skip_children_of = skip_children_of
        self.before = before
        self.bounds = bounds
        self.a2d = a2d
        self.nodes: list[dict[str, Any]] = []

    def _new(self, np_: Any) -> bool:
        if self.before is None:
            return True
        node = np_.node()
        return (not node.hasPythonTag(_SEEN)) or node.getPythonTag(_SEEN) > self.before

    def dump(self, root: Any) -> None:
        self._walk(root, -1, attach=self._path(root.getParent()) if root.hasParent() else "")

    def _walk(self, np_: Any, parent_idx: int, attach: str | None, depth: int = 0) -> None:
        if not self._new(np_):
            # an old node: only its new descendants are emitted, as roots attached under it
            for ch in np_.getChildren():
                self._walk(ch, -1, attach=self._path(np_))
            return
        idx = self._emit(np_, parent_idx, attach)
        node = np_.node()
        if self.max_depth is not None and depth >= self.max_depth:
            return
        if np_.getName() in self.skip_children_of and np_.getNumChildren() > 0:
            self.nodes[idx]["children_omitted"] = sum(1 for _ in all_paths(np_)) - 1
            return
        for ch in np_.getChildren():
            self._walk(ch, idx, None, depth + 1)
        if self.states and "PG" in node.getType().getName():
            for s in range(node.getNumStateDefs()):
                sd = node.getStateDef(s)
                if sd.isEmpty():
                    continue
                self._walk_state(sd, idx, s, np_)

    def _path(self, np_: Any) -> str:
        parts = []
        cur = np_
        while not cur.isEmpty():
            parts.append(clean_str(cur.getName()))
            cur = cur.getParent() if cur.hasParent() else cur.__class__()
        return "/".join(reversed(parts))

    def _walk_state(self, sd: Any, item_idx: int, state: int, item_np: Any) -> None:
        i = self._emit(sd, item_idx, None, kind="state", state=state, item_np=item_np)
        for ch in sd.getChildren():
            self._walk_in_state(ch, i, item_np)

    def _walk_in_state(self, np_: Any, parent_idx: int, item_np: Any) -> None:
        i = self._emit(np_, parent_idx, None, item_np=item_np, in_state=True)
        for ch in np_.getChildren():
            self._walk_in_state(ch, i, item_np)

    def _emit(self, np_: Any, parent_idx: int, attach: str | None, *, kind: str = "node", state: int | None = None,
              item_np: Any = None, in_state: bool = False) -> int:
        from panda3d.core import GeomNode, TextNode

        node = np_.node()
        tname = node.getType().getName()
        d: dict[str, Any] = {"name": clean_str(np_.getName()), "type": tname, "parent": parent_idx}
        if attach is not None:
            d["attach"] = attach
        if kind == "state":
            d["kind"] = "state"
            d["state"] = state
        pos, hpr, scale = fl(np_.getPos()), fl(np_.getHpr()), fl(np_.getScale())
        if pos != [0.0, 0.0, 0.0]:
            d["pos"] = pos
        if hpr != [0.0, 0.0, 0.0]:
            d["hpr"] = hpr
        if scale != [1.0, 1.0, 1.0]:
            d["scale"] = scale
        if self.three_d:
            q = fl(np_.getQuat())
            if q != [1.0, 0.0, 0.0, 0.0]:
                d["quat"] = q
        if node.isOverallHidden():
            d["hidden"] = True
        if kind == "node" and not in_state and np_.isHidden():
            d["visible"] = False
        if self.bounds:
            if kind == "node" and not in_state:
                if _degenerate(np_, self.rel):
                    d["bounds"] = None
                    d["degenerate"] = True
                else:
                    d["bounds"] = bounds_of(np_, self.rel)
            else:
                # detached state subtree: bounds in the frame of the state root (= the item's frame)
                root = np_ if kind == "state" else _state_root(np_)
                b = np_.getTightBounds(root)
                d["bounds"] = None if b is None else [fl(b[0]), fl(b[1])]
                if self.a2d is not None and item_np is not None and b is not None:
                    d["bounds_a2d"] = _through(item_np, self.a2d, b)
        if isinstance(node, TextNode):
            d["text"] = text_block(node)
        if tname.startswith("PG") and kind == "node":
            d["pg"] = pg_block(node)
            if self.a2d is not None:
                d["to_a2d"] = fl(item_np_mat(np_, self.a2d))
        if isinstance(node, GeomNode):
            gb = geom_block(node)
            key = c._dumps(gb)
            if key in self._geom_seen:
                d["geom"] = {"same_as": self._geom_seen[key]}
            else:
                self._geom_seen[key] = len(self.nodes)
                d["geom"] = gb
        lb = light_block(np_)
        if lb is not None:
            d["light"] = lb
        if kind == "node" and not in_state:
            la = light_attrib_block(np_)
            if la is not None:
                d["lights"] = la
            rs = render_state_block(np_)
            if rs:
                d["state_attribs"] = rs
        self.nodes.append(d)
        return len(self.nodes) - 1


def _degenerate(np_: Any, rel: Any) -> bool:
    """True if the node's net transform is singular (a zero scale, e.g. the empty half of the HUD power bar)."""
    m = np_.getMat(rel)
    return abs(m.getUpper3().determinant()) < 1e-30


def _state_root(np_: Any) -> Any:
    cur = np_
    while cur.hasParent():
        cur = cur.getParent()
    return cur


def item_np_mat(item_np: Any, a2d: Any) -> Any:
    return item_np.getMat(a2d)


def _through(item_np: Any, a2d: Any, b: Any) -> list[Any]:
    """The box ``b`` (in item_np's frame) through the item's transform to ``a2d``, as an axis-aligned box."""
    from panda3d.core import LPoint3f

    m = item_np.getMat(a2d)
    lo, hi = b
    pts = []
    for x in (lo[0], hi[0]):
        for y in (lo[1], hi[1]):
            for z in (lo[2], hi[2]):
                pts.append(m.xformPoint(LPoint3f(x, y, z)))
    mn = [min(p[k] for p in pts) for k in range(3)]
    mx = [max(p[k] for p in pts) for k in range(3)]
    return [[float(v) for v in mn], [float(v) for v in mx]]


def all_paths(root: Any):
    """Every NodePath below and including ``root`` (hidden nodes too: ``findAllMatches`` skips them)."""
    yield root
    for ch in root.getChildren():
        yield from all_paths(ch)


_SEEN = "o01_seen"


def snapshot_keys(*roots: Any) -> int:
    """Remember which nodes exist now. Every node gets a Python tag with the epoch in which it was first seen
    (``NodePath.getKey`` is not stable: it changes whenever Panda frees the path component), and the epoch is returned.
    A dump with ``before=epoch`` then emits only nodes created after that snapshot."""
    _STATE["epoch"] = _STATE.get("epoch", 0) + 1
    epoch = _STATE["epoch"]
    for r in roots:
        for np_ in all_paths(r):
            node = np_.node()
            if not node.hasPythonTag(_SEEN):
                node.setPythonTag(_SEEN, epoch)
    return epoch


def f32ize(x: Any) -> Any:
    """Floats that are exactly representable in f32 (everything Panda hands out) get their shortest f32 decimal form.

    ``0.800000011920929`` (the f32 nearest to 0.8, widened) becomes ``0.8``; a reader parses it as f32 (or as f64 and compares
    within the GuiF32 tolerance). f64 values that are not f32-exact (the Python-side inputs) are untouched.
    """
    if isinstance(x, float):
        if math.isfinite(x) and float(np.float32(x)) == x:
            return float(str(np.float32(x)))
        return x
    if isinstance(x, list):
        return [f32ize(v) for v in x]
    if isinstance(x, dict):
        return {k: f32ize(v) for k, v in x.items()}
    return x


def write_nodes(out: Path, name: str, meta: dict[str, Any], nodes: list[dict[str, Any]]) -> None:
    """``{"meta": {...}, "nodes": [ one node per line ]}``"""
    path = out / SUB / name
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = ['{"meta":' + c._dumps(f32ize(meta)) + ',"nodes":[']
    for i, n in enumerate(nodes):
        lines.append(c._dumps(f32ize(n)) + ("," if i + 1 < len(nodes) else ""))
    lines.append("]}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def write_cases(out: Path, name: str, meta: dict[str, Any], cases: list[Any]) -> None:
    c.write_table(out / SUB / name, f32ize(meta), f32ize(cases))


def common_meta(extra: dict[str, Any] | None = None) -> dict[str, Any]:
    from panda3d.core import PandaSystem

    from pooltool.ani.globals import Global

    win = Global.base.win
    m = {
        "panda3d": PandaSystem.getVersionString(),
        "window_size": [win.getXSize(), win.getYSize()],
        "aspect_ratio": float(Global.base.getAspectRatio()),
        "aspect2d_scale": fl(Global.aspect2d.getScale()),
        "units": "aspect2d: x in [-1.6, 1.6], z in [-1, 1]; render2d: x, z in [-1, 1]",
    }
    if extra:
        m.update(extra)
    return m


# --------------------------------------------------------------------------------------
# 1. Menus
# --------------------------------------------------------------------------------------


class FakeMouse:
    """Stands in for the MouseWatcher that ``BaseMenu._display_button_info`` reads."""

    def __init__(self, x: float, y: float) -> None:
        self.xy = (x, y)

    def getMouse(self):  # noqa: N802
        return self.xy


def dump_new(before: int, *, bounds_rel: Any, three_d: bool = False, roots: list[Any] | None = None,
             skip: tuple[str, ...] = (), max_depth: int | None = None, states: bool = True) -> list[dict[str, Any]]:
    from pooltool.ani.globals import Global

    d = Dumper(bounds_rel, three_d=three_d, before=before, skip_children_of=skip, a2d=Global.aspect2d, max_depth=max_depth, states=states)
    for r in roots or [Global.render2d]:
        d.dump(r)
    return d.nodes


def menu_cases(out: Path) -> None:
    from pooltool.ani.globals import Global
    from pooltool.ani.menu import MenuRegistry
    from pooltool.ani.menu._datatypes import MenuDropdown

    a2d, r2d = Global.aspect2d, Global.render2d

    def fresh(name: str):
        MenuRegistry.hide_all()
        before = snapshot_keys(r2d)
        MenuRegistry.show_menu(name)
        menu = MenuRegistry.get_current_menu()
        boop(2)
        return menu, before

    for name in ("main_menu", "game_setup", "settings"):
        menu, before = fresh(name)
        nodes = dump_new(before, bounds_rel=a2d)
        write_nodes(out, f"menu_{name}.json", common_meta({"screen": f"menu {name}", "bounds_in": "aspect2d",
                    "menu_class": type(menu).__name__}), nodes)

    # scrolled states of the longest menu (canvas moves, scroll bar thumb moves)
    for value in (0.5, 1.0):
        menu, before = fresh("settings")
        menu.area.verticalScroll.setValue(value)
        boop(2)
        nodes = dump_new(before, bounds_rel=a2d, max_depth=3, states=False)
        write_nodes(out, f"menu_settings_scrolled_{str(value).replace('.', '_')}.json",
                    common_meta({"screen": "menu settings", "scroll_value": value, "bounds_in": "aspect2d",
                                 "note": "depth 3 only: backdrop, area, canvas and its element groups, scroll bars; no state definitions"}), nodes)

    # hover: the highlighted button (scale * 11/10) and the info tooltip at the mouse position
    menu, before = fresh("main_menu")
    btn = menu.elements.elements[1].button
    menu._highlight_button(btn, FakeMouse(0.0, 0.0))
    info = menu.elements.elements[1].info_button
    menu._display_button_info(menu.elements.elements[1].description, FakeMouse(-0.2, 0.1))
    boop(1)
    nodes = dump_new(before, bounds_rel=a2d, roots=[r2d])
    write_nodes(out, "menu_main_menu_hover_new_game.json",
                common_meta({"screen": "main menu, mouse over New Game: highlighted button and info tooltip", "mouse_render2d": [-0.2, 0.1],
                             "bounds_in": "aspect2d", "info_button_present": info is not None}), nodes)

    # game setup with the first dropdown's popup open
    menu, before = fresh("game_setup")
    dd = next(e for e in menu.elements.elements if isinstance(e, MenuDropdown))
    dd.dropdown.showPopupMenu()
    boop(2)
    nodes = dump_new(before, bounds_rel=a2d)
    write_nodes(out, "menu_game_setup_popup_open.json",
                common_meta({"screen": "game setup, Game Type dropdown popup open", "bounds_in": "aspect2d"}), nodes)
    dd.dropdown.hidePopupMenu()
    MenuRegistry.hide_all()


# --------------------------------------------------------------------------------------
# 2. HUD
# --------------------------------------------------------------------------------------


def make_ruleset(game_type: Any, enforce_rules: bool = False):
    from pooltool.ruleset import get_ruleset
    from pooltool.ruleset.datatypes import Player

    game = get_ruleset(game_type, enforce_rules=enforce_rules)()
    game.players = [Player("Player 1"), Player("Player 2")]
    return game


def hud_cases(out: Path) -> None:
    from pooltool.ani.globals import Global
    from pooltool.ani.hud import hud
    from pooltool.game.datatypes import GameType
    from pooltool.objects import Ball, BallParams, Cue
    from pooltool.ruleset.datatypes import BallInHandOptions

    a2d, r2d = Global.aspect2d, Global.render2d
    MenuRegistry_hide()
    Global.game = make_ruleset(GameType.NINEBALL)
    before = snapshot_keys(r2d)
    hud.init()
    hud.elements["player_stats"].update(Global.game)
    boop(2)

    def snap(name: str, meta: dict[str, Any]) -> None:
        boop(2)
        nodes = dump_new(before, bounds_rel=a2d)
        write_nodes(out, name, common_meta({"bounds_in": "aspect2d", **meta}), nodes)

    snap("hud_initial.json", {"screen": "HUD after init (help body hidden, hint hidden until the first update_hud task)"})

    # the hint is shown by update_hud every frame; show it as the running game does
    hud.elements["help_text"].help_hint.show()
    snap("hud_hint_shown.json", {"screen": "HUD with the help hint shown (as after the first frame)"})

    hud.toggle_help()
    snap("hud_help_open.json", {"screen": "HUD with the help text open (key h)"})
    hud.toggle_help()

    cue = Cue.default()
    ball = Ball.dummy(id="cue")
    cases = [("a0_b0_theta0_v2", 0.0, 0.0, 0.0, 2.0),
             ("a0.3_b-0.2_theta12.5_v3.456", 0.3, -0.2, 12.5, 3.456),
             ("a-0.45_b0.35_theta60_v7", -0.45, 0.35, 60.0, 7.0),
             ("a0.1_b0.1_theta89.9_v0.05", 0.1, 0.1, 89.9, 0.05)]
    for slug, a, b, theta, v0 in cases:
        cue.a, cue.b, cue.theta, cue.V0 = a, b, theta, v0
        hud.update_cue(cue, ball)
        snap(f"hud_cue_{slug}.json", {"screen": "HUD after update_cue", "cue": {"a": a, "b": b, "theta": theta, "V0": v0},
                                       "ball_R": ball.params.R})

    # log window: three messages (fade finished), then eleven (the oldest is dropped)
    log = hud.elements["log_win"]
    for i, (msg, col) in enumerate([("(0.0) Player 1 breaks", "neutral"), ("(1.5) Foul: cue ball scratched", "bad"),
                                    ("(2.0) Ball 1 pocketed", "good")]):
        log.broadcast_msg(msg, color=log.colors[col])
    for f in list(log.fades.values()):
        f.finish()
    snap("hud_log_3_messages.json", {"screen": "HUD log window with three messages"})
    for i in range(9):
        log.broadcast_msg(f"(3.{i}) message number {i + 4}", color=log.colors["neutral"])
    for f in list(log.fades.values()):
        f.finish()
    snap("hud_log_full.json", {"screen": "HUD log window with ten messages (the first was dropped)"})

    # ball in hand text
    hud.elements["ball_in_hand"].update(BallInHandOptions.ANYWHERE if hasattr(BallInHandOptions, "ANYWHERE") else list(BallInHandOptions)[1])
    snap("hud_ball_in_hand.json", {"screen": "HUD with ball in hand", "option": str(list(BallInHandOptions)[1])})
    hud.elements["ball_in_hand"].update(BallInHandOptions.NONE)

    # player stats with scores and the other player active
    Global.game.score["Player 1"] = 3
    Global.game.score["Player 2"] = 12
    Global.game.active_idx = 1
    hud.elements["player_stats"].update(Global.game)
    snap("hud_player_stats_active_2.json", {"screen": "HUD player stats, player 2 active, scores 3 and 12"})

    hud.destroy()
    Global.game = None


def MenuRegistry_hide():  # noqa: N802
    from pooltool.ani.menu import MenuRegistry

    MenuRegistry.hide_all()


# --------------------------------------------------------------------------------------
# 3. TextOverlays of the modes
# --------------------------------------------------------------------------------------

FONT_OPACITY = None  # read from ani.modes.ball_in_hand (module constant)

# (id, source, kwargs of TextOverlay as the mode passes them)
def overlay_specs() -> list[tuple[str, str, dict[str, Any]]]:
    from pooltool.ani.modes import ball_in_hand as bih

    fo = bih.FONT_OPACITY
    white = (1, 1, 1, fo)
    ins = dict(frame_color=(0, 0, 0, 0.0), title_pos=(0, 0, 0.6), text_fg=white, text_scale=0.05)
    return [
        ("compiling", "animate.py:488", dict(title="Compiling simulation code...", frame_color=(0, 0, 0, 0.4), title_pos=(0, 0, 0))),
        ("calculating", "calculate.py:30", dict(title="Calculating shot...", frame_color=(0, 0, 0, 0.4), title_pos=(0, 0, -0.2))),
        ("purgatory", "purgatory.py:41", dict(title="Click to continue...", frame_color=(0, 0, 0, 0.4), title_pos=(0, 0, -0.2))),
        ("ball_in_hand_select", "ball_in_hand.py:56", dict(title='Select a ball to move. Click to confirm while holding "g".', **ins)),
        ("ball_in_hand_none_movable", "ball_in_hand.py:66", dict(title="No balls are available to move.", **ins)),
        ("ball_in_hand_placement", "ball_in_hand.py:82", dict(title='Move the ball to a valid position. Click to place while holding "g".', **ins)),
        ("ball_in_hand_invalid", "ball_in_hand.py:227", dict(title="Invalid position! Balls cannot overlap.", frame_color=(0, 0, 0, 0.0),
                                                           title_pos=(0, 0, 0.6), text_fg=(1, 0.5, 0.5, 0.9), text_scale=0.05)),
        ("call_shot_not_required", "call_shot.py:63", dict(title="Calling shot not required for this shot.", **ins)),
        ("call_shot_ball", "call_shot.py:72", dict(title='Select a ball to call. Click to confirm while holding "c".', **ins)),
        ("call_shot_pocket", "call_shot.py:143", dict(title='Now select a pocket. Click to confirm while holding "c".', **ins)),
        ("stroke_call_required", "stroke.py:61", dict(title='Shot must be called. Hold "c" to call your shot.', frame_color=(0, 0, 0, 0.3),
                                                      title_pos=(0, 0, 0.6), text_fg=(1, 1, 1, 0.8), text_scale=0.05)),
        ("default_args", "utils.py:36 (TextOverlay defaults)", dict(title="Default overlay")),
    ]


def overlay_cases(out: Path) -> None:
    from pooltool.ani import utils as autils
    from pooltool.ani.camera import cam
    from pooltool.ani.globals import Global
    from pooltool.ani.modes import Mode

    a2d, r2d = Global.aspect2d, Global.render2d
    MenuRegistry_hide()

    for ident, source, kw in overlay_specs():
        before = snapshot_keys(r2d)
        ov = autils.TextOverlay(**kw)
        ov.show()
        boop(2)
        nodes = dump_new(before, bounds_rel=a2d)
        write_nodes(out, f"overlay_{ident}.json", common_meta({"screen": f"TextOverlay {ident}", "source": f"pooltool/ani/{source}",
                                                                "args": {k: fl(v) for k, v in kw.items()}, "bounds_in": "aspect2d"}), nodes)
        ov.titleMenuBackdrop.removeNode()
        ov.titleMenu.removeNode()

    # camera slot overlays: the modes' own methods, with none and with some slots written
    game = boot()
    modes = Global.mode_mgr.modes
    saved_states = dict(cam.states)
    for which, mode_key, method, attr in (("cam_load", Mode.cam_load, "render_camera_load_buttons", "cam_load_slots"),
                                          ("cam_save", Mode.cam_save, "render_camera_save_buttons", "cam_save_slots")):
        for variant, slots in (("slots_2_5", [2, 5]),):
            cam.states.clear()
            for s in slots:
                cam.states[f"save_{s}"] = object()  # only the key matters to the overlay
            before = snapshot_keys(r2d)
            m = modes[mode_key]
            getattr(m, method)()
            ov = getattr(m, attr)
            boop(2)
            nodes = dump_new(before, bounds_rel=a2d)
            write_nodes(out, f"overlay_{which}_{variant}.json",
                        common_meta({"screen": f"{which} slot overlay, written slots {slots}", "source": f"pooltool/ani/modes/{which}.py",
                                     "bounds_in": "aspect2d"}), nodes)
            ov.titleMenuBackdrop.removeNode()
            ov.titleMenu.removeNode()
    cam.states.clear()
    cam.states.update(saved_states)

    # game over screen (mode method, with a winner and with a tie)
    from pooltool.game.datatypes import GameType

    for variant, winner in (("winner", 1), ("tie", None)):
        Global.game = make_ruleset(GameType.NINEBALL, enforce_rules=True)
        Global.game.score["Player 1"] = 4
        Global.game.score["Player 2"] = 9
        from pooltool.ruleset.datatypes import ShotInfo

        Global.game.shot_info = ShotInfo(player=Global.game.players[0], legal=True, reason="", turn_over=True, game_over=True,
                                         winner=Global.game.players[winner] if winner is not None else None,
                                         score=Global.game.score)
        before = snapshot_keys(r2d)
        m = modes[Mode.game_over]
        m.render_game_over_screen()
        boop(2)
        nodes = dump_new(before, bounds_rel=a2d)
        write_nodes(out, f"overlay_game_over_{variant}.json",
                    common_meta({"screen": f"game over screen ({variant})", "source": "pooltool/ani/modes/game_over.py",
                                 "bounds_in": "aspect2d"}), nodes)
        m.exit()
    Global.game = None

    # title of ShotViewer (animate.py:433)
    before = snapshot_keys(r2d)
    t = autils.CustomOnscreenText(text="Press <esc> to continue program execution", pos=(-1.55, -0.93), scale=0.07 * 0.7,
                                  fg=(1, 1, 1, 1), align=autils.TextNode.ALeft if hasattr(autils, "TextNode") else 0, parent=a2d)
    boop(1)
    nodes = dump_new(before, bounds_rel=a2d)
    write_nodes(out, "overlay_shotviewer_title.json", common_meta({"screen": "ShotViewer title", "source": "pooltool/ani/animate.py:433",
                                                                    "bounds_in": "aspect2d"}), nodes)
    t.destroy()
    del game


# --------------------------------------------------------------------------------------
# 4. Text samples in the three fonts
# --------------------------------------------------------------------------------------

FONTS = ["HackNerdFontMono-Regular", "LABTSECS", "LABTSECW", "default_font"]  # the last is Panda's built-in font (cmss12)
ALIGNS = {"left": 0, "right": 1, "center": 2}  # TextNode.ALeft, ARight, ACenter
SCALES = [0.025, 0.04, 0.042, 0.049, 0.05, 0.056, 0.06, 0.063, 0.07, 0.08, 0.105, 0.11, 0.12, 0.2, 0.4, 1.0]


def sample_strings() -> list[str]:
    """Every distinct string the GUI shows (menus, HUD, overlays) plus layout probes."""
    from pooltool.config import SettingsMetadata, settings
    import attrs

    s: list[str] = ["", " ", "A", "W", "i", "l", "0", "(0.000,0.000)", "(0.000, 0.000)", "0.00 deg", "2.00 m/s", "7.00 m/s", "BALL IN HAND",
                    "Player 1: 0", "Player 2: 12", "45.0 fps", "Press 'h' to toggle help"]
    for obj in (settings.graphics, settings.gameplay):
        for f in attrs.fields(obj.__class__):
            md = SettingsMetadata(**f.metadata)
            if md.display_type.value != "none":
                s.append(md.display_name + ":")
                if md.description:
                    s.append(md.description)
    s += ["Main Menu", "New Game", "Settings", "Quit", "Play", "Start Game", "Game Options", "Graphics",
          "Play some pool. Shortcut: n", "View and edit available settings.", "Closes pooltool. Shortcut: esc",
          "Enter the game with the currently selected settings", "Enter to confirm. Esc to cancel.",
          "Error. Not an integer.", "Character limit is 20.", "Eight Ball", "Nine Ball", "Three Cushion", "Snooker", "Sum to Three",
          "7 Ft Showood", "Generic Snooker", "Billiard (work in progress)", "Sum to Three (work in progress)", "*", "1", "9", "empty", "load", "write", "replace",
          "Release key with moused hovered over desired save slot", "Compiling simulation code...", "Calculating shot...", "Click to continue...",
          "Points\n", "Player 1\n4", "Game over! Player 2 wins!", "Game over! Tie game!"]
    for _ident, _src, kw in overlay_specs():
        s.append(kw["title"])
    # help text, verbatim from the HUD
    s += HELP_ROWS
    s += ["The quick brown fox jumps over the lazy dog", "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG", "0123456789",
          "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~", "Wrap probe: aaa bbb ccc ddd eee fff", "line one\nline two\nline three"]
    seen: set[str] = set()
    out = []
    for x in s:
        if x not in seen:
            seen.add(x)
            out.append(x)
    return out


# the rows of Help.init (hud.py), read back from the nodes it creates (_collect_help_rows) so the oracle cannot drift
HELP_ROWS: list[str] = []


PROBE_STRINGS = ["", "A", "W", "i", "0.00 deg", "BALL IN HAND", "Player 1: 12", "New Game", "Enter to confirm. Esc to cancel.",
                 "The quick brown fox jumps over the lazy dog", "Points\n", "line one\nline two\nline three"]
BASE_SCALES = (0.05, 0.07, 1.0)


def text_cases(out: Path) -> None:
    """Layout of every UI string at three scales (left aligned), and of twelve probe strings at every scale and alignment."""
    from direct.gui.OnscreenText import OnscreenText
    from panda3d.core import TextNode

    from pooltool.ani.fonts import load_font
    from pooltool.ani.globals import Global

    global HELP_ROWS
    HELP_ROWS = _collect_help_rows()
    strings = sample_strings()
    a2d = Global.aspect2d
    root = a2d.attachNewNode("text_samples")

    def measure(font: Any, text: str, scale: float, align: int, aname: str) -> dict[str, Any]:
        t = OnscreenText(text=text, font=font, scale=scale, align=align, pos=(0.0, 0.0), parent=root, fg=(1, 1, 1, 1))
        node = t.textNode
        b = t.getTightBounds(a2d)
        o: dict[str, Any] = {"bounds": None if b is None else [fl(b[0]), fl(b[1])]}
        if text != "":  # an empty TextNode's extents are uninitialised memory (differ per run): not recorded
            o.update({"left": float(node.getLeft()), "right": float(node.getRight()), "bottom": float(node.getBottom()), "top": float(node.getTop())})
            if node.getNumRows() != 1:
                o["num_rows"] = int(node.getNumRows())
        first = text.split("\n")[0]
        o["calc_width"] = float(node.calcWidth(first)) if first else 0.0
        t.destroy()
        return {"in": {"text": text, "scale": scale, "align": aname}, "out": o}

    for fname in FONTS:
        font = TextNode.getDefaultFont() if fname == "default_font" else load_font(fname)
        meta = common_meta({"font": fname, "font_block": font_block(font), "alignments": ALIGNS, "scales": SCALES,
                            "base_scales": list(BASE_SCALES), "probe_strings": PROBE_STRINGS,
                            "source": "OnscreenText(text, font, scale, align, pos=(0,0)) under aspect2d; left/right/bottom/top are the "
                                      "TextNode's (unscaled, text units), bounds are the tight bounds in aspect2d; a TextNode's line height is "
                                      "font_block.line_height",
                            "bounds_in": "aspect2d"})
        # one-character advances (TextNode extent of the character alone) for printable ASCII and the Latin-1 supplement
        advances = {}
        tn = TextNode("adv")
        tn.setFont(font)
        for code in list(range(32, 127)) + list(range(160, 256)):
            ch = chr(code)
            tn.setText(ch)
            advances[str(code)] = [float(tn.getRight()) - float(tn.getLeft()), float(tn.getLeft()), float(tn.getRight()),
                                   float(tn.getBottom()), float(tn.getTop()), float(tn.calcWidth(ch))]
        meta["advances_columns"] = ["width", "left", "right", "bottom", "top", "calc_width"]
        meta["advances"] = advances
        cases: list[dict[str, Any]] = []
        for text in strings:
            for scale in BASE_SCALES:
                cases.append(measure(font, text, scale, ALIGNS["left"], "left"))
        for text in PROBE_STRINGS:
            for scale in SCALES:
                for aname, align in ALIGNS.items():
                    if (aname == "left" and scale in BASE_SCALES):
                        continue  # already in the base grid when the probe is also a UI string; harmless to repeat otherwise
                    cases.append(measure(font, text, scale, align, aname))
        write_cases(out, f"text_{fname}.json", meta, cases)

        # word wrap, shadow and style=1 (as game over and the menu text use them)
        wcases: list[dict[str, Any]] = []
        probe = "Wrap probe: aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll mmm nnn ooo ppp"
        for wrap in (4.0, 10.0, 20.0, 55.0):
            for aname, align in ALIGNS.items():
                tn = TextNode("w")
                tn.setFont(font)
                tn.setText(probe)
                tn.setWordwrap(wrap)
                tn.setAlign(align)
                wcases.append({"in": {"text": probe, "wordwrap": wrap, "align": aname},
                               "out": {k: text_block(tn)[k] for k in ("left", "right", "bottom", "top", "num_rows")}})
        for shadow in ((0, 0, 0, 0.5),):
            t = OnscreenText(text="Points\n", style=1, fg=(1, 1, 1, 1), shadow=shadow, pos=(-0.33, 0.36), scale=0.04, font=font, parent=root)
            b = t.getTightBounds(a2d)
            wcases.append({"in": {"text": "Points\n", "style": 1, "shadow": list(shadow), "scale": 0.04},
                           "out": {"text": text_block(t.textNode), "bounds": None if b is None else [fl(b[0]), fl(b[1])]}})
            t.destroy()
        write_cases(out, f"text_{fname}_wrap_shadow.json", meta | {"kind": "word wrap, shadow, style 1", "advances": None, "advances_columns": None},
                    wcases)
    root.removeNode()


def _collect_help_rows() -> list[str]:
    """Run Help.init and read the texts it created (so the strings are exactly the HUD's)."""
    from pooltool.ani.globals import Global
    from pooltool.ani.hud import Help

    h = Help()
    before = snapshot_keys(Global.render2d)
    h.init()
    rows = []
    for np_ in h.help_node.getChildren():
        rows.append(np_.node().getText())
    h.destroy()
    return rows


# --------------------------------------------------------------------------------------
# 5. Widget sampler (DirectGui, as the menus and overlays configure them, plus Panda defaults)
# --------------------------------------------------------------------------------------


def widget_cases(out: Path) -> None:
    """Each file is one holder node ``sampler`` under aspect2d with several widgets side by side (their layout never depends on the
    neighbours). A PGItem's state definitions (ready, depressed, rollover, inactive) are part of every widget dump."""
    from direct.gui.DirectGui import (
        DGG,
        DirectButton,
        DirectCheckButton,
        DirectEntry,
        DirectFrame,
        DirectLabel,
        DirectOptionMenu,
        DirectScrolledFrame,
    )
    from panda3d.core import TextNode

    from pooltool.ani.globals import Global
    from pooltool.ani.menu._datatypes import MenuCheckbox, MenuDropdown, MenuInput

    a2d, r2d = Global.aspect2d, Global.render2d
    MenuRegistry_hide()

    def dump_widget(file: str, screen: str, make, after=None, *, max_depth: int | None = None, states: bool = True, **meta) -> None:
        before = snapshot_keys(r2d)
        holder = a2d.attachNewNode("sampler")
        w = make(holder)
        boop(2)
        if after:
            after(w)
            boop(2)
        d = Dumper(a2d, before=before, a2d=a2d, max_depth=max_depth, states=states)
        d.dump(holder)
        write_nodes(out, file, common_meta({"screen": screen, "bounds_in": "aspect2d", **meta}), d.nodes)
        holder.removeNode()

    # --- frames: every relief with two border widths; the frame style's bevel geometry is in the state definition
    reliefs = {"flat": DGG.FLAT, "raised": DGG.RAISED, "sunken": DGG.SUNKEN, "groove": DGG.GROOVE, "ridge": DGG.RIDGE, "none": None}

    def mk_frames(p):
        fs = []
        for ri, (rname, relief) in enumerate(reliefs.items()):
            for bi, bw in enumerate(((0.1, 0.1), (0.02, 0.02))):
                f = DirectFrame(parent=p, frameSize=(-0.2, 0.2, -0.12, 0.12), relief=relief, borderWidth=bw, frameColor=(0.8, 0.8, 0.8, 1),
                                pos=(-1.2 + 0.5 * ri, 0, 0.5 - 0.5 * bi), text=f"{rname}")
                fs.append(f)
        return fs

    dump_widget("widgets_frames.json", "DirectFrame: relief flat/raised/sunken/groove/ridge/none x borderWidth 0.1 and 0.02 (row 1: 0.1, row 2: 0.02)",
                mk_frames, relief_order=list(reliefs), border_widths=[[0.1, 0.1], [0.02, 0.02]])

    # --- labels and buttons
    def mk_label_button(p):
        ws = [DirectLabel(parent=p, text="Label default", pos=(-1.0, 0, 0.8)),
              DirectLabel(parent=p, text="Padded label", text_align=TextNode.ALeft, scale=0.07, pad=(0.2, 0.2), frameColor=(1, 1, 0.9, 0.8),
                          pos=(-1.0, 0, 0.6)),
              DirectLabel(parent=p, text="Menu label:", scale=0.07, relief=None, text_fg=(0.1, 0.1, 0.1, 1), text_align=TextNode.ALeft,
                          text_font=_font("LABTSECW"), pos=(-1.0, 0, 0.4)),
              DirectLabel(parent=p, text="Two\nlines", scale=0.05, relief=DGG.SUNKEN, pos=(0.3, 0, 0.7)),
              DirectButton(parent=p, text="Default button", pos=(-1.0, 0, 0.1), command=lambda: None),
              DirectButton(parent=p, text=("1", "1", "load", "1"), text_scale=0.6, scale=0.1, frameSize=(-1.2, 1.2, -1.2, 1.2),
                           frameColor=(0.3, 0.6, 0.6, 1.0), pos=(0.2, 0, 0.1), command=lambda: None),
              DirectButton(parent=p, text="No press effect", pressEffect=0, scale=0.07, text_font=_font("LABTSECW"), text_align=TextNode.ALeft,
                           relief=None, pos=(-1.0, 0, -0.2)),
              DirectButton(parent=p, text="Disabled", state=DGG.DISABLED, pos=(-1.0, 0, -0.5))]
        return ws

    dump_widget("widgets_label_button.json", "DirectLabel and DirectButton variants (ready; the four state definitions are in the dump)", mk_label_button)

    # --- option menu: pooltool's dropdown closed and open; Panda defaults open
    def mk_dd(p):
        dd = MenuDropdown.create(name="Game Type", options=["Eight Ball", "Nine Ball", "Three Cushion", "Snooker", "Sum to Three"],
                                 initial_selection="Nine Ball", description="Choose the type of pool game to play.")
        dd.title.reparentTo(p)
        dd.dropdown.reparentTo(p)
        dd.title.setPos(-0.9, 0, 0.5)
        dd.dropdown.setPos(-0.1, 0, 0.5)
        d2 = DirectOptionMenu(parent=p, items=["alpha", "beta", "gamma"], initialitem=0, pos=(0.7, 0, 0.3))
        return dd, d2

    dump_widget("widgets_option_menu_closed.json", "DirectOptionMenu closed: pooltool dropdown (left) and Panda defaults (right)", mk_dd)

    def open_popups(w):
        dd, d2 = w
        dd.dropdown.showPopupMenu()
        dd.dropdown._highlightItem(dd.dropdown.component("item1"), 1)
        d2.showPopupMenu()

    dump_widget("widgets_option_menu_popup_open.json", "DirectOptionMenu popups open; pooltool dropdown with the second item highlighted",
                mk_dd, after=open_popups)

    # --- check buttons: pooltool's checkbox unchecked / checked, Panda default
    def mk_cb(p):
        ws = []
        for i, state in enumerate((False, True)):
            cb = MenuCheckbox.create(name="Enforce Rules", initial_state=state, description="Whether to enforce game rules or allow free play.")
            cb.title.reparentTo(p)
            cb.checkbox.reparentTo(p)
            cb.title.setPos(-0.9, 0, 0.5 - 0.2 * i)
            cb.checkbox.setPos(-0.1, 0, 0.5 - 0.2 * i)
            ws.append(cb)
        ws.append(DirectCheckButton(parent=p, text="Option", pos=(0.5, 0, 0.3)))
        return ws

    dump_widget("widgets_check_button.json", "DirectCheckButton: pooltool checkbox unchecked (row 1), checked (row 2), Panda default (right)", mk_cb)

    # --- entries: pooltool input in four states + Panda default
    def mk_entries(p):
        ws = []
        for i, (text, msg) in enumerate((("45", False), ("", False), ("123456789012345678901234567890", False), ("45", True))):
            mi = MenuInput.create(name="Frame Rate", initial_value=text, description="Target frames per second when the application window is active.",
                                  command=lambda t: t)
            mi.title.reparentTo(p)
            mi.direct_entry.reparentTo(p)
            z = 0.7 - 0.3 * i
            mi.title.setPos(-0.9, 0, z)
            mi.direct_entry.setPos(-0.1, 0, z)
            mi.message.setPos(-0.1, 0, z + 0.08)
            if msg:
                mi.message.show()
            ws.append(mi)
        ws.append(DirectEntry(parent=p, initialText="hello", width=12, pos=(0.6, 0, 0.3), scale=0.05))
        return ws

    dump_widget("widgets_entry.json", "DirectEntry: pooltool input with '45', empty, a 30-character text, '45' with the message label shown; "
                "Panda default entry (right)", mk_entries)

    # --- scrolled frames, as the menu builds them and a small-canvas one (scroll bars hidden)
    def mk_sf(p, canvas=(-1, 1, -3, 1)):
        sf = DirectScrolledFrame(parent=p, frameColor=(1, 1, 1, 0.2), canvasSize=canvas, frameSize=(-1, 1, -0.9, 0.3), scrollBarWidth=0.04,
                                 horizontalScroll_frameSize=(0, 0, 0, 0))
        sf.verticalScroll["pageSize"] = 0.05
        DirectLabel(parent=sf.getCanvas(), text="top of canvas", pos=(-0.5, 0, 0.8), scale=0.1)
        DirectLabel(parent=sf.getCanvas(), text="bottom of canvas", pos=(-0.5, 0, -2.8), scale=0.1)
        return sf

    dump_widget("widgets_scrolled_frame.json", "DirectScrolledFrame as the menu builds it (value 0), and a Panda-default one", 
                lambda p: [mk_sf(p), DirectScrolledFrame(parent=p, canvasSize=(-2, 2, -2, 2), frameSize=(-0.5, 0.5, -0.5, 0.5), pos=(1.3, 0, 0))])
    for v in (0.25, 0.5, 1.0):
        dump_widget(f"widgets_scrolled_frame_value_{str(v).replace('.', '_')}.json", f"DirectScrolledFrame as the menu builds it, value {v} "
                    "(depth 3 only: canvas position and scroll bar thumb)",
                    lambda p: mk_sf(p), after=lambda sf, v=v: sf.verticalScroll.setValue(v), max_depth=3, states=False, scroll_value=v)
    dump_widget("widgets_scrolled_frame_small_canvas.json", "DirectScrolledFrame whose canvas fits (scroll bars auto-hidden)",
                lambda p: mk_sf(p, canvas=(-1, 1, -0.5, 0.2)))


def _font(name: str):
    from pooltool.ani.fonts import load_font

    return load_font(name)


# --------------------------------------------------------------------------------------
# 6. The racked table of every game (scene graph of port/gui.md section 10)
# --------------------------------------------------------------------------------------


def scene_cases(out: Path) -> None:
    from pooltool.ani.animate import Interface  # noqa: F401
    from pooltool.ani.collision import cue_avoid
    from pooltool.ani.globals import Global
    from pooltool.ani.hud import hud
    from pooltool.ani.modes import Mode
    from pooltool.ani.scene import visual
    from pooltool.layouts import get_rack
    from pooltool.objects import Cue
    from pooltool.objects.table.collection import prebuilt_specs
    from pooltool.objects.table.datatypes import Table
    from pooltool.system.datatypes import System, multisystem

    game = boot()
    MenuRegistry_hide()
    render = Global.render

    first = True
    for gt in c.GAMES:
        tname = c.GAME_TABLE[gt]
        ruleset = make_ruleset(gt)
        table = Table.from_table_specs(prebuilt_specs(tname))
        c.seed_globals(SEED)
        balls = get_rack(game_type=gt, table=table, ball_params=None, ballset=None, spacing_factor=1e-3)
        cue = Cue.from_game_type(gt)
        cue.cue_ball_id = ruleset.shot_constraints.cueball(balls)
        shot = System(table=table, balls=balls, cue=cue)
        game.attach_system(shot)
        game.attach_ruleset(ruleset)

        before_scene = snapshot_keys(render)
        game.create_scene()
        visual.cue.hide()
        cue_avoid.init_collisions()

        slug = c.game_slug(gt)
        meta = common_meta({"game": gt.value, "table": tname.value, "seed": SEED, "bounds_in": "render",
                            "table_w": table.w, "table_l": table.l, "table_height": table.height,
                            "ball_ids": list(balls),
                            "state": "after create_scene, cue hidden, cue_avoid.init_collisions (as Game._enter_game, before aim mode)",
                            "omitted": "children of room and floor (see scene_environment.json)"})
        d = Dumper(render, three_d=True, before=before_scene, skip_children_of=("room", "floor"), a2d=Global.aspect2d)
        d.dump(render)
        meta["camera"] = _camera_block()
        write_nodes(out, f"scene_{slug}.json", meta, d.nodes)

        if first:
            # the room and floor internals once (identical for every game apart from their position)
            envd = Dumper(render, three_d=True, bounds=True)
            for name in ("room", "floor"):
                envd.dump(next(p for p in all_paths(render) if p.getName() == name))
            write_nodes(out, "scene_environment.json", common_meta({"bounds_in": "render", "game": gt.value, "table": tname.value,
                                                                     "note": "room and floor with their glb node trees"}), envd.nodes)
            first = False

        # the same scene in aim mode (cue stick shown and placed)
        Global.mode_mgr.change_mode(Mode.aim)
        d2 = Dumper(render, three_d=True)
        for name in ("cue_stick_focus", "camera_fixation"):
            d2.dump(next(p for p in all_paths(render) if p.getName() == name))
        meta2 = dict(meta)
        meta2["state"] = "after change_mode(aim): the cue stick subtree and the camera fixation subtree (everything else is as in the start file)"
        meta2["omitted"] = "all other nodes, unchanged"
        meta2["camera"] = _camera_block()
        write_nodes(out, f"scene_{slug}_aim.json", meta2, d2.nodes)
        Global.mode_mgr.change_mode(Mode.menu)  # leaves aim; menu mode's enter shows the main menu
        MenuRegistry_hide()

        game.close_scene()
    multisystem.reset()


def _camera_block() -> dict[str, Any]:
    from pooltool.ani.camera import cam
    from pooltool.ani.globals import Global

    base = Global.base
    lens = base.camLens
    d: dict[str, Any] = {
        "cam_pos_render": fl(base.cam.getPos(Global.render)),
        "cam_hpr_render": fl(base.cam.getHpr(Global.render)),
        "lens": {"fov": fl(lens.getFov()), "near": float(lens.getNear()), "far": float(lens.getFar()),
                 "aspect_ratio": float(lens.getAspectRatio()), "film_size": fl(lens.getFilmSize()), "focal_length": float(lens.getFocalLength())},
    }
    try:
        fx = cam.fixation
        d["fixation_pos"] = fl(fx.getPos())
        d["fixation_hpr"] = fl(fx.getHpr())
        d["cam_local_pos"] = fl(cam.node.getPos())
        d["cam_local_hpr"] = fl(cam.node.getHpr())
        d["phi"] = float(cam.phi)
        d["theta"] = float(cam.theta)
    except Exception:
        pass
    return d


# --------------------------------------------------------------------------------------
# 7. Frame-rate meter
# --------------------------------------------------------------------------------------


def frame_rate_meter_case(out: Path) -> None:
    from pooltool.ani.globals import Global

    base = Global.base
    m = getattr(base, "frameRateMeter", None)
    info: dict[str, Any] = {"present": m is not None}
    nodes: list[dict[str, Any]] = []
    if m is not None:
        for meth, key in (("getUpdateInterval", "update_interval"), ("getTextColor", "text_color"), ("getFont", "font"),
                          ("getPixelsPerUnit", "pixels_per_unit"), ("getAlign", "align")):
            f = getattr(m, meth, None)
            if f is not None:
                try:
                    v = f()
                    info[key] = fl(v) if key != "font" else (v.getName() if v else None)
                except Exception:
                    pass
        info["type"] = m.getType().getName()
    write_nodes(out, "frame_rate_meter.json", common_meta({"screen": "FrameRateMeter (show-frame-rate-meter #t)", "meter": info,
                                                            "note": "the meter draws in its own display region; its text is '{fps:.1f} fps'"}), nodes)


# --------------------------------------------------------------------------------------


def generate(out: Path) -> None:
    c.say("[gui_layout] booting offscreen Panda ...")
    boot()
    menu_cases(out)
    c.say("[gui_layout] menus done")
    hud_cases(out)
    c.say("[gui_layout] hud done")
    overlay_cases(out)
    c.say("[gui_layout] overlays done")
    widget_cases(out)
    c.say("[gui_layout] widgets done")
    text_cases(out)
    c.say("[gui_layout] text done")
    frame_rate_meter_case(out)
    scene_cases(out)
    c.say("[gui_layout] scenes done")


if __name__ == "__main__":
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    generate(ap.parse_args().out)
