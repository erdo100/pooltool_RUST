"""Reference data of work package C08 (tables) -> fixtures/c08/.

The ordinary tables ``fixtures/unit/objects/{tables, cushion_get_normal_xy, ...}.json`` only
cover the four prebuilt tables. This generator adds what ``pooltool/objects/table/*`` does
for other inputs:

* ``c08/specs_defaults.json``: the default ``PocketTableSpecs()``, ``BilliardTableSpecs()``,
  ``SnookerTableSpecs()`` and ``TableModelDescr.null()`` (one JSON document).
* ``c08/tables_from_specs.json`` (case table): ``Table.from_table_specs`` of specs that differ
  from the prebuilt ones (random jaw radii, pocket widths and angles, rail dimensions, and
  inputs that make the layout code fail). ``in = {"kind": "pocket"|"snooker"|"billiard",
  "specs": {<field overrides of the default specs>}}``; ``out`` is the full table dump of
  ``fixtures/unit/objects/tables.json`` (``table`` entry), derived values included.
* ``c08/geometry_methods.json`` (case table): ``get_normal_xy``, ``get_normal_3d`` (and
  ``nearest_nose_point`` for circular segments) of every segment of those custom tables, at
  random points and at degenerate points (on the line, on the axis, at ``p1``, at the center).
  ``in = {"kind", "specs", "segment_kind": "linear"|"circular", "cushion", "xyz"}``.
* ``c08/table_ops.json`` (case table): operations by name (``in.op`` and its arguments) for
  the failure paths and the dictionary semantics: ``Table.default`` of every table type,
  ``from_game_type``, ``prebuilt``, ``set_cushion_height`` with odd heights, ``w``/``l``/``center``
  of tables with missing segments, constructors that assert, ``Pocket.remove``, equality and
  ``copy``.

    .\\oracle\\run.ps1 oracle\\gen_c08.py                 -> fixtures/c08/
    .\\oracle\\run.ps1 oracle\\gen_c08.py --out some\\dir  -> some\\dir/c08/

Non-finite floats are the strings ``"NaN"``, ``"Infinity"``, ``"-Infinity"`` (also in inputs).
"""

from __future__ import annotations

import argparse
import copy
import math
from pathlib import Path

import common as c  # noqa: F401  (isolation check first)
import numpy as np

from pooltool.game.datatypes import GameType
from pooltool.objects.table.collection import TableName, prebuilt_specs
from pooltool.objects.table.components import (
    CircularCushionSegment,
    CushionDirection,
    CushionSegments,
    LinearCushionSegment,
    Pocket,
)
from pooltool.objects.table.datatypes import Table
from pooltool.objects.table.specs import (
    BilliardTableSpecs,
    PocketTableSpecs,
    SnookerTableSpecs,
    TableModelDescr,
    TableType,
)

SUB = "c08"
NAN = float("nan")
INF = float("inf")

SPEC_CLASSES = {
    "pocket": PocketTableSpecs,
    "snooker": SnookerTableSpecs,
    "billiard": BilliardTableSpecs,
}

# Fields a spec override may change (everything that is not for visualization).
POCKET_FIELDS = (
    "l", "w", "cushion_width", "cushion_height", "cushion_nose_radius",
    "corner_pocket_width", "corner_pocket_angle", "corner_pocket_depth",
    "corner_pocket_radius", "corner_jaw_radius", "side_pocket_width",
    "side_pocket_angle", "side_pocket_depth", "side_pocket_radius", "side_jaw_radius",
)
BILLIARD_FIELDS = ("l", "w", "cushion_width", "cushion_height", "cushion_nose_radius")


def decode(x):
    """JSON-able values back to Python (``"NaN"`` strings to floats)."""
    if isinstance(x, str) and x in ("NaN", "Infinity", "-Infinity"):
        return float(x.replace("Infinity", "inf").replace("NaN", "nan"))
    if isinstance(x, dict):
        return {k: decode(v) for k, v in x.items()}
    if isinstance(x, list):
        return [decode(v) for v in x]
    return x


def make_specs(kind: str, overrides: dict):
    return SPEC_CLASSES[kind](**decode(overrides))


def make_table(kind: str, overrides: dict) -> Table:
    return Table.from_table_specs(make_specs(kind, overrides))


