"""Reference data of work package C07 (ball params, sets, datatypes, NullObject) -> fixtures/c07/.

Run it on its own (``.\\oracle\\run.ps1 oracle\\gen_c07.py [--out DIR]``); ``generate(out)`` has the
signature of the other generators, so that ``gen_all.py`` can list it as ``"c07": "gen_c07"``.

What the older fixtures already cover (and this one does not repeat): the prebuilt ``BallParams`` and
their defaults per game (``unit/objects/params_and_specs.json``), the ballsets with their model ids,
conversion maps and model paths (``unit/objects/ballsets.json``), and the files of a ball, a ball's
history and params (``serialization/objects/ball_*``). This generator adds what those tables do not
show: error messages, the random stream, capacities, equality and byte-exact files of many more shapes.

Tables (``{"meta", "cases": [{"in", "out" | "error"}]}`` as in ``fixtures/README.md``; a failing case
also carries ``"message"``, ``str(exception)``):

* ``orientation_random``: ``np.random.seed(seed)``, then ``n`` calls of ``BallOrientation.random()``;
  ``out`` = the orientations and the next ``np.random.rand()``
* ``ball_draws``: ``np.random.seed(seed)``, then a list of operations (``new``, ``create``, ``dummy``,
  ``structure_minimal``, ``structure_full``, ``copy``, ``copy_drop``) on balls; ``out`` = the
  orientation of every ball and the next ``np.random.rand()`` (how many numbers each operation draws)
* ``ball_params``: ``BallParams(**kwargs)``; ``out`` = all fields and ``u_sp``, or the error
* ``ball_params_structure``: ``conversion[JSON].structure(dict, BallParams)`` (defaults for missing keys,
  ``ClassValidationError`` for bad values)
* ``history_add``: ``add`` of a list of states; ``out`` = what the history holds, its capacity and
  where the first ``AssertionError`` happened
* ``history_get``: ``history[i]``
* ``history_from_vectorization``: ``BallHistory.from_vectorization`` of raw arrays, and what the
  history does afterwards (states, ``capacity`` after ``copy`` and after one more ``add``)
* ``history_eq``, ``ball_state_eq``: ``==`` of two histories / two states
* ``history_files``: the files of a history: JSON text, YAML text, msgpack hex
* ``ball_files``: the files of a ball built from a description; JSON text and msgpack hex
* ``ballset``: ``ids``, ``_ensure_valid``, ``ball_path`` and ``get_ballset`` for good and bad ids
* ``null_object``: ``NullObject`` and its files
"""

from __future__ import annotations

import argparse
import sys
import tempfile
from pathlib import Path
from typing import Any, Callable

import common as c  # noqa: F401  (isolation check first)
import numpy as np

from pooltool.objects.ball.datatypes import Ball, BallHistory, BallOrientation, BallState
from pooltool.objects.ball.params import BallParams
from pooltool.objects.ball.sets import BallSet, ballsets, get_ballset, get_ballset_names
from pooltool.objects.datatypes import NullObject
from pooltool.serialize import SerializeFormat, conversion

SUB = "c07"
NAN = float("nan")
INF = float("inf")


# --------------------------------------------------------------------------------------
# Helpers
# --------------------------------------------------------------------------------------


def rec(fn: Callable[[], Any]) -> dict[str, Any]:
    """``{"out": data}`` or ``{"error": ExceptionName, "message": str(e)}``."""
    try:
        return {"out": c.to_data(fn())}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__, "message": str(e)}


def table(out: Path, name: str, fn: str, cases: list[tuple[dict[str, Any], Callable[[], Any]]], note: str = "") -> None:
    rows = []
    for inp, call in cases:
        rows.append({"in": inp, **rec(call)})
    meta = {
        "function": fn,
        "note": note,
        "n_cases": len(rows),
        "n_errors": sum(1 for r in rows if "error" in r),
    }
    c.write_table(out / SUB / f"{name}.json", meta, rows)
    c.say(f"  {SUB}/{name}: {len(rows)} cases ({meta['n_errors']} errors)")


def state_dict(rvw, s: int, t: float) -> dict[str, Any]:
    return {"rvw": [[float(x) for x in row] for row in rvw], "s": int(s), "t": float(t)}


