"""Reference data of work package G10 (cue render and collision solids) -> fixtures/g10/.

Three tables, produced by the upstream code at the pinned commit and by Panda3D 1.11:

* ``g10/stroke.json`` (case table): ``StrokeRecording`` of ``objects/cue/render.py``. ``in`` has
  ``positions``, ``times``; ``out`` has ``key_times``, ``is_shot``, ``V0`` or ``V0_error`` (the exception
  class, ``StrokeError``) and ``trimmed`` (for each of four ``seconds`` values: the trimmed ``positions``,
  ``times`` and whether the same object came back).
* ``g10/collide.json`` (case table): what Panda3D's ``CollisionTraverser`` + ``CollisionHandlerQueue``
  report for collider segments against ``CollisionPlane`` and ``CollisionCapsule`` solids. ``in`` is
  ``{"nodes": [...], "colliders": [...]}``: ``nodes`` is a tree in creation order (``parent`` is an index
  into the list or -1 for the root named ``render``; ``pos``, ``hpr`` in degrees and uniform ``scale`` are
  the local transform; collision nodes carry ``solids`` and optional ``from_mask``/``into_mask``);
  ``colliders`` are the indices of the nodes added with ``addCollider`` (in that order). ``out`` is
  ``{"entries": [...], "sorted": [...]}``: the entries in the order the queue holds them after
  ``traverse(render)`` (each with ``from``, ``into`` as indices, ``has_surface_point`` and
  ``surface_point`` in ``render`` space and in the space of the into node, ``has_surface_normal`` and the
  same for the normal, ``has_interior_point`` and ``interior_point``), and ``sorted`` the entry
  indices after ``sortEntries()``.
* ``g10/cue_render.json``: real ``CueRender`` objects of scenes made by ``Interface.create_scene``
  (``cue_avoid.init_collisions()`` as the game does): the node states for many cue states
  (``set_render_state_as_object_state``), ``get_render_state`` read back, ``get_length``, the collision
  segment, the entries of a traversal of the scene (as ``cue_avoid.collision_task`` does it), and stroke
  sequences sampled with ``setT``.

    .\\oracle\\run.ps1 oracle\\gen_g10.py                 -> fixtures/g10/
    .\\oracle\\run.ps1 oracle\\gen_g10.py --out some\\dir  -> some\\dir/g10/
"""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any

import common as c
import numpy as np

SUB = "g10"


def f3(v: Any) -> list[float]:
    return [float(x) for x in v]


# --------------------------------------------------------------------------------------
# StrokeRecording
# --------------------------------------------------------------------------------------


def _stroke_inputs(rng: np.random.Generator) -> list[tuple[list[float], list[float]]]:
    out: list[tuple[list[float], list[float]]] = []
    # a recorded stroke: a smooth backswing, a pause, a forward stroke through the strike
    for seconds in (0.25, 0.6, 1.0, 2.0, 3.5):
        for n in (10, 20, 60):
            for follow in (0.0, -0.03):
                for apex in (0.1, 0.25):
                    ts = np.linspace(0.0, seconds, n)
                    u = ts / seconds
                    xs = apex * np.sin(np.pi * np.clip(u * 1.1, 0, 1)) ** 2
                    xs[-1] = follow
                    out.append((f3(xs), f3(ts)))
    # the same with frame time jitter, like the real 60 fps recording
    for _ in range(40):
        n = int(rng.integers(5, 150))
        ts = np.sort(rng.uniform(0.0, rng.uniform(0.1, 3.0), size=n))
        xs = np.abs(np.sin(rng.uniform(0.5, 4.0) * ts)) * rng.uniform(0.0, 0.3) - rng.uniform(0.0, 0.02)
        out.append((f3(xs), f3(ts)))
    # tied extrema: list.index takes the first one
    ts10 = list(np.linspace(0.0, 0.8, 12))
    out.append(([0.0, 0.1, 0.2, 0.2, 0.2, 0.1, 0.0, 0.0, 0.0, 0.05, 0.0, -0.01], f3(ts10)))
    out.append(([0.0, 0.0, 0.0, 0.1, 0.2, 0.1, 0.0, 0.0, 0.0, 0.05, 0.0, -0.01], f3(ts10)))
    out.append(([0.3, 0.2, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.01], f3(ts10)))
    out.append(([-0.1, -0.2, -0.3, -0.2, -0.1, 0.0, 0.1, 0.0, -0.1, -0.2, -0.3, -0.1], f3(ts10)))
    out.append(([0.0] * 12, f3(ts10)))
    # short, empty, single, all negative
    out.append(([], []))
    out.append(([0.1], [0.5]))
    out.append(([0.0, 0.1], [0.0, 0.5]))
    out.append(([0.0, 0.1, 0.0], [0.0, 0.5, 1.0]))
    out.append(([-0.01] * 10, f3(np.linspace(0, 1, 10))))
    out.append(([0.05] * 10, f3(np.linspace(0, 1, 10))))
    out.append(([0.0, 0.05, 0.1, 0.05, 0.0, -0.02], f3(np.linspace(0, 0.5, 6))))
    # the strike exactly at the window edge, and the sample exactly on the edge
    ts = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0]
    out.append(([0.0, 0.05, 0.1, 0.15, 0.2, 0.15, 0.1, 0.05, 0.0, -0.02, -0.03], ts))
    out.append(([0.0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.1, 0.05, 0.0, -0.02], ts))
    return out


