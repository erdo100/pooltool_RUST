"""Reference data of the 2D layer, text and fonts (package G02) -> fixtures/gui/g02/.

The tables of ``fixtures/gui/layout/text_*.json`` (package O01) record what a ``TextNode`` reports for whole
strings. This generator adds what a port needs to rebuild Panda's text engine from the font files:

* ``glyphs_<font>.json``   per character of printable ASCII and the Latin-1 supplement, the one-character
                           ``TextNode`` width (HarfBuzz advance, 26.6 fixed point on the scaled grid), the hinted
                           advance ``calcWidth`` (what word wrap uses) and the quad of the glyph (tight bounds of
                           the generated geometry; ``null`` for glyphs without a bitmap)
* ``kerning_<font>.json``  every ordered pair of those characters whose two-character width differs from the sum
                           of the two one-character widths (HarfBuzz shapes the whole run, so this is the kerning
                           that Panda applies), in 26.6 units of the scaled grid
* ``geoms.json``           the generated geometry (vertices, uvs, colour, transparency) of ``OnscreenText`` with
                           card, frame, shadow, roll, a two-valued scale, several rows and alignments
* ``frame_rate_meter.json`` ``FrameRateMeter``: its configuration variables, text transform, card and the extents
                           of the text for a few frame rates

Like ``gen_g01.py`` this generator needs only Panda3D (no pooltool import, no window, no OpenGL): it reads the font
files of ``assets/fonts`` and the compiled-in default font.

Run it with the oracle environment:

    .\\oracle\\run.ps1 oracle\\gen_g02.py        (after oracle\\setup.ps1)

Files are written as one JSON document each, ``meta`` first, LF line endings.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

from panda3d.core import (
    ColorAttrib,
    ConfigVariableBool,
    ConfigVariableDouble,
    ConfigVariableInt,
    ConfigVariableString,
    DynamicTextFont,
    Filename,
    FrameRateMeter,
    GeomVertexReader,
    Mat4,
    NodePath,
    Point3,
    TextNode,
    TransparencyAttrib,
    Vec3,
    loadPrcFileData,
)

loadPrcFileData("", "window-type none\naudio-library-name null\nnotify-level fatal")

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "fixtures" / "gui" / "g02"
# The hinted glyph boxes (see glyph_tables) are also a runtime table of the port.
BOXES = ROOT / "crates" / "pooltool_gui" / "src" / "panda" / "data" / "hinted_glyph_boxes.tsv"
FONT_DIR = ROOT / "assets" / "fonts"

# (name, pixels per unit as pooltool uses the font, file)
FONTS = [
    ("HackNerdFontMono-Regular", 40.0, FONT_DIR / "HackNerdFontMono-Regular.ttf"),
    ("LABTSECS", 40.0, FONT_DIR / "LABTSECS.ttf"),
    ("LABTSECW", 90.0, FONT_DIR / "LABTSECW.ttf"),  # the menu sets 90 while the font has no pages (BaseMenu)
    ("LABTSECW_40", 40.0, FONT_DIR / "LABTSECW.ttf"),
    ("default_font", 40.0, None),  # Panda's compiled-in font (Perspective Sans)
]

CHARS = list(range(32, 127)) + list(range(160, 256))


def load(name: str, ppu: float, path: Path | None) -> DynamicTextFont:
    if path is None:
        font = TextNode.getDefaultFont()
    else:
        font = DynamicTextFont(Filename.fromOsSpecific(str(path)))
        font.setName(name)
    if font.getPixelsPerUnit() != ppu:
        font.setPixelsPerUnit(ppu)
    return font


def write(name: str, meta: dict, key: str, body, per_line: bool = True) -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    meta = dict(meta)
    lines = ['{"meta": ' + json.dumps(meta) + ', "' + key + '": [']
    lines.append(",\n".join(json.dumps(c) for c in body))
    lines.append("]}")
    (OUT / name).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{name}: {len(body)} entries")


def f32(x: float) -> float:
    return float(x)


def single(font, text: str) -> TextNode:
    tn = TextNode("g")
    tn.setFont(font)
    tn.setText(text)
    return tn


def glyph_tables() -> None:
    box_lines = []
    for name, ppu, path in FONTS:
        font = load(name, ppu, path)
        sf = font.getScaleFactor()
        unit = ppu * sf * 64.0  # one 26.6 unit of the scaled grid, in 1/unit text units
        glyphs = []
        for code in CHARS:
            tn = single(font, chr(code))
            width = tn.getRight() - tn.getLeft()
            gen = NodePath(tn.generate())
            b = gen.getTightBounds()
            quad = None if b is None else [f32(b[0][0]), f32(b[0][2]), f32(b[1][0]), f32(b[1][2])]
            glyphs.append({"code": code, "width": f32(width), "units": round(width * unit),
                           "calc_width": f32(tn.calcWidth(chr(code))), "quad": quad})
            # what FreeType's hinting made of the glyph: the advance in whole pixels (calcWidth) and the bitmap it
            # rendered (left, top at the font size, width, rows; zeros for a glyph without bitmap)
            fppu = ppu * sf
            adv = round(tn.calcWidth(chr(code)) * fppu)
            key = "default_font" if path is None else path.stem
            if quad is not None:
                margin = font.getTextureMargin()
                left = round(quad[0] * fppu)
                top = round(quad[3] * fppu)
                w = round(((quad[2] - quad[0]) * ppu - 2 * margin) * sf)
                h = round(((quad[3] - quad[1]) * ppu - 2 * margin) * sf)
            else:
                left = top = w = h = 0
            box_lines.append("\t".join(str(v) for v in (key, round(fppu), code, adv, left, top, w, h)))
        meta = {"font": name, "pixels_per_unit": ppu, "scale_factor": sf, "units_per_text_unit": unit,
                "line_height": f32(font.getLineHeight()), "space_advance": f32(font.getSpaceAdvance()),
                "texture_margin": font.getTextureMargin(), "poly_margin": f32(font.getPolyMargin()),
                "panda3d": "1.11.0.dev4085",
                "note": "width = TextNode right - left of the character alone; units = round(width * units_per_text_unit); "
                        "quad = [x0, z0, x1, z1] of the generated geometry in text units at scale 1"}
        write(f"glyphs_{name}.json", meta, "glyphs", glyphs)

        # kerning: pair widths against the sum of the single widths
        single_units = {g["code"]: g["units"] for g in glyphs}
        pairs = []
        tn = TextNode("k")
        tn.setFont(font)
        for a in CHARS:
            for b in CHARS:
                if b == 32:
                    continue  # Panda strips the trailing space of a row: the width does not contain it
                tn.setText(chr(a) + chr(b))
                u = round((tn.getRight() - tn.getLeft()) * unit)
                d = u - single_units[a] - single_units[b]
                if d != 0:
                    pairs.append([a, b, d])
        meta = {"font": name, "pixels_per_unit": ppu, "scale_factor": sf, "units_per_text_unit": unit,
                "note": "[first, second, delta] in 26.6 units of the scaled grid for every ordered pair of the characters of "
                        "glyphs_<font>.json whose two-character width differs from the sum of the single widths; "
                        "all other pairs have delta 0. Pairs whose second character is a space are not listed: a trailing space is "
                        "dropped from the row (TextProperties preserve_trailing_whitespace is off), so they cannot be measured this way"}
        write(f"kerning_{name}.json", meta, "pairs", pairs)
    # LABTSECW at 40 and 90 pixels per unit are two sizes of one font file: both stay in the table.
    BOXES.parent.mkdir(parents=True, exist_ok=True)
    header = ("# font file stem, pixels per em (pixels_per_unit * scale_factor), character code, hinted advance in pixels, "
              "bitmap_left, bitmap_top, bitmap width, bitmap rows: what FreeType makes of the glyph with the font's hinting, as Panda3D "
              "placed it (oracle/gen_g02.py). Used by DynamicTextFont because the TrueType bytecode interpreter is not ported.\n")
    BOXES.write_text(header + "\n".join(box_lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{BOXES.name}: {len(box_lines)} entries")


# --------------------------------------------------------------------------------------
# generated geometry
# --------------------------------------------------------------------------------------


def dump_geoms(np_root: NodePath, ref: NodePath) -> list:
    """Every Geom below ``np_root`` (and ``np_root`` itself when it is a GeomNode): vertices after the net transform,
    uvs, vertex colours (Panda flattens the text colour into the vertices) or the flat colour, transparency mode."""
    from panda3d.core import TextureAttrib

    out = []
    paths = list(np_root.findAllMatches("**/+GeomNode"))
    if np_root.node().isGeomNode():
        paths.insert(0, np_root)
    for gnp in paths:
        node = gnp.node()
        xform = gnp.getNetTransform().getMat()
        state = gnp.getNetState()
        for i in range(node.getNumGeoms()):
            geom = node.getGeom(i)
            net = state.compose(node.getGeomState(i))
            col = net.getAttrib(ColorAttrib)
            tr = net.getAttrib(TransparencyAttrib)
            vd = geom.getVertexData()
            rv = GeomVertexReader(vd, "vertex")
            tex = GeomVertexReader(vd, "texcoord") if vd.hasColumn("texcoord") else None
            cr = GeomVertexReader(vd, "color") if vd.hasColumn("color") else None
            verts = []
            while not rv.isAtEnd():
                p = xform.xformPoint(Point3(rv.getData3()))
                v = {"p": [f32(p[0]), f32(p[1]), f32(p[2])]}
                if tex is not None:
                    t = tex.getData2()
                    v["uv"] = [f32(t[0]), f32(t[1])]
                if cr is not None:
                    c = cr.getData4()
                    v["color"] = [f32(c[0]), f32(c[1]), f32(c[2]), f32(c[3])]
                verts.append(v)
            prims = []
            for k in range(geom.getNumPrimitives()):
                pr = geom.getPrimitive(k)
                prims.append({"type": type(pr).__name__, "indices": [pr.getVertex(j) for j in range(pr.getNumVertices())]})
            rgba = list(col.getColor()) if col is not None and col.getColorType() == ColorAttrib.TFlat else None
            tex_attr = net.getAttrib(TextureAttrib)
            out.append({"vertices": verts, "primitives": prims, "flat_color": rgba,
                        "transparency": int(tr.getMode()) if tr is not None else 0,
                        "has_texture": tex_attr is not None and not tex_attr.isOff()})
    return out


def geom_cases() -> None:
    from direct.gui.OnscreenText import OnscreenText

    cases = []
    root = NodePath("aspect2d")
    root.setScale(0.625, 1, 1)

    def add(label: str, font_name: str, ppu: float, path, **kw) -> None:
        font = load(font_name, ppu, path)
        t = OnscreenText(font=font, parent=root, **kw)
        node = t.textNode
        b = t.getTightBounds(root)
        entry = {
            "label": label,
            "font": font_name,
            "in": {k: (list(v) if isinstance(v, tuple) else v) for k, v in kw.items()},
            "extents": {"left": f32(node.getLeft()), "right": f32(node.getRight()), "bottom": f32(node.getBottom()),
                        "top": f32(node.getTop()), "rows": node.getNumRows()},
            "bounds": None if b is None else [[f32(x) for x in b[0]], [f32(x) for x in b[1]]],
            "geoms": dump_geoms(NodePath(node.generate()), root),
        }
        if node.hasCard():
            c = node.getCardActual()
            entry["card_actual"] = [f32(x) for x in c]
        if node.hasFrame():
            c = node.getFrameActual()
            entry["frame_actual"] = [f32(x) for x in c]
        cases.append(entry)
        t.destroy()

    hack = ("HackNerdFontMono-Regular", 40.0, FONT_DIR / "HackNerdFontMono-Regular.ttf")
    sans = ("LABTSECS", 40.0, FONT_DIR / "LABTSECS.ttf")
    wide = ("LABTSECW", 90.0, FONT_DIR / "LABTSECW.ttf")
    add("plain", *sans, text="Hello, World", scale=0.07, fg=(1, 1, 1, 1), pos=(0.1, -0.2), align=TextNode.ALeft)
    add("center", *hack, text="BALL IN HAND", scale=0.05, fg=(0.5, 1, 0.5, 1), pos=(0, 0.3), align=TextNode.ACenter)
    add("right", *wide, text="Player 1: 12", scale=0.06, fg=(1, 1, 1, 1), pos=(1.55, -0.18), align=TextNode.ARight)
    add("alpha", *sans, text="fade", scale=0.04, fg=(0.2, 0.8, 0.2, 0.5), pos=(0, 0), align=TextNode.ALeft)
    add("card", *sans, text="Cards", scale=0.07, fg=(0, 0, 0, 1), bg=(1, 1, 1, 0.7), pos=(0.2, 0.2), align=TextNode.ALeft)
    add("card_opaque", *sans, text="Opaque", scale=0.07, fg=(0, 0, 0, 1), bg=(1, 1, 0.5, 1), pos=(0.2, 0.2), align=TextNode.ALeft)
    add("frame", *sans, text="Framed", scale=0.07, fg=(1, 1, 1, 1), frame=(1, 0, 0, 1), pos=(0, 0), align=TextNode.ALeft)
    add("shadow", *hack, text="Points\n", style=1, fg=(1, 1, 1, 1), shadow=(0, 0, 0, 0.5), pos=(-0.33, 0.36), scale=0.04, align=TextNode.ALeft)
    add("shadow_offset", *sans, text="Shade", scale=0.1, fg=(1, 1, 1, 1), shadow=(0, 0, 0, 1), shadowOffset=(0.1, 0.05), pos=(0, 0))
    add("rows", *sans, text="line one\nline two\nline three", scale=0.05, fg=(1, 1, 1, 1), pos=(0, 0.5), align=TextNode.ALeft)
    add("rows_center", *sans, text="line one\nlonger line two\nl3", scale=0.05, fg=(1, 1, 1, 1), pos=(0, 0.5), align=TextNode.ACenter)
    add("rows_right", *sans, text="line one\nlonger line two\nl3", scale=0.05, fg=(1, 1, 1, 1), pos=(0, 0.5), align=TextNode.ARight)
    add("roll", *sans, text="Rolled", scale=0.07, fg=(1, 1, 1, 1), roll=30, pos=(0.1, 0.1), align=TextNode.ALeft)
    add("scale2", *sans, text="Stretched", scale=(0.05, 0.1), fg=(1, 1, 1, 1), pos=(0, 0), align=TextNode.ALeft)
    add("wordwrap", *sans, text="Wrap probe: aaa bbb ccc ddd eee fff ggg hhh iii jjj", scale=0.05, fg=(1, 1, 1, 1), pos=(0, 0),
        align=TextNode.ALeft, wordwrap=12)
    add("default_font", "default_font", 40.0, None, text="Default Font fi fl", scale=0.07, fg=(1, 1, 1, 1), pos=(0, 0), align=TextNode.ALeft)
    add("spaces", *hack, text="  two  spaces ", scale=0.05, fg=(1, 1, 1, 1), pos=(0, 0), align=TextNode.ALeft)
    add("empty", *hack, text="", scale=0.05, fg=(1, 1, 1, 1), pos=(0, 0), align=TextNode.ALeft)
    meta = {"panda3d": "1.11.0.dev4085", "aspect2d_scale": [0.625, 1, 1],
            "note": "OnscreenText cases as pooltool builds them (CustomOnscreenText); bounds and vertices in the frame of the "
                    "parent (a node with scale (0.625, 1, 1)); vertex p = [x, y, z] after the text transform; primitives list "
                    "vertex indices; transparency 0 none, 1 alpha"}
    write("geoms.json", meta, "cases", cases)


def frame_rate_meter() -> None:
    # The configuration variables are declared by Panda itself (panda/src/grutil/config_grutil.cxx): update interval
    # 1.5, text pattern "%0.1f fps", layer sort 1000, scale 0.05, side margins 0.5, milliseconds off. They are not
    # read back here (declaring a ConfigVariable from Python would override the default Panda sees).
    cfg = {
        "frame-rate-meter-milliseconds": False,
        "frame-rate-meter-update-interval": 1.5,
        "frame-rate-meter-text-pattern": "%0.1f fps",
        "frame-rate-meter-layer-sort": 1000,
        "frame-rate-meter-scale": 0.05,
        "frame-rate-meter-side-margins": 0.5,
    }
    meter = FrameRateMeter("meter")
    m = TextNode.getTransform(meter)
    cases = []
    for text in ["0.0 fps", "45.0 fps", "59.9 fps", "60.0 fps", "144.0 fps", "1000.0 fps"]:
        meter.setText(text)
        cases.append({
            "text": text,
            "left": f32(meter.getLeft()), "right": f32(meter.getRight()),
            "bottom": f32(meter.getBottom()), "top": f32(meter.getTop()),
            "card_actual": [f32(x) for x in meter.getCardActual()],
            "geom_bounds": (lambda b: None if b is None else [[f32(x) for x in b[0]], [f32(x) for x in b[1]]])(
                NodePath(meter.generate()).getTightBounds()),
        })
    meter2 = FrameRateMeter("meter2")
    font = meter2.getFont()
    meta = {
        "config": cfg,
        "transform": [[f32(m.getCell(r, c)) for c in range(4)] for r in range(4)],
        "align": int(meter2.getAlign()),
        "card_color": [f32(x) for x in meter2.getCardColor()],
        "has_card": bool(meter2.hasCard()),
        "text_color": [f32(x) for x in meter2.getTextColor()],
        "font": font.getName(),
        "line_height": f32(font.getLineHeight()),
        "initial_text": meter2.getText(),
        "note": "FrameRateMeter in a headless process (the meter draws in its own display region with an orthographic lens "
                "x in [-2, 0], z in [-2, 0] scaled by height/width): text transform, card and extents; show-frame-rate-meter "
                "is what pooltool's SystemConfig sets",
    }
    write("frame_rate_meter.json", meta, "cases", cases)


if __name__ == "__main__":
    only = set(sys.argv[1:])  # optional: glyphs, geoms, meter
    if not only or "glyphs" in only:
        glyph_tables()
    if not only or "geoms" in only:
        geom_cases()
    if not only or "meter" in only:
        frame_rate_meter()
    sys.exit(0)