def mk_state(d: dict[str, Any]) -> BallState:
    t = d["t"]
    if t != t:
        # a NaN object of its own: Python's `a is b` shortcut in `==` must not hide
        # that two NaN times are unequal
        t = float("nan")
    return BallState(np.array(d["rvw"], dtype=np.float64), d["s"], t)


def mk_history(states: list[dict[str, Any]]) -> BallHistory:
    h = BallHistory()
    for d in states:
        h.add(mk_state(d))
    return h


def hist_data(h: BallHistory) -> dict[str, Any]:
    return {
        "len": len(h),
        "capacity": h.capacity,
        "rvws": h.rvws.tolist(),
        "ss": h.ss.tolist(),
        "ts": h.ts.tolist(),
    }


def orientation_data(o: BallOrientation) -> dict[str, Any]:
    return {"pos": [float(x) for x in o.pos], "sphere": [float(x) for x in o.sphere]}


def random_states(rng: np.random.Generator, n: int, *, nan_rows: bool = False) -> list[dict[str, Any]]:
    states = []
    t = float(rng.choice([0.0, 0.5, 1e-9, 3.25]))
    for _ in range(n):
        rvw = c.rand_vec(rng, scale=float(rng.choice([0.01, 1.0, 100.0])), dim=9).reshape(3, 3)
        if nan_rows and rng.integers(0, 4) == 0:
            rvw[0] = [NAN, NAN, NAN]
        if rng.integers(0, 6) == 0:
            rvw[1] = [-0.0, 0.0, -0.0]
        s = int(rng.integers(0, 7))
        states.append(state_dict(rvw, s, t))
        t = t + float(rng.choice([0.0, 0.0, 1e-12, 0.01, 0.4, 2.5]))
    return states


# --------------------------------------------------------------------------------------
# Random stream
# --------------------------------------------------------------------------------------


def gen_orientation_random(out: Path) -> None:
    cases = []
    for seed in [0, 1, 2, 3, 5, 7, 42, 123, 2024, 99999, 2**31 - 1, 2**32 - 1]:
        for n in (1, 2, 5):

            def call(seed=seed, n=n):
                np.random.seed(seed)
                orientations = [orientation_data(BallOrientation.random()) for _ in range(n)]
                return {"orientations": orientations, "next": float(np.random.rand())}

            cases.append(({"seed": seed, "n": n}, call))
    table(out, "orientation_random", "BallOrientation.random", cases,
          "np.random.seed(seed); n draws of BallOrientation.random(); next = np.random.rand() afterwards")


def gen_ball_draws(out: Path) -> None:
    ops_sets = [
        ["new"],
        ["new", "new", "new"],
        ["create"],
        ["dummy", "create", "new"],
        ["structure_minimal"],
        ["structure_full"],
        ["structure_full", "structure_minimal", "structure_full"],
        ["new", "copy", "copy_drop"],
        ["create", "copy"],
    ]
    cases = []
    for seed in (0, 4, 77, 12345):
        for ops in ops_sets:

            def call(seed=seed, ops=ops):
                np.random.seed(seed)
                balls = []
                orientations = []
                for k, op in enumerate(ops):
                    if op == "new":
                        b = Ball(id=f"b{k}")
                    elif op == "create":
                        b = Ball.create(f"c{k}", xy=[0.5, 1.5], m=0.2)
                    elif op == "dummy":
                        b = Ball.dummy()
                    elif op == "structure_minimal":
                        b = conversion[SerializeFormat.JSON].structure({"id": f"s{k}"}, Ball)
                    elif op == "structure_full":
                        b = conversion[SerializeFormat.JSON].structure(
                            {
                                "id": f"f{k}",
                                "initial_orientation": {"pos": [1, 1, 1, 1], "sphere": [0.5, 0.25, 0.125, 0.0625]},
                            },
                            Ball,
                        )
                    elif op in ("copy", "copy_drop"):
                        b = balls[-1].copy(drop_history=(op == "copy_drop"))
                    else:
                        raise ValueError(op)
                    balls.append(b)
                    orientations.append(orientation_data(b.initial_orientation))
                return {"orientations": orientations, "next": float(np.random.rand())}

            cases.append(({"seed": seed, "ops": ops}, call))
    table(out, "ball_draws", "Ball(...)", cases,
          "how many numbers of the np.random stream each way of making a ball consumes")


# --------------------------------------------------------------------------------------
# BallParams
# --------------------------------------------------------------------------------------