def stroke_table(out: Path) -> None:
    from pooltool.objects.cue.render import MAX_STROKE_SECONDS, V0_WINDOW_SECONDS, StrokeRecording

    rng = c.rng_for("g10/stroke")
    cases: list[dict[str, Any]] = []
    for positions, times in _stroke_inputs(rng):
        s = StrokeRecording(list(positions), list(times))
        res: dict[str, Any] = {"key_times": f3(s.key_times()), "is_shot": bool(s.is_shot())}
        try:
            res["V0"] = float(s.V0())
        except Exception as e:  # noqa: BLE001
            res["V0_error"] = type(e).__name__
        trimmed = []
        for seconds in (MAX_STROKE_SECONDS, 0.3, 0.05, 10.0):
            r = s.trimmed(seconds)
            trimmed.append({"seconds": seconds, "positions": f3(r.positions), "times": f3(r.times), "same_object": r is s})
        res["trimmed"] = trimmed
        cases.append({"in": {"positions": positions, "times": times}, "out": res})
    meta = {
        "function": "StrokeRecording.key_times / is_shot / V0 / trimmed",
        "note": f"out has key_times, is_shot, V0 or V0_error (StrokeError) and trimmed (one entry per seconds value); MAX_STROKE_SECONDS={MAX_STROKE_SECONDS}, V0_WINDOW_SECONDS={V0_WINDOW_SECONDS}",
        "n_cases": len(cases),
        "n_errors": sum(1 for x in cases if "V0_error" in x["out"]),
    }
    c.write_table(out / SUB / "stroke.json", meta, [c.to_data(x) for x in cases])


# --------------------------------------------------------------------------------------
# Panda3D collision solids
# --------------------------------------------------------------------------------------


def _rand_unit(rng: np.random.Generator) -> np.ndarray:
    v = rng.normal(size=3)
    return v / np.linalg.norm(v)


def _transform(rng: np.random.Generator, identity: bool = False, scaled: bool = False) -> dict[str, Any]:
    if identity:
        return {"pos": [0.0, 0.0, 0.0], "hpr": [0.0, 0.0, 0.0], "scale": 1.0}
    scale = float(rng.uniform(0.5, 2.0)) if scaled else 1.0
    return {
        "pos": f3(rng.uniform(-1.0, 1.0, size=3)),
        "hpr": f3(rng.uniform(-180.0, 180.0, size=3)),
        "scale": scale,
    }


