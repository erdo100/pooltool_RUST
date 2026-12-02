"""Reference data of the GUI runtime (package G01) -> fixtures/gui/g01/.

Unlike the other generators this one does not import pooltool (the runtime
primitives it records belong to Panda3D itself): it drives Panda3D's own
``TaskManager``, ``Messenger``, interval manager, ``NodePath`` and button
registry headless (``window-type none``) with a manual clock, and records what
they do. The Rust tests in ``crates/pooltool_gui/tests/g01.rs`` replay the same
scenarios on ``pooltool_gui::panda`` and compare.

Run it with the oracle environment (any Python that has the pinned panda3d):

    .\\oracle\\run.ps1 oracle\\gen_g01.py        (after oracle\\setup.ps1)

Files written (one JSON document each, ``meta`` + ``cases`` like the unit
tables, LF line endings):

* ``hpr.json``       HPR -> matrix, quaternion, ``get_hpr`` after ``set_hpr``
                     and after ``set_quat``, all through ``NodePath`` (f32)
* ``blend.json``     the four lerp blend types sampled on a grid
* ``tasks.json``     scenario traces of ``taskMgr`` (order, ``task.time``,
                     ``doMethodLater``, ``delay=``, ``again``, removal)
* ``messenger.json`` scenario traces of ``messenger`` accept/ignore/send
* ``intervals.json`` ``LerpFunc`` and ``Parallel`` traces
* ``keys.json``      names and aliases of keyboard and mouse buttons
* ``vectors.json``   NodePath transform results (relative points, wrt reparent,
                     look_at, f32 rounding of getters)

Times: every scenario uses ``ClockObject.MNonRealTime`` with ``dt = 0.1`` and
delays that are never a multiple of dt (0.05, 0.15, 0.25) or exactly zero, so
the order of events does not depend on how the clock origin rounds.
"""

from __future__ import annotations

import json
import math
import sys
from pathlib import Path

from panda3d.core import (
    Mat3,
    NodePath,
    Quat,
    Vec3,
    ClockObject,
    KeyboardButton,
    MouseButton,
    ButtonRegistry,
    loadPrcFileData,
)

loadPrcFileData("", "window-type none\naudio-library-name null\nnotify-level fatal")
from direct.showbase.ShowBase import ShowBase  # noqa: E402
from direct.interval.IntervalGlobal import Parallel, Sequence, Wait  # noqa: E402
from direct.interval.LerpInterval import LerpFunc  # noqa: E402
from panda3d.direct import (  # noqa: E402
    EaseInBlendType,
    EaseInOutBlendType,
    EaseOutBlendType,
    NoBlendType,
)

OUT = Path(__file__).resolve().parent.parent / "fixtures" / "gui" / "g01"

base = ShowBase(windowType="none")
clock = ClockObject.getGlobalClock()
clock.setMode(ClockObject.MNonRealTime)
DT = 0.1
clock.setDt(DT)
tm = base.taskMgr
messenger = base.messenger


def write(name: str, note: str, cases) -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    doc = {
        "meta": {
            "function": "panda3d (see oracle/gen_g01.py)",
            "note": note,
            "n_cases": len(cases),
            "n_errors": 0,
        },
        "cases": cases,
    }
    lines = ['{"meta": ' + json.dumps(doc["meta"]) + ', "cases": [']
    lines.append(",\n".join(json.dumps(c) for c in cases))
    lines.append("]}")
    (OUT / name).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{name}: {len(cases)} cases")


# --------------------------------------------------------------------------------------
# HPR
# --------------------------------------------------------------------------------------


def mat_rows(m):
    return [[m.get_cell(r, c) for c in range(3)] for r in range(3)]


