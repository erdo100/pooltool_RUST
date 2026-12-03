"""Reference data of work package G05 (DirectGui widgets, alignTo, TextOverlay) -> fixtures/g05/.

One table:

* ``g05/align_to.json`` (case table, GuiF32 output): ``pooltool.ani.utils.alignTo`` on the three kinds of
  node it handles: a ``DirectFrame`` (a ``PGItem``, aligned by its frame), a card (a node with geometry,
  aligned by its tight bounds) and an empty node (aligned by its position). The object and the other node
  hang under parents with different positions and scales, so that the coordinate spaces matter.
  ``in = {"obj": kind, "other": kind, "self_pos": name, "other_pos": name | null, "gap": [x, z]}``;
  ``out = [x, y, z]`` is the position of ``obj`` afterwards (its own, local, position); ``OO`` (the origin) is
  not a pair, so with a ``PGItem`` as either node Python raises ``TypeError``.

The widget layouts themselves (``fixtures/gui/layout/widgets_*.json``, ``overlay_*.json``) are package
O01's; this generator adds only what they do not cover.

    .\\oracle\\run.ps1 oracle\\gen_g05.py                 -> fixtures/g05/
    .\\oracle\\run.ps1 oracle\\gen_g05.py --out some\\dir  -> some\\dir/g05/
"""

from __future__ import annotations

from pathlib import Path

import common as c
from panda3d.core import CardMaker, NodePath, loadPrcFileData

loadPrcFileData("", "window-type offscreen\naudio-library-name null\nnotify-level fatal\nwin-size 1400 875")

SUB = "g05"

ANCHORS = ["LL", "UL", "LR", "UR", "C", "CL", "CR", "CB", "CT", "OO"]
KINDS = ["frame", "card", "empty"]
GAPS = [(0.0, 0.0), (0.1, 0.05)]
FRAME = (-0.3, 0.5, -0.2, 0.4)


def make(kind: str, parent, name: str, pos, scale):
    from direct.gui.DirectGui import DirectFrame

    if kind == "frame":
        np_ = DirectFrame(parent=parent, frameSize=FRAME)
    elif kind == "card":
        cm = CardMaker(name)
        cm.setFrame(*FRAME)
        np_ = parent.attachNewNode(cm.generate())
    else:
        np_ = parent.attachNewNode(name)
    np_.setPos(*pos)
    np_.setScale(scale)
    return np_


def generate(out: Path) -> None:
    from direct.showbase.ShowBase import ShowBase

    from pooltool.ani import utils as autils

    base = ShowBase()
    root = base.aspect2d.attachNewNode("g05")
    anchors = {name: getattr(autils, name) for name in ANCHORS}
    cases = []
    for obj_kind in KINDS:
        for other_kind in KINDS:
            for sname in ANCHORS:
                for oname in [None, *ANCHORS]:
                    for gap in GAPS:
                        p_other = root.attachNewNode("p_other")
                        p_other.setPos(0.2, 0.0, 0.1)
                        p_other.setScale(0.8)
                        p_obj = root.attachNewNode("p_obj")
                        p_obj.setPos(-0.5, 0.0, 0.3)
                        p_obj.setScale(1.5)
                        other = make(other_kind, p_other, "other", (0.3, 0.0, -0.2), 0.5)
                        obj = make(obj_kind, p_obj, "obj", (0.1, 0.0, 0.2), 0.07)
                        inp = {"obj": obj_kind, "other": other_kind, "self_pos": sname, "other_pos": oname, "gap": list(gap)}
                        try:
                            autils.alignTo(obj, other, anchors[sname], None if oname is None else anchors[oname], gap=gap)
                        except Exception as e:  # noqa: BLE001  (OO with a PGItem: `0[0]` is a TypeError)
                            cases.append({"in": inp, "error": type(e).__name__})
                        else:
                            pos = obj.getPos()
                            cases.append({"in": inp, "out": [float(pos[0]), float(pos[1]), float(pos[2])]})
                        for n in (p_other, p_obj):
                            n.removeNode()
    meta = {
        "function": "pooltool.ani.utils.alignTo",
        "frame": list(FRAME),
        "note": "obj hangs under p_obj (pos (-0.5, 0, 0.3), scale 1.5) at pos (0.1, 0, 0.2), scale 0.07; other under p_other "
                "(pos (0.2, 0, 0.1), scale 0.8) at pos (0.3, 0, -0.2), scale 0.5; kinds: frame = DirectFrame with the frame "
                "in `frame`, card = CardMaker card of that size, empty = bare node. `out` is obj.getPos() (local).",
        "n_cases": len(cases),
    }
    c.write_table(out / SUB / "align_to.json", meta, cases)
    c.say(f"{SUB}/align_to.json: {len(cases)} cases")


def main() -> None:
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