def _collide_case(rng: np.random.Generator, k: int) -> dict[str, Any]:
    nodes: list[dict[str, Any]] = []

    def add(name: str, parent: int, tf: dict[str, Any], **kw: Any) -> int:
        nodes.append({"name": name, "parent": parent, "kind": kw.pop("kind", "plain"), **tf, **kw})
        return len(nodes) - 1

    scaled = k % 7 == 3
    # a chain of plain nodes above the collider
    parent = -1
    for d in range(int(rng.integers(0, 3))):
        parent = add(f"from_parent_{d}", parent, _transform(rng, scaled=scaled))
    a = rng.uniform(-0.6, 0.6, size=3)
    direction = _rand_unit(rng)
    length = float(rng.uniform(0.3, 3.0))
    b = a + direction * length
    seg_solids = [{"type": "segment", "a": f3(a), "b": f3(b)}]
    from_mask = None
    if k % 11 == 5:
        from_mask = 2
    seg = add(
        "from",
        parent,
        _transform(rng, identity=(k % 3 == 0), scaled=scaled),
        kind="collision",
        solids=seg_solids,
        into_mask=0,
        from_mask=from_mask,
    )
    colliders = [seg]

    if k % 13 == 7:  # a second collider
        a2 = rng.uniform(-0.6, 0.6, size=3)
        b2 = a2 + _rand_unit(rng) * float(rng.uniform(0.3, 3.0))
        seg2 = add(
            "from2",
            -1,
            _transform(rng),
            kind="collision",
            solids=[{"type": "segment", "a": f3(a2), "b": f3(b2)}],
            into_mask=0,
        )
        colliders.append(seg2)

    n_into = int(rng.integers(1, 4))
    for i in range(n_into):
        parent = -1
        for d in range(int(rng.integers(0, 3))):
            parent = add(f"into_parent_{i}_{d}", parent, _transform(rng, scaled=scaled))
        solids: list[dict[str, Any]] = []
        for _ in range(1 if rng.random() < 0.8 else 2):
            if rng.random() < 0.5:
                normal = _rand_unit(rng) * (1.0 if rng.random() < 0.85 else float(rng.uniform(0.3, 3.0)))
                point = rng.uniform(-1.0, 1.0, size=3)
                solids.append({"type": "plane", "normal": f3(normal), "point": f3(point)})
            else:
                p = rng.uniform(-0.8, 0.8, size=3)
                q = p + (_rand_unit(rng) * float(rng.uniform(0.0, 1.0)) if rng.random() < 0.9 else 0.0)
                solids.append({"type": "capsule", "a": f3(p), "b": f3(q), "radius": float(rng.uniform(0.02, 0.7))})
        extra: dict[str, Any] = {}
        r = rng.random()
        if r < 0.08:
            extra["into_mask"] = 0
        elif r < 0.14:
            extra["into_mask"] = 2
        if rng.random() < 0.1:
            extra["hidden"] = True
        add(f"into_{i}", parent, _transform(rng, scaled=scaled), kind="collision", solids=solids, **extra)
    return {"nodes": nodes, "colliders": colliders}



def _aimed_case(rng: np.random.Generator, k: int) -> dict[str, Any]:
    """One into node (capsule or plane) with a transformed chain above it, and a segment aimed at it.

    The segment is chosen in the frame of the into node and carried to the frame of the collider with
    Panda's own ``getRelativePoint``, so that it really crosses (or just misses, or starts inside) the solid.
    """
    scaled = k % 5 == 4
    nodes: list[dict[str, Any]] = []

    def add(name: str, parent: int, tf: dict[str, Any], **kw: Any) -> int:
        nodes.append({"name": name, "parent": parent, "kind": kw.pop("kind", "plain"), **tf, **kw})
        return len(nodes) - 1

    parent = -1
    for d in range(int(rng.integers(0, 3))):
        parent = add(f"from_parent_{d}", parent, _transform(rng, scaled=scaled))
    seg = add("from", parent, _transform(rng, identity=(k % 4 == 0), scaled=scaled), kind="collision",
              solids=[{"type": "segment", "a": [0.0, 0.0, 1.0], "b": [0.0, 0.0, 2.0]}], into_mask=0)
    parent = -1
    for d in range(int(rng.integers(0, 3))):
        parent = add(f"into_parent_{d}", parent, _transform(rng, scaled=scaled))
    family = k % 4
    if family == 3:
        normal = _rand_unit(rng)
        point = rng.uniform(-0.5, 0.5, size=3)
        solid = {"type": "plane", "normal": f3(normal), "point": f3(point)}
        centre = point + _rand_unit(rng) * float(rng.uniform(0.0, 0.3))
    else:
        pa = rng.uniform(-0.5, 0.5, size=3)
        axis = _rand_unit(rng)
        length = float(rng.uniform(0.1, 1.0)) if rng.random() < 0.9 else 0.0
        pb = pa + axis * length
        radius = float(rng.uniform(0.03, 0.4))
        solid = {"type": "capsule", "a": f3(pa), "b": f3(pb), "radius": radius}
        s = float(rng.uniform(0.0, 1.0))
        centre = pa + (pb - pa) * s + _rand_unit(rng) * radius * float(rng.uniform(0.0, 1.3))
        axis_hat = axis
    into = add("into", parent, _transform(rng, scaled=scaled), kind="collision", solids=[solid])
    case = {"nodes": nodes, "colliders": [seg]}
    root, paths = _build_tree(case)

    if family == 2:  # nearly parallel to the capsule axis, from the end or from the side
        angle = float(10 ** rng.uniform(-4.5, -1.0))
        direction = axis_hat + _rand_unit(rng) * angle
        direction /= np.linalg.norm(direction)
        if rng.random() < 0.5:
            direction = -direction
    else:
        direction = _rand_unit(rng)
    back = float(rng.uniform(0.05, 1.2))
    fwd = float(rng.uniform(0.05, 1.2))
    a_i = centre - direction * back
    b_i = centre + direction * fwd
    from panda3d.core import Point3

    def rel(pt: np.ndarray) -> list[float]:
        return f3(paths[seg].getRelativePoint(paths[into], Point3(*pt)))

    nodes[seg]["solids"][0]["a"] = rel(a_i)
    nodes[seg]["solids"][0]["b"] = rel(b_i)
    return case