def hpr_cases():
    angles = [0.0, 10.0, 20.0, 30.0, 45.0, 60.0, 89.0, 90.0, 120.0, 135.0, 180.0, 225.21421813964844,
              270.0, 360.0, 449.1177062988281, 539.9400634765625, -10.0, -33.249542236328125,
              -45.0, -90.0, -135.0, -180.0, -8.975286483764648]
    hprs = []
    for h in angles:
        hprs.append((h, 0.0, 0.0))
        hprs.append((0.0, h, 0.0))
        hprs.append((0.0, 0.0, h))
    hprs += [(30.0, 20.0, 10.0), (90.0, 0.0, 0.0), (0.0, 90.0, 0.0), (0.0, 0.0, 90.0),
             (225.21421813964844, 0.0, -90.0), (236.4763946533203, 0.0, -33.249542236328125),
             (360.0, 0.0, -90.0), (360.08721923828125, 0.0, -90.0), (539.9400634765625, 0.0, -90.0),
             (449.1177062988281, 0.0, -8.975286483764648), (90.0, 0.0, 0.0), (-90.0, -95.0, 0.0),
             (0.0, -95.0, 0.0), (0.0, -100.0, 0.0), (0.0, -90.0, 0.0), (10.0, 90.0, 30.0),
             (10.0, -90.0, 30.0), (200.0, 45.0, -170.0), (123.4, -56.7, 78.9)]
    import random

    rng = random.Random(1234)
    for _ in range(60):
        hprs.append((rng.uniform(-360, 360), rng.uniform(-180, 180), rng.uniform(-360, 360)))
    cases = []
    for h, p, r in hprs:
        n = NodePath("n")
        n.set_hpr(h, p, r)
        q = n.get_quat()
        m = n.get_mat().get_upper_3()
        n2 = NodePath("n2")
        n2.set_quat(q)
        hq = n2.get_hpr()
        cases.append({
            "in": {"hpr": [h, p, r]},
            "out": {
                "get_hpr": list(n.get_hpr()),
                "quat": [q.get_r(), q.get_i(), q.get_j(), q.get_k()],
                "mat": mat_rows(m),
                "hpr_from_quat": list(hq),
            },
        })
    return cases


# --------------------------------------------------------------------------------------
# NodePath transforms
# --------------------------------------------------------------------------------------


def vec(v):
    return [v[0], v[1], v[2]]