def spec_cases() -> list[dict]:
    """Specs (kind + overrides) that differ from the prebuilt tables."""
    rng = c.rng_for("c08/specs")
    out: list[dict] = []

    def add(kind, **overrides):
        out.append({"kind": kind, "specs": overrides})

    # the defaults of the three classes, and the prebuilt specs written out as overrides
    for kind in SPEC_CLASSES:
        add(kind)
    for name in TableName:
        specs = prebuilt_specs(name)
        kind = specs.table_type.value
        fields = BILLIARD_FIELDS if kind == "billiard" else POCKET_FIELDS
        add(kind, **{f: getattr(specs, f) for f in fields})

    # random variations of the pocket-table and snooker defaults
    for kind in ("pocket", "snooker"):
        base = SPEC_CLASSES[kind]()
        for _ in range(14):
            ov = {}
            for f in POCKET_FIELDS:
                if f.endswith("angle"):
                    ov[f] = float(rng.uniform(0.0, 20.0))
                elif f in ("l", "w"):
                    ov[f] = float(getattr(base, f) * rng.uniform(0.6, 1.5))
                else:
                    ov[f] = float(getattr(base, f) * rng.uniform(0.6, 1.5))
            add(kind, **ov)
        # a few single-field changes (one jaw radius, one angle, the cushion height)
        for f, v in (("corner_jaw_radius", 0.05), ("side_jaw_radius", 0.03),
                     ("corner_pocket_angle", 0.0), ("corner_pocket_angle", 12.5),
                     ("side_pocket_angle", 0.0), ("side_pocket_angle", 20.0),
                     ("cushion_height", 0.05), ("cushion_nose_radius", 0.0),
                     ("corner_pocket_depth", 0.0), ("side_pocket_depth", 0.0)):
            add(kind, **{f: v})
        add(kind, corner_pocket_angle=0, side_pocket_angle=0)  # ints, as snooker's defaults are
    for _ in range(6):
        l_ = float(rng.uniform(1.5, 3.2))
        add("billiard", l=l_, w=l_ / 2, cushion_height=float(rng.uniform(0.02, 0.05)),
            cushion_width=float(rng.uniform(0.03, 0.07)),
            cushion_nose_radius=float(rng.uniform(0.0005, 0.003)))
    add("billiard", l=2.84, w=1.42)

    # inputs that make the layout code fail or behave oddly
    add("pocket", corner_jaw_radius=0.0)
    add("pocket", side_jaw_radius=0.0)
    add("pocket", corner_jaw_radius=-0.02)
    add("pocket", corner_jaw_radius=1.0)
    add("pocket", side_jaw_radius=1.0)
    add("pocket", corner_pocket_angle=45.0)
    add("pocket", corner_pocket_angle=-45.0)
    add("pocket", corner_pocket_angle=135.0)
    add("pocket", side_pocket_angle=90.0)
    add("pocket", side_pocket_angle=-90.0)
    add("pocket", corner_pocket_angle=NAN)
    add("pocket", side_pocket_angle=NAN)
    add("pocket", cushion_height=NAN)
    add("pocket", cushion_height=INF)
    add("pocket", cushion_height=-0.01)
    add("pocket", l=NAN)
    add("pocket", w=0.0)
    add("pocket", corner_pocket_width=0.0)
    add("pocket", side_pocket_width=0.0)
    add("pocket", side_pocket_width=3.0)
    add("snooker", corner_jaw_radius=0.0)
    add("snooker", side_jaw_radius=0.0)
    add("snooker", cushion_height=NAN)
    add("billiard", cushion_height=NAN)
    add("billiard", l=0.0, w=0.0)
    add("billiard", l=INF)
    return out


def table_dump(inp: dict):
    return c.dump_table(make_table(inp["kind"], inp["specs"]))