FIELDS = ["m", "R", "u_s", "u_r", "u_sp_proportionality", "u_b", "e_b", "e_t", "e_c", "f_c", "g"]
VALIDATED = ["u_s", "u_r", "u_sp_proportionality", "u_b", "f_c"]
ODD_VALUES = [-1.0, 0.0, -0.0, NAN, INF, -INF, 1e-300, -1e-5, 1e22, 1e16, -1e16, 123456789.123, 5e-324, -5e-324, 0.1, 1.0]


def params_data(p: BallParams) -> dict[str, Any]:
    d = {f: getattr(p, f) for f in FIELDS}
    d["u_sp"] = p.u_sp
    return d


def gen_ball_params(out: Path) -> None:
    rng = c.rng_for("c07.params")
    kwargs_list: list[dict[str, float]] = [{}]
    for name in FIELDS:
        for v in ODD_VALUES:
            kwargs_list.append({name: v})
    # two bad fields at once: the first in declaration order is reported
    kwargs_list.append({"u_b": -1.0, "u_s": -2.0})
    kwargs_list.append({"f_c": 0.0, "u_r": 0.0, "u_sp_proportionality": 3.0})
    kwargs_list.append({"g": -9.81, "m": -1.0, "R": 0.0, "e_c": -1.0})
    for _ in range(120):
        kw = {}
        for name in FIELDS:
            if rng.integers(0, 2):
                kw[name] = float(c.mixed_scale(rng, 1e-4, 50.0))
        kwargs_list.append(kw)
    cases = []
    for kw in kwargs_list:
        cases.append(({"kwargs": kw}, lambda kw=kw: params_data(BallParams(**kw))))
    table(out, "ball_params", "BallParams", cases, "BallParams(**kwargs): fields, u_sp, validation messages")

    structure_inputs: list[dict[str, Any]] = [
        {},
        {"m": 1},
        {"m": 1, "R": 2, "u_s": 3, "u_r": 4, "u_sp_proportionality": 5, "u_b": 6, "e_b": 7, "e_t": 8, "e_c": 9, "f_c": 10, "g": 11},
        {"u_s": -1.0},
        {"u_s": 0},
        {"u_r": 0.0, "f_c": -3},
        {"g": 0.0, "m": -2.0},
        {"unknown": 3.0},
        {"u_s": NAN},
        {"u_s": INF, "e_b": -INF},
        {"m": None},
        {"m": [1.0]},
        {"R": True},
    ]
    cases = []
    for inp in structure_inputs:
        cases.append(({"value": inp}, lambda inp=inp: params_data(conversion[SerializeFormat.JSON].structure(inp, BallParams))))
    table(out, "ball_params_structure", "conversion[JSON].structure(.., BallParams)", cases,
          "defaults for missing keys, ints become floats, validators run (ClassValidationError)")


# --------------------------------------------------------------------------------------
# BallHistory
# --------------------------------------------------------------------------------------