def _special_collide_cases() -> list[dict[str, Any]]:
    ident = {"pos": [0.0, 0.0, 0.0], "hpr": [0.0, 0.0, 0.0], "scale": 1.0}

    def seg(a, b):
        return {"name": "from", "parent": -1, "kind": "collision", **ident, "into_mask": 0, "solids": [{"type": "segment", "a": a, "b": b}]}

    def into(name, solids, **kw):
        return {"name": name, "parent": -1, "kind": "collision", **ident, "solids": solids, **kw}

    def plane(n, p):
        return {"type": "plane", "normal": n, "point": p}

    def cap(a, b, r):
        return {"type": "capsule", "a": a, "b": b, "radius": r}

    cases = []
    # plane: crossing, behind, in front, parallel, touching start / end, along the plane, from the back side
    for a, b in (
        ([0, 0, 0], [2, 0, 0]),
        ([2, 0, 0], [0, 0, 0]),
        ([1, 0, 0], [2, 0, 0]),
        ([0, 0, 0], [1, 0, 0]),
        ([1.5, 0, 0], [3, 0, 0]),
        ([-3, 0, 0], [0.5, 0, 0]),
        ([0, 1, 0], [0, 1, 5]),
        ([1, 0, 0], [1, 5, 0]),
        ([0.999999, 0, 0], [1.000001, 0, 0]),
    ):
        cases.append({"nodes": [seg(a, b), into("plane", [plane([1, 0, 0], [1, 0, 0])])], "colliders": [0]})
    # capsule: through the middle, along the axis, tangent, starting inside, ending inside, through an end cap
    for a, b in (
        ([0, 0, 0], [2, 0, 0]),
        ([2, 0, 0], [0, 0, 0]),
        ([1, 0, 0.3], [1, 0, -0.3]),
        ([1.2, 0, -2], [1.2, 0, 2]),
        ([1.2, 0, 0], [3, 0, 0]),
        ([0, 0, 0], [1.2, 0, 0]),
        ([1.3, 0, 0], [1.3, 0, 0.9]),
        ([1.3, 0, 0.9], [1.3, 0, -0.9]),
        ([1.3, 0, 2], [1.3, 0, 0.6]),
        ([1.3, 0, 2], [1.3, 0, 0.4]),
        ([1.3, 0, 0.5], [1.3, 0, 0.6]),
        ([1.3, 0.1, 0.0], [1.3, 0.1, 1.0]),
        ([0, 0.1, 0.0], [2.4, 0.1, 0.0]),
        ([0, 0.0999999, 0.0], [2.4, 0.0999999, 0.0]),
        ([0, 0.1, 0.7], [2.4, 0.1, 0.7]),
        ([0, 0.1, 0.6], [2.4, 0.1, 0.6]),
        ([1.2, -1, 1.1], [1.2, 1, 1.1]),
        ([0.5, 0.5, 0.5], [1.5, -0.5, -0.5]),
        ([1.2, 0, -3], [1.2, 0, 3]),
    ):
        cases.append({"nodes": [seg(a, b), into("cap", [cap([1.2, 0, -0.5], [1.2, 0, 0.5], 0.1)])], "colliders": [0]})
    # a capsule of length zero, a capsule of radius zero
    cases.append({"nodes": [seg([0, 0, 0], [2, 0, 0]), into("cap", [cap([1, 0, 0], [1, 0, 0], 0.2)])], "colliders": [0]})
    cases.append({"nodes": [seg([0, 0, 0], [2, 0, 0]), into("cap", [cap([1, 0, -1], [1, 0, 1], 0.0)])], "colliders": [0]})
    # masks: into 0, disjoint, shared; default masks both ways
    for into_mask, from_mask in ((0, None), (2, None), (2, 2), (None, 2), (None, None)):
        s = seg([0, 0, 0], [2, 0, 0])
        s["from_mask"] = from_mask
        i = into("plane", [plane([1, 0, 0], [1, 0, 0])])
        if into_mask is not None:
            i["into_mask"] = into_mask
        cases.append({"nodes": [s, i], "colliders": [0]})
    # the ball and cushion of cue avoidance: capsule of a pool ball and a cushion plane in a hidden subtree
    r = 0.028575
    cases.append(
        {
            "nodes": [
                {"name": "scene", "parent": -1, "kind": "plain", "pos": [0, 0, 0], "hpr": [0, 0, 0], "scale": 1.0, "hidden": True},
                {"name": "ball", "parent": 0, "kind": "plain", "pos": [0.5, 0.4, r], "hpr": [0, 0, 0], "scale": 1.0, "hidden": True},
                into("ball_csphere", [cap([0, 0, -r], [0, 0, r], 0.0075 + r)], parent=1, hidden=True),
                {"name": "stick", "parent": -1, "kind": "plain", "pos": [0.9, 0.4, r], "hpr": [90.0, 20.0, 0.0], "scale": 1.0},
                {"name": "from", "parent": 3, "kind": "collision", "pos": [0, 0, 0], "hpr": [0, 0, 0], "scale": 1.0, "into_mask": 0, "solids": [{"type": "segment", "a": [0, 0, 0], "b": [1.5, 0, 0]}]},
            ],
            "colliders": [4],
        }
    )
    return cases