def geometry_cases() -> list[dict]:
    rng = c.rng_for("c08/geometry")
    cases: list[dict] = []
    for i, spec in enumerate(spec_cases()):
        # the defaults and prebuilt tables, then every eighth custom table (file size)
        if i >= 7 and i % 8:
            continue
        try:
            table = make_table(spec["kind"], spec["specs"])
        except Exception:  # noqa: BLE001
            continue
        for kind, segs in (("linear", table.cushion_segments.linear),
                           ("circular", table.cushion_segments.circular)):
            for seg in segs.values():
                pts = []
                if kind == "linear":
                    for _ in range(2):
                        P = seg.p1 + (seg.p2 - seg.p1) * rng.uniform(0, 1)
                        pts.append(P + rng.normal(size=3) * 0.05)
                    pts.append(seg.p1.copy())                       # r == 0 in get_normal_3d
                    pts.append((seg.p1 + seg.p2) / 2)               # on the line (>= 0 branch)
                    pts.append(seg.p2 + np.array([0.0, 0.0, 0.3]))  # straight above p2
                else:
                    for _ in range(2):
                        pts.append(seg.center + rng.normal(size=3) * 0.1)
                    pts.append(seg.center.copy())                                 # on the axis
                    pts.append(seg.center + np.array([0.0, 0.0, 0.2]))            # above
                    pts.append(seg.center + np.array([0.0, 0.0, -0.2]))           # below
                    pts.append(seg.center + np.array([seg.radius, 0.0, 0.0]))     # on the circle
                for xyz in pts:
                    cases.append({**spec, "segment_kind": kind, "cushion": seg.id,
                                  "xyz": [float(v) for v in xyz]})
    return cases


def geometry_call(inp: dict):
    table = make_table(inp["kind"], inp["specs"])
    segs = table.cushion_segments
    seg = (segs.linear if inp["segment_kind"] == "linear" else segs.circular)[inp["cushion"]]
    xyz = np.array(inp["xyz"], dtype=np.float64)
    out = {
        "normal_xy": seg.get_normal_xy(xyz.copy()),
        "normal_3d": seg.get_normal_3d(xyz.copy()),
    }
    if inp["segment_kind"] == "circular":
        out["nearest_nose_point"] = seg.nearest_nose_point(xyz.copy())
    return out


# ------------------------------------------------------------------------------------------
# Operations by name
# ------------------------------------------------------------------------------------------


def _table(name: str) -> Table:
    return c.table_by_name(TableName(name))


def op_default(table_type: str):
    return c.dump_table(Table.default(TableType(table_type)))


def op_from_game_type(game_type: str):
    return c.dump_table(Table.from_game_type(GameType(game_type)))


def op_prebuilt(name: str):
    return c.dump_table(Table.prebuilt(TableName(name)))


def op_set_cushion_height(table: str, height):
    t = _table(table)
    t.set_cushion_height(decode(height))
    return c.dump_table(t)


def op_set_cushion_height_unchanged(table: str, height):
    """``set_cushion_height`` that may raise: report whether the table was left unchanged."""
    t = _table(table)
    before = c.dump_table(t)
    try:
        t.set_cushion_height(decode(height))
    except Exception:  # noqa: BLE001
        return {"raised": True, "unchanged": c.dump_table(t) == before}
    return {"raised": False, "unchanged": c.dump_table(t) == before}


def _without(table: str, linear: list[str]) -> Table:
    t = _table(table)
    for k in linear:
        t.cushion_segments.linear.pop(k, None)  # ids a table lacks are skipped
    return t


def op_w(table: str, remove_linear: list[str]):
    return _without(table, remove_linear).w


def op_l(table: str, remove_linear: list[str]):
    return _without(table, remove_linear).l


def op_center(table: str, remove_linear: list[str]):
    return list(_without(table, remove_linear).center)


def op_has(table: str, remove_linear: list[str], remove_circular: list[str],
           remove_pockets: list[str]):
    t = _table(table)
    for k in remove_linear:
        t.cushion_segments.linear.pop(k, None)
    for k in remove_circular:
        t.cushion_segments.circular.pop(k, None)
    for k in remove_pockets:
        t.pockets.pop(k, None)
    return [t.has_linear_cushions, t.has_circular_cushions, t.has_pockets]


def op_linear_new(p1, p2, nose_radius, direction=None):
    kw = {} if direction is None else {"direction": direction}
    seg = LinearCushionSegment("s", p1=np.array(decode(p1), dtype=np.float64),
                               p2=np.array(decode(p2), dtype=np.float64),
                               nose_radius=nose_radius, **kw)
    return {"id": seg.id, "p1": seg.p1.tolist(), "p2": seg.p2.tolist(), "direction": seg.direction,
            "height": seg.height, "lx": seg.lx, "ly": seg.ly, "l0": seg.l0,
            "unit_axis": seg.unit_axis.tolist()}


def op_pocket_new(center, radius, depth=None):
    kw = {} if depth is None else {"depth": depth}
    p = Pocket("p", center=np.array(decode(center), dtype=np.float64), radius=radius, **kw)
    return {"id": p.id, "center": p.center.tolist(), "radius": p.radius, "depth": p.depth,
            "contains": sorted(p.contains), "a": p.a, "b": p.b}