def nodepath_cases():
    cases = []
    # a small tree: render -> a -> b -> c; set transforms; ask relative things
    render = NodePath("render")
    a = render.attach_new_node("a")
    a.set_pos(1.5, -2.25, 0.125)
    a.set_hpr(30, 20, 10)
    a.set_scale(2.0)
    b = a.attach_new_node("b")
    b.set_pos(0.3, 0.7, -0.1)
    b.set_hpr(-45, 0, 90)
    c = b.attach_new_node("c")
    c.set_pos(0.01, 0.02, 0.03)
    other = render.attach_new_node("other")
    other.set_pos(-0.5, 0.25, 1.0)
    other.set_hpr(200, -30, 15)
    probe_pts = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1), (0.1, -0.2, 0.3)]
    out = {"c_pos_in_render": vec(c.get_pos(render)), "c_pos_in_other": vec(c.get_pos(other)),
           "c_hpr_in_render": vec(c.get_hpr(render)), "c_scale_in_render": vec(c.get_scale(render)),
           "relative_points": [vec(other.get_relative_point(c, Vec3(*p))) for p in probe_pts],
           "relative_vectors": [vec(other.get_relative_vector(c, Vec3(*p))) for p in probe_pts],
           "b_mat_in_render": [[b.get_mat(render).get_cell(r, k) for k in range(4)] for r in range(4)]}
    cases.append({"in": {"case": "tree"}, "out": out})
    # wrt_reparent_to
    c2 = b.attach_new_node("c2")
    c2.set_pos(0.4, 0.5, 0.6)
    c2.set_hpr(15, 25, 35)
    before = [list(c2.get_pos(render)), list(c2.get_hpr(render))]
    c2.wrt_reparent_to(other)
    cases.append({"in": {"case": "wrt_reparent_to"}, "out": {
        "world_before": before, "local_pos": vec(c2.get_pos()), "local_hpr": vec(c2.get_hpr()),
        "local_scale": vec(c2.get_scale()), "world_after": [list(c2.get_pos(render)), list(c2.get_hpr(render))]}})
    # reparent_to keeps local transform
    c3 = b.attach_new_node("c3")
    c3.set_pos(0.4, 0.5, 0.6)
    c3.reparent_to(other)
    cases.append({"in": {"case": "reparent_to"}, "out": {"local_pos": vec(c3.get_pos()), "world_pos": vec(c3.get_pos(render))}})
    # look_at
    la = []
    for target in [(2, 0, 0), (0, 2, 0), (1, 1, 1), (-3, 2, -1), (0, 0, 5), (0.5, 0.25, -2)]:
        n = render.attach_new_node("look")
        n.set_pos(0.1, -0.2, 0.3)
        n.look_at(Vec3(*target))
        la.append({"target": list(target), "hpr": vec(n.get_hpr()), "quat": [n.get_quat().get_r(), n.get_quat().get_i(), n.get_quat().get_j(), n.get_quat().get_k()]})
        n.remove_node()
    # camera under fixation: lookAt from (2,0,0) gives (90,0,0)
    fix = render.attach_new_node("fix")
    camn = fix.attach_new_node("cam")
    camn.set_pos(2, 0, 0)
    camn.look_at(fix)
    la.append({"target": "fixation", "hpr": vec(camn.get_hpr()), "quat": [camn.get_quat().get_r(), camn.get_quat().get_i(), camn.get_quat().get_j(), camn.get_quat().get_k()]})
    cases.append({"in": {"case": "look_at"}, "out": la})
    # f32 rounding of getters
    n = render.attach_new_node("f32")
    n.set_pos(0.1, 0.2, 1.0 / 3.0)
    n.set_scale(0.0025)
    n.set_hpr(539.94, 0.0, -90.0)
    cases.append({"in": {"case": "f32"}, "out": {"pos": vec(n.get_pos()), "scale": vec(n.get_scale()), "hpr": vec(n.get_hpr()),
                                                "h": n.get_h(), "p": n.get_p(), "r": n.get_r(), "x": n.get_x(), "y": n.get_y(), "z": n.get_z()}})
    # setters of single components keep the others
    n = render.attach_new_node("comp")
    n.set_hpr(10, 20, 30)
    n.set_h(100)
    n.set_p(-20)
    n.set_r(45)
    cases.append({"in": {"case": "components"}, "out": {"hpr": vec(n.get_hpr())}})
    # hpr stays as set after set_pos / set_scale, but is decomposed after set_quat
    n = render.attach_new_node("keep")
    n.set_hpr(539.94, 10, -90)
    n.set_pos(1, 2, 3)
    n.set_scale(2)
    k1 = vec(n.get_hpr())
    n.set_quat(n.get_quat())
    k2 = vec(n.get_hpr())
    cases.append({"in": {"case": "hpr_kept"}, "out": {"after_set_pos": k1, "after_set_quat": k2}})
    # find
    t = render.attach_new_node("scene")
    t.attach_new_node("table").attach_new_node("deep")
    t.attach_new_node("room")
    f = {
        "scene": not render.find("scene").is_empty(),
        "scene/table": not render.find("scene/table").is_empty(),
        "table": not render.find("table").is_empty(),
        "**/table": not render.find("**/table").is_empty(),
        "**/deep": not render.find("**/deep").is_empty(),
        "scene/*": render.find("scene/*").name,
        "nothing": render.find("nothing").is_empty(),
    }
    cases.append({"in": {"case": "find"}, "out": f})
    return cases


# --------------------------------------------------------------------------------------
# Blends
# --------------------------------------------------------------------------------------


def blend_cases():
    blends = {"noBlend": NoBlendType(), "easeIn": EaseInBlendType(), "easeOut": EaseOutBlendType(),
              "easeInOut": EaseInOutBlendType()}
    cases = []
    for name, b in blends.items():
        ts = [i / 64 for i in range(65)] + [0.001, 0.999, 1e-9]
        cases.append({"in": {"blend": name}, "out": [[t, b(t)] for t in ts]})
    return cases


# --------------------------------------------------------------------------------------
# Task manager scenarios
# --------------------------------------------------------------------------------------


class Scenario:
    def __init__(self, name, specs_setup, between=None, steps=6):
        self.name = name
        self.setup = specs_setup
        self.between = between or {}
        self.steps = steps
        self.trace = []
        self.step = 0
        self.runs = {}  # task spec id -> count


def run_ops(sc, ops):
    for op in ops:
        kind = op["op"]
        if kind == "add":
            add_task(sc, op["task"])
        elif kind == "add_if_absent":
            if not tm.hasTaskNamed(op["task"]["name"]):
                add_task(sc, op["task"])
        elif kind == "later":
            add_task(sc, op["task"], later=op["delay"])
        elif kind == "remove":
            tm.remove(op["name"])
        elif kind == "has":
            sc.trace.append({"f": sc.step, "e": "has", "name": op["name"], "value": bool(tm.hasTaskNamed(op["name"]))})
        else:
            raise ValueError(kind)