def _build_tree(case: dict[str, Any]):
    from panda3d.core import (
        BitMask32,
        CollisionCapsule,
        CollisionNode,
        CollisionPlane,
        CollisionSegment,
        NodePath,
        Plane,
        Point3,
        Vec3,
    )

    root = NodePath("render")
    paths: list[NodePath] = []
    for n in case["nodes"]:
        parent = root if n["parent"] < 0 else paths[n["parent"]]
        if n["kind"] == "collision":
            cn = CollisionNode(n["name"])
            for s in n["solids"]:
                if s["type"] == "segment":
                    cn.addSolid(CollisionSegment(*s["a"], *s["b"]))
                elif s["type"] == "plane":
                    cn.addSolid(CollisionPlane(Plane(Vec3(*s["normal"]), Point3(*s["point"]))))
                else:
                    cn.addSolid(CollisionCapsule(*s["a"], *s["b"], s["radius"]))
            if n.get("into_mask") is not None:
                cn.setIntoCollideMask(BitMask32(n["into_mask"]))
            if n.get("from_mask") is not None:
                cn.setFromCollideMask(BitMask32(n["from_mask"]))
            path = parent.attachNewNode(cn)
        else:
            path = parent.attachNewNode(n["name"])
        path.setPos(*n["pos"])
        path.setHpr(*n["hpr"])
        path.setScale(n["scale"])
        if n.get("hidden"):
            path.hide()
        paths.append(path)
    return root, paths