def gen_history(out: Path) -> None:
    rng = c.rng_for("c07.history")

    # ---- add
    add_cases: list[list[dict[str, Any]]] = [[]]
    for n in (1, 2, 15, 16, 17, 31, 32, 33, 34, 64, 65):
        add_cases.append(random_states(rng, n))
    for n in (3, 20):
        add_cases.append(random_states(rng, n, nan_rows=True))
    base = random_states(rng, 4)
    nan_t = [dict(s) for s in base]
    nan_t[2]["t"] = NAN
    add_cases.append(nan_t)
    first_nan = [dict(s) for s in base]
    first_nan[0]["t"] = NAN
    add_cases.append(first_nan)
    decreasing = [dict(s) for s in base]
    decreasing[3]["t"] = decreasing[2]["t"] - 1e-9
    add_cases.append(decreasing)
    inf_t = [dict(s) for s in base]
    inf_t[1]["t"] = INF
    inf_t[2]["t"] = INF
    inf_t[3]["t"] = INF
    add_cases.append(inf_t)
    one_t = [dict(s, t=1.0) for s in base]
    add_cases.append(one_t)

    def run_add(states):
        h = BallHistory()
        error_at = None
        message = None
        for i, d in enumerate(states):
            try:
                h.add(mk_state(d))
            except AssertionError as e:
                error_at = i
                message = str(e)
                break
        return {"history": hist_data(h), "error_at": error_at, "message": message}

    table(out, "history_add", "BallHistory.add", [({"states": s}, lambda s=s: run_add(s)) for s in add_cases],
          "add in order; stops at the first AssertionError (error_at), the history keeps what was added before")

    # ---- get
    get_cases = []
    for n in (0, 1, 3, 17):
        states = random_states(rng, n, nan_rows=True)
        for i in sorted({-n - 2, -n - 1, -n, -1, 0, 1, n - 1, n, n + 1} | {2, -2}):
            get_cases.append((states, i))

    def run_get(states, i):
        h = mk_history(states)
        st = h[i]
        return state_dict(st.rvw, st.s, st.t)

    table(out, "history_get", "BallHistory.__getitem__",
          [({"states": s, "index": i}, lambda s=s, i=i: run_get(s, i)) for s, i in get_cases],
          "history[i]; negative indices count from the end; IndexError outside -len..len-1")

    # ---- from_vectorization
    def mk_vec(n: int, ts: list[float] | None = None, ss: list[float] | None = None):
        states = random_states(rng, n, nan_rows=True)
        return {
            "rvws": [s["rvw"] for s in states],
            "ss": ss if ss is not None else [float(s["s"]) for s in states],
            "ts": ts if ts is not None else [s["t"] for s in states],
        }

    vec_cases: list[dict[str, Any]] = [mk_vec(0), mk_vec(1), mk_vec(5), mk_vec(16), mk_vec(20)]
    vec_cases.append(mk_vec(3, ts=[0.0, 2.0, 1.0]))
    vec_cases.append(mk_vec(3, ts=[0.0, 1.0, 1.0]))
    vec_cases.append(mk_vec(3, ts=[0.0, NAN, -5.0]))
    vec_cases.append(mk_vec(3, ts=[INF, INF, 3.0]))
    vec_cases.append(mk_vec(3, ts=[-INF, 0.0, INF]))
    vec_cases.append(mk_vec(4, ss=[2.7, 3.0, -1.5, 6.9]))
    vec_cases.append(mk_vec(2, ss=[1e15, -1e15]))
    vec_cases.append(mk_vec(4, ts=[1.0, 1.0, 1.0, 1.0]))

    def run_vec(v):
        rvws = np.array(v["rvws"], dtype=np.float64)
        ss = np.array(v["ss"], dtype=np.float64)
        ts = np.array(v["ts"], dtype=np.float64)
        h = BallHistory.from_vectorization((rvws, ss, ts))
        data = hist_data(h)
        data["states"] = [state_dict(st.rvw, st.s, st.t) for st in h]
        data["copy_capacity"] = h.copy().capacity
        last_t = float(h.ts[-1]) if len(h) else 0.0
        h.add(BallState(np.zeros((3, 3)), 3, last_t + 1.0))
        data["capacity_after_add"] = h.capacity
        data["len_after_add"] = len(h)
        return data

    table(out, "history_from_vectorization", "BallHistory.from_vectorization",
          [({**v}, lambda v=v: run_vec(v)) for v in vec_cases],
          "raw arrays; ss are floats that BallState turns into int by truncation; capacity = length "
          "after from_vectorization and copy, then doubles (min 16) on the next add")

    # ---- eq
    eq_pairs: list[tuple[list[dict[str, Any]], list[dict[str, Any]]]] = []
    a = random_states(rng, 5, nan_rows=True)
    eq_pairs.append((a, [dict(s) for s in a]))
    eq_pairs.append(([], []))
    eq_pairs.append((a, a[:4]))
    changed = [dict(s) for s in a]
    changed[2] = dict(changed[2], s=(changed[2]["s"] + 1) % 7)
    eq_pairs.append((a, changed))
    changed = [dict(s) for s in a]
    changed[4] = dict(changed[4], t=changed[4]["t"] + 1e-9)
    eq_pairs.append((a, changed))
    zero = [state_dict(np.zeros((3, 3)), 0, 0.0)]
    neg_zero = [state_dict(-np.zeros((3, 3)), 0, -0.0)]
    eq_pairs.append((zero, neg_zero))
    nan_a = [state_dict(np.full((3, 3), NAN), 0, 0.0)]
    eq_pairs.append((nan_a, [dict(s) for s in nan_a]))
    nan_t_a = [state_dict(np.zeros((3, 3)), 0, 0.0)]
    eq_pairs.append((nan_t_a, [state_dict(np.zeros((3, 3)), 1, 0.0)]))

    def run_eq(x, y):
        return mk_history(x) == mk_history(y)

    table(out, "history_eq", "BallHistory.__eq__", [({"a": x, "b": y}, lambda x=x, y=y: run_eq(x, y)) for x, y in eq_pairs],
          "len, rvws (equal_nan), ss, ts; -0.0 equals 0.0")

    state_pairs = []
    base_state = state_dict(np.arange(9.0).reshape(3, 3), 2, 1.5)
    state_pairs.append((base_state, dict(base_state)))
    state_pairs.append((base_state, dict(base_state, t=1.6)))
    state_pairs.append((base_state, dict(base_state, s=3)))
    state_pairs.append((base_state, state_dict(np.arange(9.0).reshape(3, 3) + 1e-12, 2, 1.5)))
    state_pairs.append((state_dict(np.full((3, 3), NAN), 0, 0.0), state_dict(np.full((3, 3), NAN), 0, 0.0)))
    state_pairs.append((state_dict(np.zeros((3, 3)), 0, NAN), state_dict(np.zeros((3, 3)), 0, NAN)))
    state_pairs.append((state_dict(np.zeros((3, 3)), 0, 0.0), state_dict(-np.zeros((3, 3)), 0, -0.0)))
    table(out, "ball_state_eq", "BallState.__eq__",
          [({"a": x, "b": y}, lambda x=x, y=y: mk_state(x) == mk_state(y)) for x, y in state_pairs],
          "are_dataclasses_equal: rvw equal_nan, t with ==, two distinct NaN times are unequal")

    # ---- files of a history
    def files_of(obj: Any, formats=("json", "yaml", "msgpack")) -> dict[str, Any]:
        result: dict[str, Any] = {}
        with tempfile.TemporaryDirectory() as tmp:
            for fmt in formats:
                path = Path(tmp) / f"x.{fmt}"
                conversion.unstructure_to(obj, path)
                raw = path.read_bytes()
                if fmt == "msgpack":
                    result[fmt] = raw.hex()
                else:
                    result[fmt] = raw.decode("utf-8").replace("\r\n", "\n")
        return result

    file_cases = [[]] + [random_states(rng, n, nan_rows=True) for n in (1, 2, 5, 17)]
    table(out, "history_files", "conversion.unstructure_to(history, path)",
          [({"states": s}, lambda s=s: files_of(mk_history(s))) for s in file_cases],
          "bytes of the json / yaml / msgpack file (msgpack as hex); reading them gives the history back")