def add_task(sc, spec, later=None):
    key = id(spec)
    sc.runs.setdefault(key, 0)

    def fn(task):
        n = sc.runs[key]
        sc.runs[key] += 1
        sc.trace.append({"f": sc.step, "e": "run", "task": spec["name"], "n": n, "time": task.time, "frame": task.frame})
        on_run = spec.get("on_run", {})
        run_ops(sc, on_run.get(str(n), on_run.get("*", [])))
        r = spec.get("ret", {})
        ret = r.get(str(n), r.get("*", "cont"))
        if ret == "cont":
            return task.cont
        if ret == "done":
            return task.done
        if ret == "none":
            return None
        if ret.startswith("again:"):
            task.delayTime = float(ret.split(":")[1])
            return task.again
        raise ValueError(ret)

    kw = {}
    if "sort" in spec:
        kw["sort"] = spec["sort"]
    if "priority" in spec:
        kw["priority"] = spec["priority"]
    if later is not None:
        tm.doMethodLater(later, fn, spec["name"], **kw)
    else:
        if "delay" in spec:
            kw["delay"] = spec["delay"]
        tm.add(fn, spec["name"], **kw)


def run_scenario(name, setup, between=None, steps=6, note=""):
    # fresh state: remove every task the previous scenario left
    for t in list(tm.getAllTasks()):
        if t.name not in {"resetPrevTransform", "dataLoop", "ivalLoop", "eventManager",
                          "garbageCollectStates", "igLoop", "audioLoop", "collisionLoop"}:
            t.remove()
    sc = Scenario(name, setup, between, steps)
    run_ops(sc, setup)
    for i in range(steps):
        sc.step = i
        run_ops(sc, (between or {}).get(str(i), []))
        tm.step()
    # leftover task names after the last step
    left = sorted(t.name for t in tm.getAllTasks() if t.name not in {
        "resetPrevTransform", "dataLoop", "ivalLoop", "eventManager", "garbageCollectStates",
        "igLoop", "audioLoop", "collisionLoop"})
    return {"in": {"name": name, "setup": setup, "between": between or {}, "steps": steps, "dt": DT},
            "out": {"trace": sc.trace, "left": left}, "note": note}


def T(name, **kw):
    d = {"name": name}
    d.update(kw)
    return d