def collide_table(out: Path) -> None:
    from panda3d.core import CollisionHandlerQueue, CollisionTraverser

    def v(x) -> list[float]:
        return [float(a) for a in x]

    rng = c.rng_for("g10/collide")
    cases = _special_collide_cases()
    cases += [_collide_case(rng, k) for k in range(300)]
    cases += [_aimed_case(rng, k) for k in range(450)]

    rows = []
    n_entries = 0
    for case in cases:
        root, paths = _build_tree(case)
        trav = CollisionTraverser()
        handler = CollisionHandlerQueue()
        for i in case["colliders"]:
            trav.addCollider(paths[i], handler)
        trav.traverse(root)
        entries = []
        for e in handler.entries:
            into_np = e.getIntoNodePath()
            from_np = e.getFromNodePath()
            rec: dict[str, Any] = {
                "from": paths.index(from_np),
                "into": paths.index(into_np),
                "has_surface_point": bool(e.hasSurfacePoint()),
                "has_surface_normal": bool(e.hasSurfaceNormal()),
                "has_interior_point": bool(e.hasInteriorPoint()),
            }
            if e.hasSurfacePoint():
                rec["surface_point"] = v(e.getSurfacePoint(root))
                rec["surface_point_into"] = v(e.getSurfacePoint(into_np))
            if e.hasSurfaceNormal():
                rec["surface_normal"] = v(e.getSurfaceNormal(root))
                rec["surface_normal_into"] = v(e.getSurfaceNormal(into_np))
            if e.hasInteriorPoint():
                rec["interior_point"] = v(e.getInteriorPoint(root))
                rec["interior_point_into"] = v(e.getInteriorPoint(into_np))
            entries.append(rec)
        before = [id(e) for e in handler.entries]
        order = list(handler.entries)
        handler.sortEntries()
        sorted_idx = [next(i for i, o in enumerate(order) if o == e) for e in handler.entries]
        del before
        n_entries += len(entries)
        rows.append({"in": c.to_data(case), "out": {"entries": entries, "sorted": sorted_idx}})
    meta = {
        "function": "CollisionTraverser.traverse with CollisionHandlerQueue (CollisionSegment against CollisionPlane and CollisionCapsule)",
        "note": "see the module docstring of oracle/gen_g10.py; entries are in queue order",
        "n_cases": len(rows),
        "n_errors": 0,
        "n_entries": n_entries,
    }
    c.write_table(out / SUB / "collide.json", meta, rows)


# --------------------------------------------------------------------------------------
# CueRender in real scenes
# --------------------------------------------------------------------------------------


def _node_state(np_: Any) -> dict[str, Any]:
    return {
        "pos": f3(np_.getPos()),
        "hpr": f3(np_.getHpr()),
        "quat": f3(np_.getQuat()),
        "hidden": bool(np_.isHidden()),
    }


def _entry_record(e: Any, scene: Any) -> dict[str, Any]:
    rec: dict[str, Any] = {
        "into": e.getIntoNodePath().getName(),
        "has_surface_point": bool(e.hasSurfacePoint()),
        "has_surface_normal": bool(e.hasSurfaceNormal()),
    }
    if e.hasSurfacePoint():
        rec["surface_point"] = f3(e.getSurfacePoint(scene))
    if e.hasSurfaceNormal():
        rec["surface_normal"] = f3(e.getSurfaceNormal(scene))
    return rec


def _stroke_samples(cue_render: Any, stroke: Any, rng: np.random.Generator) -> dict[str, Any]:
    from pooltool.objects.cue.render import MAX_STROKE_SECONDS

    stick = cue_render.get_node("cue_stick")
    seq = cue_render.get_stroke_sequence(stroke)
    duration = float(seq.getDuration())
    trimmed = stroke.trimmed(MAX_STROKE_SECONDS)
    fractions = [0.0, 0.003, 0.0105, 0.03, 0.1, 0.22, 0.333, 0.5, 0.61, 0.77, 0.9, 0.99, 1.0]
    times = [duration * f for f in fractions] + [float(x) for x in rng.uniform(0, duration, size=10)]
    times = sorted({round(min(max(t, 0.0), duration), 12) for t in times})
    start = f3(stick.getPos())
    samples = []
    for t in times:
        seq.setT(t)
        samples.append({"t": t, "pos": f3(stick.getPos())})
    seq.pause()
    return {
        "positions": f3(stroke.positions),
        "times": f3(stroke.times),
        "trimmed_positions": f3(trimmed.positions),
        "trimmed_times": f3(trimmed.times),
        "duration": duration,
        "start_pos": start,
        "samples": samples,
    }