def op_pocket_remove(contains: list[str], remove: str):
    p = Pocket("p", center=np.array([0.0, 0.0, 0.0]), radius=0.05, contains=set(contains))
    p.remove(remove)
    return sorted(p.contains)


def op_segments_new(linear_keys: list[str], circular_keys: list[str]):
    """Keys of the dictionaries; every segment has the id ``"id-<key>"``'s tail after ``=``."""
    def lin(spec: str):
        key, _, sid = spec.partition("=")
        sid = sid or key
        return key, LinearCushionSegment(sid, p1=np.array([0.0, 0.0, 0.0]),
                                         p2=np.array([1.0, 0.0, 0.0]), nose_radius=0.001)

    def circ(spec: str):
        key, _, sid = spec.partition("=")
        sid = sid or key
        return key, CircularCushionSegment(sid, center=np.array([0.0, 0.0, 0.0]), radius=1.0,
                                           nose_radius=0.001, arc_start=0.0, arc_span=1.0)

    segs = CushionSegments(linear=dict(lin(s) for s in linear_keys),
                           circular=dict(circ(s) for s in circular_keys))
    return {"linear": list(segs.linear), "circular": list(segs.circular)}


def op_eq_table_variants(table: str, variant: str):
    """Python ``==`` of a prebuilt table and a modified copy."""
    a = _table(table)
    b = a.copy()
    if variant == "copy":
        pass
    elif variant == "reordered_linear":
        b.cushion_segments.linear = dict(reversed(list(b.cushion_segments.linear.items())))
    elif variant == "reordered_pockets":
        b.pockets = dict(reversed(list(b.pockets.items())))
    elif variant == "pocket_contains":
        if not b.pockets:
            return None
        next(iter(b.pockets.values())).add("1")
    elif variant == "height":
        b.height = a.height + 1e-12
    elif variant == "model_descr_none":
        b.model_descr = None
    elif variant == "model_descr_other":
        b.model_descr = TableModelDescr("other")
    elif variant == "table_type":
        b.table_type = TableType.OTHER
    elif variant == "cushion_height":
        b.set_cushion_height(0.05)
    elif variant == "drop_circular":
        b.cushion_segments.circular = {}
    else:
        raise ValueError(variant)
    return a == b


def op_copy_independent(table: str):
    """Mutating a copy's pockets and dictionaries leaves the original alone."""
    a = _table(table)
    before = c.dump_table(a)
    b = a.copy()
    if b.pockets:
        next(iter(b.pockets.values())).add("x")
    b.cushion_segments.linear.clear()
    return {"original_unchanged": c.dump_table(a) == before,
            "copy_linear": len(b.cushion_segments.linear),
            "same_dict": b.pockets is a.pockets or b.cushion_segments is a.cushion_segments}


OPS = {
    "default": op_default,
    "from_game_type": op_from_game_type,
    "prebuilt": op_prebuilt,
    "set_cushion_height": op_set_cushion_height,
    "set_cushion_height_unchanged": op_set_cushion_height_unchanged,
    "w": op_w,
    "l": op_l,
    "center": op_center,
    "has": op_has,
    "linear_new": op_linear_new,
    "pocket_new": op_pocket_new,
    "pocket_remove": op_pocket_remove,
    "segments_new": op_segments_new,
    "eq_table_variants": op_eq_table_variants,
    "copy_independent": op_copy_independent,
}