# --------------------------------------------------------------------------------------
# Ball files
# --------------------------------------------------------------------------------------


def gen_ball_files(out: Path) -> None:
    rng = c.rng_for("c07.ballfiles")
    descriptions: list[dict[str, Any]] = []
    for i, (n, n_cts, ballset, xy, params) in enumerate(
        [
            (0, 0, None, None, {}),
            (0, 0, "pooltool_pocket", [0.5, 1.25], {}),
            (3, 0, "billiard", [0.1, 0.2], {"m": 0.21, "R": 0.03075, "f_c": 0.15}),
            (5, 7, "generic_snooker", [2.0, 1.0], {"u_s": 0.5, "g": 9.7}),
            (17, 2, "pooltool_pocket", None, {"e_b": 0.9, "e_t": 0.4, "e_c": 0.8}),
            (2, 18, None, [0.0, 0.0], {"m": 24.0, "g": 10.8}),
        ]
    ):
        descriptions.append(
            {
                "seed": 100 + i,
                "id": ["cue", "1", "red_01", "8", "x y", "ballé"][i],
                "xy": xy,
                "ballset": ballset,
                "params": params,
                "states": random_states(rng, n),
                "states_cts": random_states(rng, n_cts),
                "state": state_dict(rng.normal(size=(3, 3)), int(rng.integers(0, 7)), float(rng.uniform(0, 3))) if i % 2 else None,
            }
        )

    def build(d: dict[str, Any]) -> Ball:
        np.random.seed(d["seed"])
        ballset = get_ballset(d["ballset"]) if d["ballset"] else None
        ball = Ball.create(d["id"], xy=d["xy"], ballset=ballset, **d["params"])
        if d["state"] is not None:
            ball.state = mk_state(d["state"])
        for s in d["states"]:
            ball.history.add(mk_state(s))
        for s in d["states_cts"]:
            ball.history_cts.add(mk_state(s))
        return ball

    def run(d: dict[str, Any]) -> dict[str, Any]:
        ball = build(d)
        data = files_of_ball(ball)
        data["orientation"] = orientation_data(ball.initial_orientation)
        return data

    def files_of_ball(ball: Ball) -> dict[str, Any]:
        result: dict[str, Any] = {}
        with tempfile.TemporaryDirectory() as tmp:
            for fmt in ("json", "msgpack"):
                path = Path(tmp) / f"x.{fmt}"
                conversion.unstructure_to(ball, path)
                raw = path.read_bytes()
                result[fmt] = raw.hex() if fmt == "msgpack" else raw.decode("utf-8").replace("\r\n", "\n")
        return result

    table(out, "ball_files", "conversion.unstructure_to(ball, path)",
          [(d, lambda d=d: run(d)) for d in descriptions],
          "np.random.seed(seed); Ball.create(id, xy, ballset, **params); optional state; histories by add; "
          "json text and msgpack hex of the file; `orientation` is the drawn initial orientation")

    def null_files(oid: str | None) -> dict[str, Any]:
        obj = NullObject() if oid is None else NullObject(oid)
        result: dict[str, Any] = {"id": obj.id, "copy_id": obj.copy().id}
        with tempfile.TemporaryDirectory() as tmp:
            for fmt in ("json", "msgpack", "yaml"):
                path = Path(tmp) / f"x.{fmt}"
                conversion.unstructure_to(obj, path)
                raw = path.read_bytes()
                result[fmt] = raw.hex() if fmt == "msgpack" else raw.decode("utf-8").replace("\r\n", "\n")
        result["structured_empty"] = conversion[SerializeFormat.JSON].structure({}, NullObject).id
        return result

    table(out, "null_object", "NullObject",
          [({"id": oid}, lambda oid=oid: null_files(oid)) for oid in (None, "dummy", "x", "")],
          "NullObject() has id 'dummy'; its files; structuring {} gives the default")