def cue_render_scenes(out: Path) -> None:
    import gen_gui_layout as L
    from gen_simulation import small_scene
    from pooltool.ani.collision import cue_avoid
    from pooltool.ani.globals import Global
    from pooltool.ani.scene import visual
    from pooltool.game.datatypes import GameType
    from pooltool.objects.cue.render import StrokeRecording
    from pooltool.system.datatypes import multisystem
    import pooltool as pt

    game = L.boot()
    L.MenuRegistry_hide()

    scenarios = [
        ("eightball", GameType.EIGHTBALL, 5),
        ("nineball", GameType.NINEBALL, 4),
        ("snooker", GameType.SNOOKER, 4),
        ("threecushion", GameType.THREECUSHION, 3),
    ]
    scenes: list[dict[str, Any]] = []
    for name, gt, n_balls in scenarios:
        rng = c.rng_for(f"g10/{name}")
        c.seed_globals(c.seed_for(f"g10/{name}"))
        system, tname = small_scene(rng, gt, n_balls)
        game.attach_system(system)
        game.attach_ruleset(L.make_ruleset(gt))
        game.create_scene()
        visual.cue.hide()
        cue_avoid.init_collisions()

        cue = visual.cue
        scene = Global.render.find("scene")
        cue_id = system.cue.cue_ball_id
        others = [b for b in system.balls if b != cue_id]
        R = system.balls[cue_id].params.R

        record: dict[str, Any] = {
            "name": name,
            "game": gt.value,
            "table": tname,
            "table_w": system.table.w,
            "table_l": system.table.l,
            "cue_ball_id": cue_id,
            "balls": [
                {
                    "id": b.id,
                    "xy": f3(b.state.rvw[0][:2]),
                    "R": b.params.R,
                    "pos_quat": f3(visual.balls[b.id].get_node("pos").getQuat()),
                }
                for b in system.balls.values()
            ],
            "shaft_radius_at_tip": system.cue.specs.shaft_radius_at_tip,
            "tip_radius": system.cue.specs.tip_radius,
            "model_name": system.cue.model_name,
            "tree": {
                "table_children": [p.getName() for p in scene.find("table").getChildren()],
                "cue_nodes": list(cue.nodes.keys()),
                "focus": _node_state(cue.get_node("cue_stick_focus")),
                "stick": _node_state(cue.get_node("cue_stick")),
                "model": _node_state(cue.get_node("cue_stick_model")),
                "cseg_hidden": bool(cue.get_node("cue_cseg").isHidden()),
                "length": float(cue.get_length()),
                "cseg_b": f3(cue.get_node("cue_cseg").node().getSolid(0).getPointB()),
                "cseg_a": f3(cue.get_node("cue_cseg").node().getSolid(0).getPointA()),
                "cseg_into_mask": int(cue.get_node("cue_cseg").node().getIntoCollideMask().getWord()),
                "has_focus": bool(cue.has_focus),
                "rendered": bool(cue.rendered),
            },
            "states": [],
            "strokes": [],
        }

        n_states = 60
        for k in range(n_states):
            target = str(rng.choice(others))
            ct = system.balls[cue_id].state.rvw[0]
            tt = system.balls[target].state.rvw[0]
            phi_aim = math.degrees(math.atan2(tt[1] - ct[1], tt[0] - ct[0])) % 360.0
            phi = float((phi_aim + rng.normal(0, 5)) % 360.0) if k % 4 else float(rng.uniform(0, 360))
            theta = float(rng.choice([0.0, 0.0, rng.uniform(0, 20), rng.uniform(0, 60), rng.uniform(60, 89.9)]))
            a = float(rng.uniform(-0.7, 0.7)) if k % 3 else 0.0
            b = float(rng.uniform(-0.7, 0.7)) if k % 3 else 0.0
            cue._cue.phi, cue._cue.theta, cue._cue.a, cue._cue.b = phi, theta, a, b
            cue._cue.V0 = 2.5
            cue.set_render_state_as_object_state()

            state: dict[str, Any] = {
                "phi": phi,
                "theta": theta,
                "a": a,
                "b": b,
                "focus": _node_state(cue.get_node("cue_stick_focus")),
                "stick": _node_state(cue.get_node("cue_stick")),
                "model": _node_state(cue.get_node("cue_stick_model")),
            }
            V0, rphi, rtheta, ra, rb, rid = cue.get_render_state()
            state["render_state"] = {"V0": float(V0), "phi": float(rphi), "theta": float(rtheta), "a": float(ra), "b": float(rb), "ball_id": rid}

            # the object state follows the render state (V0 only when asked)
            cue._cue.V0 = 7.0
            cue.set_object_state_as_render_state(skip_V0=True)
            state["object_skip_V0"] = {"V0": float(cue._cue.V0), "phi": float(cue._cue.phi), "theta": float(cue._cue.theta), "a": float(cue._cue.a), "b": float(cue._cue.b), "cue_ball_id": cue._cue.cue_ball_id}
            cue._cue.V0 = 7.0
            cue.set_object_state_as_render_state()
            state["object"] = {"V0": float(cue._cue.V0), "phi": float(cue._cue.phi), "theta": float(cue._cue.theta), "a": float(cue._cue.a), "b": float(cue._cue.b), "cue_ball_id": cue._cue.cue_ball_id}
            # restore the exact state for the traversal
            cue._cue.phi, cue._cue.theta, cue._cue.a, cue._cue.b = phi, theta, a, b
            cue.set_render_state_as_object_state()

            # cue_avoid.collision_task: lay the segment flat, then traverse
            cseg = cue.get_node("cue_cseg")
            cseg.setR(-cue.get_node("cue_stick_focus").getR())
            state["cseg"] = _node_state(cseg)
            state["cseg_net_pos"] = f3(cseg.getPos(scene))
            state["model_pos_in_scene"] = f3(cue.get_node("cue_stick_model").getPos(scene))
            state["stick_pos_in_scene"] = f3(cue.get_node("cue_stick").getPos(scene))
            cue_avoid.collision_handler.clearEntries()
            Global.base.cTrav.traverse(Global.render)
            state["entries"] = [_entry_record(e, scene) for e in cue_avoid.collision_handler.entries]
            state["min_theta"] = None
            try:
                cue_avoid.collision_task(type("T", (), {"cont": 0})())
                state["min_theta"] = float(cue_avoid.min_theta)
            except Exception as e:  # noqa: BLE001
                state["min_theta_error"] = type(e).__name__
            record["states"].append(state)

        # stroke sequences
        for k in range(8):
            cue._cue.phi, cue._cue.theta, cue._cue.a, cue._cue.b = 10.0 * k, 5.0 * k, 0.1 * (k % 3), -0.1 * (k % 2)
            cue.set_render_state_as_object_state()
            seconds = float(rng.choice([0.3, 0.6, 1.0, 1.4, 2.5]))
            n = int(rng.integers(12, 90))
            ts = np.sort(rng.uniform(0.0, seconds, size=n))
            ts[0] = 0.0
            ts[-1] = seconds
            u = ts / seconds
            xs = 0.2 * np.sin(np.pi * np.clip(u * 1.1, 0, 1)) ** 2
            xs[-1] = -0.02
            stroke = StrokeRecording(f3(xs), f3(ts))
            stick = cue.get_node("cue_stick")
            stick.setX(0.0)
            rec = _stroke_samples(cue, stroke, rng)
            rec["is_shot"] = bool(stroke.is_shot())
            rec["key_times"] = f3(stroke.key_times())
            try:
                cue.stroke = stroke
                rec["V0"] = float(stroke.V0())
                rec["render_state_V0"] = float(cue.get_render_state()[0])
            except Exception as e:  # noqa: BLE001
                rec["V0_error"] = type(e).__name__
                rec["render_state_V0"] = float(cue.get_render_state()[0])
            record["strokes"].append(rec)
        # an empty stroke
        stick = cue.get_node("cue_stick")
        stick.setX(0.0)
        record["empty_stroke"] = _stroke_samples(cue, StrokeRecording(), rng)

        # show, hide, visible
        cue.hide()
        h1 = bool(cue.visible)
        cue.show()
        record["visibility"] = [h1, bool(cue.visible)]
        scenes.append(record)
        game.close_scene()
    multisystem.reset()

    meta = {
        "note": (
            "CueRender of real scenes after create_scene + cue_avoid.init_collisions; states are cue poses "
            "(set_render_state_as_object_state), their read-back, and the entries of Global.base.cTrav.traverse(render) "
            "with cue_cseg laid flat as cue_avoid.collision_task does; strokes are get_stroke_sequence sampled with setT."
        ),
        "n_scenes": len(scenes),
    }
    c.write_json(out / SUB / "cue_render.json", {"meta": meta, "scenes": c.to_data(scenes)})


def generate(out: Path) -> None:
    stroke_table(out)
    collide_table(out)
    cue_render_scenes(out)


if __name__ == "__main__":
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    generate(ap.parse_args().out)