def task_cases():
    cases = []
    cases.append(run_scenario("order_and_sort", [
        {"op": "add", "task": T("a")}, {"op": "add", "task": T("b", sort=-1)},
        {"op": "add", "task": T("c")}, {"op": "add", "task": T("d", sort=10)},
        {"op": "add", "task": T("e", sort=-50)}], steps=3))
    cases.append(run_scenario("priority", [
        {"op": "add", "task": T("p1", priority=5)}, {"op": "add", "task": T("p2", priority=10)},
        {"op": "add", "task": T("p3")}], steps=2))
    cases.append(run_scenario("add_during_frame", [
        {"op": "add", "task": T("adder", ret={"*": "done"}, on_run={"*": [
            {"op": "add", "task": T("new0")},
            {"op": "add", "task": T("newlow", sort=-5)},
            {"op": "add", "task": T("newhigh", sort=5)}]})},
        {"op": "add", "task": T("x")}], steps=3))
    cases.append(run_scenario("do_method_later", [
        {"op": "later", "delay": 0, "task": T("l0", ret={"*": "done"})},
        {"op": "later", "delay": 0.15, "task": T("l15", ret={"*": "done"})},
        {"op": "later", "delay": 0.25, "task": T("l25", ret={"*": "done"})},
        {"op": "add", "task": T("plain")},
        {"op": "has", "name": "l15"}, {"op": "has", "name": "nope"}], steps=6))
    cases.append(run_scenario("delay_keyword", [
        {"op": "add", "task": T("dly", delay=0.25, ret={"*": "done"})},
        {"op": "add", "task": T("plainB")}, {"op": "add", "task": T("plainC")}], steps=6,
        note="a woken task runs after the same-sort tasks that were already active"))
    cases.append(run_scenario("again", [
        {"op": "add", "task": T("ag", ret={"0": "again:0.25", "1": "again:0.25", "*": "done"})}], steps=10))
    cases.append(run_scenario("remove_self_and_other", [
        {"op": "add", "task": T("selfrm", on_run={"*": [{"op": "remove", "name": "selfrm"}]})},
        {"op": "add", "task": T("first", on_run={"*": [{"op": "remove", "name": "later1"}]})},
        {"op": "add", "task": T("later1")},
        {"op": "add", "task": T("victim")},
        {"op": "add", "task": T("killer", on_run={"*": [{"op": "remove", "name": "victim"}]})}], steps=3))
    cases.append(run_scenario("duplicates_and_remove_all", [
        {"op": "add", "task": T("dup", on_run={"1": [{"op": "has", "name": "dup"}]})},
        {"op": "add", "task": T("dup")}, {"op": "has", "name": "dup"}],
        between={"2": [{"op": "remove", "name": "dup"}, {"op": "has", "name": "dup"}]}, steps=4))
    cases.append(run_scenario("add_if_absent", [
        {"op": "add_if_absent", "task": T("once")}, {"op": "add_if_absent", "task": T("once")},
        {"op": "later", "delay": 0.25, "task": T("slept")},
        {"op": "add_if_absent", "task": T("slept")}, {"op": "has", "name": "slept"}], steps=3))
    cases.append(run_scenario("return_none_is_done", [
        {"op": "add", "task": T("retnone", ret={"*": "none"})}], steps=3))
    cases.append(run_scenario("readd_same_frame", [
        {"op": "add", "task": T("dn", ret={"*": "done"}, on_run={"*": [{"op": "add", "task": T("dn2")}]})}], steps=3))
    cases.append(run_scenario("between_frames_add", [
        {"op": "add", "task": T("base")}],
        between={"2": [{"op": "add", "task": T("late")}, {"op": "later", "delay": 0.05, "task": T("late_l")}]}, steps=5))
    cases.append(run_scenario("delayed_remove", [
        {"op": "later", "delay": 0.25, "task": T("pending")}],
        between={"1": [{"op": "remove", "name": "pending"}, {"op": "has", "name": "pending"}]}, steps=5))
    cases.append(run_scenario("delayed_task_adds_and_removes_itself", [
        {"op": "later", "delay": 0.15, "task": T("self", ret={"*": "cont"}, on_run={"1": [{"op": "remove", "name": "self"}]})}], steps=6))
    return cases


# --------------------------------------------------------------------------------------
# Messenger scenarios
# --------------------------------------------------------------------------------------