# --------------------------------------------------------------------------------------
# BallSet
# --------------------------------------------------------------------------------------


def gen_ballset(out: Path) -> None:
    sets = ballsets
    names = list(sets)
    assert names == sorted(names), names
    for ballset in sets.values():
        assert ballset.ids == sorted(ballset.ids), (ballset.name, ballset.ids)

    cases = []
    for name, ballset in sets.items():
        queries = list(ballset.ids) + list(ballset._conversion_dict) + ["zzz", "", "Red", "red_16", "shadow", "it's", "a\"b"]
        for q in queries:
            cases.append(({"ballset": name, "id": q}, lambda ballset=ballset, q=q: {
                "model_id": ballset._ensure_valid(q),
                "ball_path": ballset.ball_path(q).name,
            }))
        cases.append(({"ballset": name, "id": None}, lambda ballset=ballset: {"ids": ballset.ids, "conversion": ballset._conversion_dict}))
    table(out, "ballset", "BallSet._ensure_valid / ball_path / ids", cases,
          "per ballset: ids (sorted on this platform), conversion map, and every query id; the message of a "
          "bad id lists the ids with Python's repr")

    # constructors and lookups
    def get(name):
        return get_ballset(name).name

    lookups = [({"call": "get_ballset", "name": n}, lambda n=n: get(n)) for n in [*names, "zzz", "", "Billiard", "billiard "]]
    lookups.append(({"call": "get_ballset_names"}, lambda: get_ballset_names()))
    for n in ("billiard", "nope", "", "billiard/"):
        lookups.append(({"call": "BallSet", "name": n}, lambda n=n: BallSet(n).name))
    table(out, "ballset_lookup", "get_ballset / get_ballset_names / BallSet(name)", lookups,
          "unknown names: AssertionError (get_ballset) with the sorted name list, ValueError (BallSet)")


# --------------------------------------------------------------------------------------


def generate(out: Path) -> None:
    gen_orientation_random(out)
    gen_ball_draws(out)
    gen_ball_params(out)
    gen_history(out)
    gen_ball_files(out)
    gen_ballset(out)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