def op_cases() -> list[dict]:
    out: list[dict] = []

    def add(op, **args):
        out.append({"op": op, "args": args})

    for tt in TableType:
        add("default", table_type=tt.value)
    for gt in GameType:
        add("from_game_type", game_type=gt.value)
    for name in TableName:
        add("prebuilt", name=name.value)
    names = [n.value for n in TableName]
    for n in names:
        for h in (0.0, -0.5, 1.0, 1e-300, INF, -INF, NAN, 0.0366):
            add("set_cushion_height", table=n, height=h)
        for h in (NAN, INF, 0.1):
            add("set_cushion_height_unchanged", table=n, height=h)
        add("w", table=n, remove_linear=[])
        add("l", table=n, remove_linear=[])
        add("center", table=n, remove_linear=[])
        for rm in (["3"], ["12"], ["9"], ["18"], ["3", "12"], ["9", "18"], ["5"], ["6", "15"]):
            add("w", table=n, remove_linear=rm)
            add("l", table=n, remove_linear=rm)
            add("center", table=n, remove_linear=rm)
        add("has", table=n, remove_linear=[], remove_circular=[], remove_pockets=[])
        all_lin = list(_table(n).cushion_segments.linear)
        all_circ = list(_table(n).cushion_segments.circular)
        all_p = list(_table(n).pockets)
        add("has", table=n, remove_linear=all_lin, remove_circular=[], remove_pockets=[])
        add("has", table=n, remove_linear=[], remove_circular=all_circ, remove_pockets=[])
        add("has", table=n, remove_linear=[], remove_circular=[], remove_pockets=all_p)
        add("has", table=n, remove_linear=all_lin, remove_circular=all_circ, remove_pockets=all_p)
        for v in ("copy", "reordered_linear", "reordered_pockets", "pocket_contains", "height",
                  "model_descr_none", "model_descr_other", "table_type", "cushion_height",
                  "drop_circular"):
            add("eq_table_variants", table=n, variant=v)
        add("copy_independent", table=n)

    # constructors that assert
    for p1, p2 in (([0, 0, 0], [1, 1, 0]), ([0, 0, 0], [0, 0, 1]), ([0, 0, NAN], [0, 0, NAN]),
                   ([0, 0, 1e-300], [0, 0, 0]), ([0, 0, -0.0], [0, 0, 0.0]),
                   ([0, 0, 0], [0, 0, 0]), ([1, 1, 1], [1, 1, 1]),
                   ([0, 0, 0], [1, 0, 0]), ([1, 0, 0], [0, 0, 0]), ([0, 0, 0], [0, 1, 0]),
                   ([0, 1, 0], [0, 0, 0]), ([2, -1, 0], [-3, 4, 0]), ([0.5, 0.25, 0.1], [1.5, 1.0, 0.1]),
                   ([0, 0, 0], [1e-300, 1, 0]), ([0, 0, 0], [5e-324, 1, 0]),
                   ([1e308, 0, 0], [-1e308, 1, 0])):
        for direction in (None, 0, 1, 2):
            add("linear_new", p1=p1, p2=p2, nose_radius=0.005, direction=direction)
    for center in ([0, 0, 0], [0, 0, 3], [1.5, -2.5, 0], [0, 0, -0.0], [0, 0, NAN], [0, 0, 1e-300]):
        for depth in (None, 0.0, 0.5):
            add("pocket_new", center=center, radius=0.05, depth=depth)
    add("pocket_remove", contains=["1", "2"], remove="1")
    add("pocket_remove", contains=["1", "2"], remove="3")
    add("pocket_remove", contains=[], remove="x")
    add("pocket_remove", contains=["a'b"], remove="zz")
    add("segments_new", linear_keys=["a"], circular_keys=["b"])
    add("segments_new", linear_keys=["a=b"], circular_keys=["b"])
    add("segments_new", linear_keys=["a"], circular_keys=["b=a"])
    add("segments_new", linear_keys=["a=b"], circular_keys=["b=a"])
    add("segments_new", linear_keys=[], circular_keys=[])
    add("segments_new", linear_keys=["a", "b", "c"], circular_keys=["x", "y"])
    add("segments_new", linear_keys=["c", "b", "a"], circular_keys=["y", "x"])
    return out


def op_call(inp: dict):
    return OPS[inp["op"]](**copy.deepcopy(inp["args"]))


def generate(out: Path) -> None:
    c.write_json(out / SUB / "specs_defaults.json", {
        "pocket": c.to_data(PocketTableSpecs()),
        "billiard": c.to_data(BilliardTableSpecs()),
        "snooker": c.to_data(SnookerTableSpecs()),
        "model_descr_null": c.to_data(TableModelDescr.null()),
    })
    c.say(f"  {SUB}/specs_defaults")
    c.case_table(
        out, SUB, "tables_from_specs", "Table.from_table_specs", spec_cases(), table_dump,
        note="in.kind selects the specs class, in.specs are field overrides of its defaults",
    )
    c.case_table(
        out, SUB, "geometry_methods",
        "LinearCushionSegment/CircularCushionSegment.get_normal_xy, get_normal_3d, nearest_nose_point",
        geometry_cases(), geometry_call,
        note="every segment of the tables of tables_from_specs, at random and degenerate points",
    )
    c.case_table(
        out, SUB, "table_ops", "operations by name (see in.op)", op_cases(), op_call,
        note="failure paths and dictionary semantics of Table, Pocket, CushionSegments",
    )


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