def messenger_cases():
    cases = []

    class Obj:
        pass

    sc_obj = Obj()

    def run(name, ops_script, note=""):
        messenger.clear()
        log = []
        handlers = {}

        def make_handler(hspec):
            hid = hspec["id"]

            def h(*args):
                log.append({"e": "call", "h": hid, "args": list(args)})
                for op in hspec.get("ops", []):
                    do(op)

            return h

        def do(op):
            k = op["op"]
            if k == "accept":
                messenger.accept(op["event"], sc_obj_base, make_handler(op["handler"]), op["handler"].get("extra", []))
            elif k == "ignore":
                messenger.ignore(op["event"], sc_obj_base)
            elif k == "send":
                messenger.send(op["event"], op.get("args", []))
            elif k == "events":
                log.append({"e": "events", "value": messenger.getEvents()})
            elif k == "accepting":
                log.append({"e": "accepting", "event": op["event"], "value": bool(messenger.isAccepting(op["event"], sc_obj_base))})
            elif k == "baseline":
                baseline.clear()
                baseline.extend(messenger.getEvents())
            elif k == "remove_mode_events":
                for event in messenger.getEvents():
                    if event in baseline:
                        continue
                    messenger.ignore(event, sc_obj_base)
            else:
                raise ValueError(k)

        sc_obj_base = DirectObjectLike()
        baseline = []
        for op in ops_script:
            do(op)
        return {"in": {"name": name, "ops": ops_script}, "out": log, "note": note}

    from direct.showbase.DirectObject import DirectObject

    class DirectObjectLike(DirectObject):
        pass

    def h(i, ops=None, extra=None):
        d = {"id": i}
        if ops:
            d["ops"] = ops
        if extra:
            d["extra"] = extra
        return d

    cases.append(run("accept_send_ignore", [
        {"op": "accept", "event": "a", "handler": h("h1")},
        {"op": "send", "event": "a"}, {"op": "send", "event": "a", "args": [1, "x"]},
        {"op": "send", "event": "unknown"},
        {"op": "ignore", "event": "a"}, {"op": "send", "event": "a"},
        {"op": "ignore", "event": "never"}, {"op": "events"}]))
    cases.append(run("accept_replaces_and_extra_args", [
        {"op": "accept", "event": "e", "handler": h("old")},
        {"op": "accept", "event": "e", "handler": h("new", extra=["x", 2])},
        {"op": "send", "event": "e", "args": ["s"]}, {"op": "events"}]))
    cases.append(run("event_order", [
        {"op": "accept", "event": "z", "handler": h("hz")}, {"op": "accept", "event": "a", "handler": h("ha")},
        {"op": "accept", "event": "m", "handler": h("hm")}, {"op": "events"},
        {"op": "accept", "event": "z", "handler": h("hz2")}, {"op": "events"},
        {"op": "ignore", "event": "a"}, {"op": "accept", "event": "a", "handler": h("ha2")}, {"op": "events"}]))
    cases.append(run("baseline", [
        {"op": "accept", "event": "window-event", "handler": h("w")},
        {"op": "accept", "event": "close-scene", "handler": h("c")},
        {"op": "baseline"},
        {"op": "accept", "event": "escape", "handler": h("esc")},
        {"op": "accept", "event": "mouse1", "handler": h("m1")},
        {"op": "accept", "event": "close-scene", "handler": h("c_mode")},
        {"op": "events"}, {"op": "remove_mode_events"}, {"op": "events"},
        {"op": "send", "event": "close-scene"}, {"op": "send", "event": "escape"}]))
    cases.append(run("handler_ignores_itself", [
        {"op": "accept", "event": "e", "handler": h("self_ignore", ops=[{"op": "ignore", "event": "e"}])},
        {"op": "send", "event": "e"}, {"op": "send", "event": "e"}, {"op": "events"}]))
    cases.append(run("handler_replaces_itself", [
        {"op": "accept", "event": "e", "handler": h("first", ops=[
            {"op": "accept", "event": "e", "handler": h("second")}])},
        {"op": "send", "event": "e"}, {"op": "send", "event": "e"}]))
    cases.append(run("nested_send", [
        {"op": "accept", "event": "outer", "handler": h("o", ops=[{"op": "send", "event": "inner", "args": ["from_outer"]}])},
        {"op": "accept", "event": "inner", "handler": h("i")},
        {"op": "send", "event": "outer"}]))
    cases.append(run("handler_ignores_other", [
        {"op": "accept", "event": "a", "handler": h("a", ops=[{"op": "ignore", "event": "b"}])},
        {"op": "accept", "event": "b", "handler": h("b")},
        {"op": "send", "event": "a"}, {"op": "send", "event": "b"}, {"op": "accepting", "event": "b"},
        {"op": "accepting", "event": "a"}]))
    return cases


# --------------------------------------------------------------------------------------
# Intervals
# --------------------------------------------------------------------------------------


def interval_cases():
    cases = []

    def scenario(name, build, script, steps, note=""):
        for t in list(tm.getAllTasks()):
            pass
        log = []
        state = {"step": 0}
        built = build(log, state)
        for i in range(steps):
            state["step"] = i
            for op in script.get(str(i), []):
                k = op[0]
                iv = built[op[1]]
                if k == "start":
                    iv.start()
                elif k == "pause":
                    iv.pause()
                elif k == "resume":
                    iv.resume()
                elif k == "finish":
                    iv.finish()
                elif k == "loop":
                    iv.loop()
                log.append({"f": i, "e": k, "iv": op[1], "playing": bool(iv.isPlaying())})
            tm.step()
            for key, iv in built.items():
                log.append({"f": i, "e": "after_step", "iv": key, "playing": bool(iv.isPlaying())})
        n_logged = len(log)
        for iv in built.values():
            iv.finish()
        del log[n_logged:]
        return {"in": {"name": name, "script": script, "steps": steps, "dt": DT}, "out": log, "note": note}

    def lerp_func(log, name, state, frm, to, dur, blend=None):
        def f(v):
            log.append({"f": state["step"], "e": "func", "iv": name, "v": v})

        kw = {}
        if blend:
            kw["blendType"] = blend
        return LerpFunc(f, fromData=frm, toData=to, duration=dur, **kw)

    cases.append(scenario("lerpfunc_noblend", lambda log, st: {"a": lerp_func(log, "a", st, 0.0, 1.0, 0.45)},
                          {"1": [["start", "a"]]}, 8))
    cases.append(scenario("lerpfunc_ease", lambda log, st: {"a": lerp_func(log, "a", st, 2.0, -1.0, 0.45, "easeInOut")},
                          {"0": [["start", "a"]]}, 8))
    cases.append(scenario("lerpfunc_pause_resume", lambda log, st: {"a": lerp_func(log, "a", st, 0.0, 1.0, 0.65)},
                          {"0": [["start", "a"]], "3": [["pause", "a"]], "5": [["resume", "a"]]}, 11))
    cases.append(scenario("lerpfunc_finish", lambda log, st: {"a": lerp_func(log, "a", st, 0.0, 1.0, 0.65)},
                          {"0": [["start", "a"]], "2": [["finish", "a"]]}, 5))
    cases.append(scenario("lerpfunc_loop", lambda log, st: {"a": lerp_func(log, "a", st, 0.0, 1.0, 0.22)},
                          {"0": [["loop", "a"]]}, 9))

    def par(log, st):
        return {"p": Parallel(lerp_func(log, "x", st, 0.0, 1.0, 0.07, "easeInOut"),
                              lerp_func(log, "y", st, 5.0, 6.0, 0.35, "easeInOut"))}

    cases.append(scenario("parallel", par, {"0": [["start", "p"]]}, 6,
                          note="the 0.07 s lerp finishes in the first step; Parallel ends with the longest child"))
    cases.append(scenario("empty_parallel", lambda log, st: {"p": Parallel()},
                          {"0": [["pause", "p"]], "1": [["start", "p"]]}, 3))

    def seq(log, st):
        return {"s": Sequence(lerp_func(log, "a", st, 0.0, 1.0, 0.25), Wait(0.12), lerp_func(log, "b", st, 3.0, 4.0, 0.25))}

    cases.append(scenario("sequence", seq, {"0": [["start", "s"]]}, 9))
    return cases


# --------------------------------------------------------------------------------------
# Keys
# --------------------------------------------------------------------------------------


def key_cases():
    reg = ButtonRegistry.ptr()
    labels = ["escape", "space", "enter", "tab", "backspace", "delete", "arrow_left", "arrow_right",
              "arrow_up", "arrow_down", "shift", "lshift", "rshift", "control", "lcontrol", "rcontrol",
              "alt", "lalt", "ralt", "meta", "lmeta", "rmeta", "home", "end", "page_up", "page_down",
              "insert", "caps_lock", "num_lock", "mouse1", "mouse2", "mouse3", "wheel_up", "wheel_down"]
    names = []
    for label in labels:
        handle = reg.find_button(label)
        if handle.get_name() == "" or handle == handle.__class__():
            names.append({"label": label, "registered": False, "alias": None})
            continue
        alias = handle.get_alias()
        names.append({"label": label, "registered": True, "name": handle.get_name(),
                      "alias": alias.get_name() if alias.get_name() not in ("", "none") else None})
    ascii_names = [KeyboardButton.ascii_key(ch).get_name() for ch in "abcdefghijklmnopqrstuvwxyz0123456789"]
    return [{"in": {"what": "buttons"}, "out": names}, {"in": {"what": "ascii"}, "out": ascii_names}]


def main() -> None:
    write("hpr.json", "NodePath.set_hpr/get_hpr/get_quat/get_mat and set_quat/get_hpr in f32", hpr_cases())
    write("blend.json", "LerpBlendHelpers blend types sampled at t in steps of 1/64", blend_cases())
    write("tasks.json", "taskMgr scenarios; trace entries per run of a task and per has() query", task_cases())
    write("messenger.json", "messenger scenarios (accept/ignore/send/getEvents)", messenger_cases())
    write("intervals.json", "LerpFunc / Parallel / Sequence traces under a manual clock", interval_cases())
    write("keys.json", "button names and aliases of Panda's registry", key_cases())
    write("vectors.json", "NodePath transform queries", nodepath_cases())


if __name__ == "__main__":
    main()
    sys.exit(0)
