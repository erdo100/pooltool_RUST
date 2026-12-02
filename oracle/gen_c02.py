"""Reference data of work package C02 -> fixtures/c02/.

numpy, scipy and ``random`` routines that pooltool relies on and that the Rust port replaces
(``compat::numpy``, ``compat::scipy``, ``compat::py_random``):

    .\\oracle\\run.ps1 oracle\\gen_c02.py                 -> fixtures/c02/
    .\\oracle\\run.ps1 oracle\\gen_c02.py --out some\\dir  -> some\\dir/c02/

The module also exposes ``generate(out)`` like every generator of ``gen_all.py``.

Files (all case tables, ``fixtures/README.md`` "Table layout of the unit files"):

* ``numpy_isclose``, ``numpy_allclose``, ``numpy_arange``, ``numpy_linspace``, ``numpy_searchsorted``,
  ``numpy_diff``, ``numpy_argmax``, ``numpy_array_equal``, ``numpy_all_any``, ``numpy_det2``
* ``scipy_toms748``: ``scipy.optimize.toms748`` on named functions (the registry ``TOMS_FUNCTIONS``
  below is mirrored by ``crates/pooltool/tests/c02.rs``) and on the two Stronge slip functions of
  ``pooltool/physics/resolve/stronge_compliant.py``; the output carries the iteration counts
* ``py_random``: CPython ``random`` (``seed(int)``, ``random``, ``getrandbits``, ``randrange``, ``choice``)

Seeds and integers beyond 2**53 are written as decimal strings.
"""

from __future__ import annotations

import argparse
import math
import random
import sys
from pathlib import Path
from typing import Any, Callable

import common as c  # noqa: F401  (isolation check first)
import numpy as np
import scipy.optimize as spo

SUB = "c02"
NAN = float("nan")
INF = float("inf")
EPS = float(np.finfo(float).eps)


def table(out: Path, name: str, fn: str, cases, call, note: str = "") -> list:
    """``call`` takes the keyword arguments of one case."""
    return c.case_table(out, SUB, name, fn, cases, lambda inp: call(**inp), note)


def specials() -> list[float]:
    return [
        0.0, -0.0, 1.0, -1.0, 0.5, 2.0, 1e-8, -1e-8, 1e-5, 1e300, -1e300, 5e-324, -5e-324,
        2.2250738585072014e-308, 1.7976931348623157e308, INF, -INF, NAN, 3.0, 1.0 + EPS,
        1.0 - EPS / 2, 0.1, 0.3, 1e-9, 1e9,
    ]


def ints_or_str(x: int) -> Any:
    return x if abs(x) < 2**53 else str(x)


# --------------------------------------------------------------------------------------
# numpy
# --------------------------------------------------------------------------------------


def gen_isclose(out: Path) -> None:
    rng = c.rng_for("c02.isclose")
    cases = []
    tols = [(1e-5, 1e-8), (0.0, 0.0), (0.0, 1e-8), (1e-5, 0.0), (1e-10, 1e-10), (0.0, 32 * EPS),
            (EPS, 0.0), (1e-3, 1e-9), (4 * EPS, 2e-12), (1e-5, 1e-8)]
    sp = specials()
    for x in sp:
        for y in sp:
            cases.append({"a": x, "b": y, "rtol": 1e-5, "atol": 1e-8, "equal_nan": False})
    for x in sp[:12]:
        for y in sp[14:]:
            cases.append({"a": x, "b": y, "rtol": 1e-5, "atol": 1e-8, "equal_nan": True})
    for _ in range(1500):
        rtol, atol = tols[int(rng.integers(0, len(tols)))]
        y = float(rng.normal() * c.mixed_scale(rng, 1e-12, 1e6))
        bound = atol + rtol * abs(y)
        k = float(rng.choice([0.0, 0.5, 1.0 - 1e-12, 1.0, 1.0 + 1e-12, 1.5, 3.0]))
        x = y + math.copysign(1.0, float(rng.normal())) * bound * k
        if int(rng.integers(0, 4)) == 0:
            x = float(np.nextafter(x, INF if rng.integers(0, 2) else -INF))
        cases.append({"a": x, "b": y, "rtol": rtol, "atol": atol, "equal_nan": bool(rng.integers(0, 2))})
    cases += [
        {"a": 0.0, "b": 0.0, "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": 1e-8, "b": 0.0, "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": 1.0000099, "b": 1.0, "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": 1.0, "b": 1.0000099, "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": 1.0, "b": 2.0, "rtol": INF, "atol": 0.0, "equal_nan": False},
        {"a": 1.0, "b": 2.0, "rtol": 0.0, "atol": INF, "equal_nan": False},
        {"a": 1.0, "b": 2.0, "rtol": NAN, "atol": 0.0, "equal_nan": False},
    ]
    table(out, "numpy_isclose", "numpy.isclose (scalars)", cases,
          lambda a, b, rtol, atol, equal_nan: bool(np.isclose(a, b, rtol=rtol, atol=atol, equal_nan=equal_nan)),
          "float scalars; rtol/atol/equal_nan always recorded; the library default is rtol 1e-5, atol 1e-8")


def gen_allclose(out: Path) -> None:
    rng = c.rng_for("c02.allclose")
    cases = []
    for _ in range(400):
        n = int(rng.integers(1, 7))
        a = (rng.normal(size=n) * c.mixed_scale(rng, 1e-6, 1e3)).tolist()
        mode = int(rng.integers(0, 6))
        if mode == 0:
            b = list(a)
        elif mode == 1:
            b = [v * (1 + 1e-6 * float(rng.normal())) for v in a]
        elif mode == 2:
            b = [v + 1e-9 * float(rng.normal()) for v in a]
        elif mode == 3:
            b = [a[0]]  # broadcast of one element
            a = a
        elif mode == 4:
            b = (rng.normal(size=int(rng.integers(1, 7))) * 3).tolist()  # maybe a shape error
        else:
            b = [v * (1 + 1e-11 * float(rng.normal())) for v in a]
        rtol, atol = [(1e-5, 1e-8), (1e-10, 1e-8), (1e-10, 0.0), (0.0, 1e-8)][int(rng.integers(0, 4))]
        cases.append({"a": a, "b": b, "rtol": rtol, "atol": atol, "equal_nan": bool(rng.integers(0, 2))})
    cases += [
        {"a": [1.0, NAN], "b": [1.0, NAN], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [1.0, NAN], "b": [1.0, NAN], "rtol": 1e-5, "atol": 1e-8, "equal_nan": True},
        {"a": [INF, 1.0], "b": [INF, 1.0], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [INF, 1.0], "b": [-INF, 1.0], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [], "b": [], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [1.0, 2.0], "b": [1.0, 2.0, 3.0], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [1.0, 2.0, 3.0], "b": [1.0, 2.0], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [1.0, 2.0], "b": [1.0], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
        {"a": [1.0], "b": [1.0, 1.0, 1.0], "rtol": 1e-5, "atol": 1e-8, "equal_nan": False},
    ]
    table(out, "numpy_allclose", "numpy.allclose (1-d arrays)", cases,
          lambda a, b, rtol, atol, equal_nan: bool(
              np.allclose(np.array(a, dtype=float), np.array(b, dtype=float), rtol=rtol, atol=atol,
                          equal_nan=equal_nan)),
          "1-d float arrays; a length-1 operand broadcasts, other length mismatches raise ValueError")


def gen_arange(out: Path) -> None:
    rng = c.rng_for("c02.arange")
    cases = []
    vals = [0.0, -0.0, 1.0, -1.0, 5.0, 1e-320, -1e-320, 0.1, 0.3, 2.5, 1e-300, INF, -INF, NAN, 1e308]
    for a in vals:
        for b in vals:
            for s in vals:
                # lengths stay small: skip combinations that would allocate gigabytes
                try:
                    n = (b - a) / s if s != 0 else 0.0
                except Exception:  # noqa: BLE001
                    n = 0.0
                if not math.isfinite(n) or abs(n) < 12:
                    cases.append({"start": a, "stop": b, "step": s})
    for _ in range(500):
        step = float(rng.choice([0.1, 0.01, 0.05, 1 / 3, 0.003, 1.0, 0.7, 2.5e-3, 0.3, 1e-4, 7.7]))
        step *= float(rng.choice([1.0, -1.0], p=[0.85, 0.15]))
        start = float(rng.uniform(-5, 5)) if rng.integers(0, 3) else float(rng.integers(-3, 4))
        n = int(rng.integers(0, 120))
        stop = start + step * (n + float(rng.choice([0.0, 0.5, 0.999999, 1.0, 1.0000001, -0.3, 0.25])))
        cases.append({"start": start, "stop": stop, "step": step})
    # the three call sites of pooltool/ruleset/utils.py (np.arange(y_spot, l - R, step) and the way down)
    for l, R, step, y_spot in [(1.9812, 0.028575, 0.028575 * 2 / 10, 0.4953), (2.54, 0.0285, 0.004, 1.27),
                               (3.5, 0.03, 0.01, 0.875)]:
        cases.append({"start": y_spot, "stop": l - R, "step": step})
        cases.append({"start": y_spot, "stop": R, "step": -step})
    table(out, "numpy_arange", "numpy.arange (three float arguments)", cases,
          lambda start, stop, step: np.arange(start, stop, step),
          "start + i*delta with delta = (start + step) - start (CONTRACT 5.3); errors are ValueError "
          "(length not computable or too large) and ZeroDivisionError (step 0)")


def gen_linspace(out: Path) -> None:
    rng = c.rng_for("c02.linspace")
    cases = []
    for _ in range(700):
        start = float(rng.normal() * c.mixed_scale(rng, 1e-6, 1e3))
        stop = float(rng.normal() * c.mixed_scale(rng, 1e-6, 1e3))
        if rng.integers(0, 5) == 0:
            stop = start
        cases.append({"start": start, "stop": stop, "num": int(rng.integers(0, 60)),
                      "endpoint": bool(rng.integers(0, 2))})
    # call sites: np.linspace(start, stop, N) of BallRender and Table render (angles)
    for start, stop, num in [(0.0, 1.0, 50), (0.1, 89.9, 30), (0.0, 2 * math.pi, 30), (math.pi / 4, 3 * math.pi / 4, 12),
                             (0.9, 1.1, 7)]:
        for endpoint in (True, False):
            cases.append({"start": start, "stop": stop, "num": num, "endpoint": endpoint})
    for start, stop in [(0.0, 5e-324), (0.0, 1e-320), (-1e-320, 1e-320), (0.0, INF), (-INF, INF), (NAN, 1.0), (1.0, NAN),
                        (0.0, 1e308), (-1e308, 1e308)]:
        for num in (0, 1, 2, 3, 7):
            cases.append({"start": start, "stop": stop, "num": num, "endpoint": True})
            cases.append({"start": start, "stop": stop, "num": num, "endpoint": False})
    cases += [{"start": 0.0, "stop": 1.0, "num": -1, "endpoint": True}, {"start": 0.0, "stop": 1.0, "num": -5, "endpoint": False}]
    table(out, "numpy_linspace", "numpy.linspace (scalar start and stop)", cases,
          lambda start, stop, num, endpoint: np.linspace(start, stop, num, endpoint=endpoint),
          "float64; negative num raises ValueError")


def gen_searchsorted(out: Path) -> None:
    rng = c.rng_for("c02.searchsorted")
    cases = []
    for _ in range(900):
        n = int(rng.integers(0, 30))
        a = sorted(float(v) for v in np.round(rng.uniform(0, 10, size=n), int(rng.integers(0, 3))))
        if rng.integers(0, 6) == 0:
            a = sorted(a + [INF])
        if rng.integers(0, 8) == 0:
            a = a + [NAN] * int(rng.integers(1, 3))  # numpy sorts NaN last
        m = int(rng.integers(1, 8))
        v = [float(x) for x in rng.choice(a + [-1.0, 11.0, 5.0, NAN, INF, -INF, 0.0], size=m)] if a else [1.0] * m
        if rng.integers(0, 3) == 0:
            v = sorted(v, key=lambda x: (x != x, x))
        cases.append({"a": a, "v": v, "side": str(rng.choice(["left", "right"]))})
    # unsorted input: numpy's binary search with the key-reuse shortcut gives a defined (if meaningless) answer
    for _ in range(400):
        n = int(rng.integers(1, 20))
        a = [float(x) for x in rng.integers(0, 6, size=n)]
        v = [float(x) for x in rng.integers(-1, 8, size=int(rng.integers(1, 8)))]
        cases.append({"a": a, "v": v, "side": str(rng.choice(["left", "right"]))})
    cases += [{"a": [], "v": [1.0, 2.0], "side": "left"}, {"a": [], "v": [1.0], "side": "right"},
              {"a": [1.0, 2.0, 2.0, 2.0, 3.0], "v": [2.0], "side": "left"},
              {"a": [1.0, 2.0, 2.0, 2.0, 3.0], "v": [2.0], "side": "right"},
              {"a": [0.0, 1.0, 2.0], "v": [-0.0, 0.0], "side": "left"},
              {"a": [0.0, 1.0, 2.0], "v": [-0.0, 0.0], "side": "right"}]
    table(out, "numpy_searchsorted", "numpy.searchsorted (1-d float arrays, v an array of keys)", cases,
          lambda a, v, side: np.searchsorted(np.array(a, dtype=float), np.array(v, dtype=float), side=side),
          "also unsorted `a` (the answer depends on numpy's algorithm: the previous key narrows the next search)")


def gen_diff(out: Path) -> None:
    rng = c.rng_for("c02.diff")
    cases = []
    for _ in range(500):
        n = int(rng.integers(0, 12))
        a = (rng.normal(size=n) * c.mixed_scale(rng, 1e-6, 1e6)).tolist()
        cases.append({"a": a, "n": int(rng.choice([1, 1, 1, 2, 3, 0]))})
    cases += [{"a": [1.0, INF, INF, 2.0], "n": 1}, {"a": [NAN, 1.0, 2.0], "n": 1}, {"a": [-0.0, 0.0, -0.0], "n": 1},
              {"a": [1.0, 2.0], "n": -1}, {"a": [], "n": 1}, {"a": [3.0], "n": 1}, {"a": [3.0], "n": 2},
              {"a": [0.0, 1e-17, 0.1, 0.3, 0.7], "n": 1}]
    table(out, "numpy_diff", "numpy.diff (1-d float arrays)", cases,
          lambda a, n: np.diff(np.array(a, dtype=float), n=n),
          "negative n raises ValueError; the call sites use n = 1")


def gen_argmax(out: Path) -> None:
    rng = c.rng_for("c02.argmax")
    cases = []
    for _ in range(500):
        n = int(rng.integers(1, 15))
        a = [float(v) for v in rng.integers(-3, 4, size=n)]
        if rng.integers(0, 6) == 0:
            a[int(rng.integers(0, n))] = NAN
        if rng.integers(0, 8) == 0:
            a[int(rng.integers(0, n))] = INF
        cases.append({"a": a})
    for _ in range(200):  # boolean arrays like `ss == const.off_table`
        n = int(rng.integers(1, 20))
        cases.append({"a": [bool(v) for v in rng.integers(0, 2, size=n)]})
    cases += [{"a": []}, {"a": [NAN, 1.0]}, {"a": [1.0, NAN, NAN]}, {"a": [-0.0, 0.0]}, {"a": [0.0, -0.0]},
              {"a": [-INF]}, {"a": [False, False, False]}, {"a": [True]}]
    table(out, "numpy_argmax", "numpy.argmax (1-d float or bool arrays)", cases,
          lambda a: int(np.argmax(np.array(a, dtype=bool if a and isinstance(a[0], bool) else float))),
          "an empty array raises ValueError; the first NaN wins; bool arrays give the first True (0 if none)")


def gen_array_equal(out: Path) -> None:
    rng = c.rng_for("c02.array_equal")
    cases = []
    for _ in range(600):
        shape = [(0,), (1,), (3,), (5,), (2, 3), (3, 3), (2, 2, 3)][int(rng.integers(0, 7))]
        a = rng.integers(0, 3, size=shape).astype(float)
        if a.size and rng.integers(0, 3) == 0:
            a.flat[int(rng.integers(0, a.size))] = NAN
        b = a.copy()
        mode = int(rng.integers(0, 5))
        if mode == 1 and b.size:
            b.flat[int(rng.integers(0, b.size))] += 1.0
        elif mode == 2 and b.size:
            b.flat[int(rng.integers(0, b.size))] = NAN
        elif mode == 3:
            b = np.zeros([s + (1 if i == 0 else 0) for i, s in enumerate(shape)])
        elif mode == 4 and b.size:
            b.flat[0] = -0.0 if b.flat[0] == 0 else b.flat[0]
        cases.append({"a": a.tolist(), "b": b.tolist(), "equal_nan": bool(rng.integers(0, 2))})
    cases += [{"a": [], "b": [], "equal_nan": False}, {"a": [[]], "b": [[]], "equal_nan": True},
              {"a": [], "b": [[]], "equal_nan": False}, {"a": [0.0], "b": [-0.0], "equal_nan": False},
              {"a": [INF], "b": [INF], "equal_nan": False}, {"a": [NAN], "b": [NAN], "equal_nan": False},
              {"a": [NAN], "b": [NAN], "equal_nan": True}, {"a": [1.0, NAN], "b": [NAN, 1.0], "equal_nan": True}]
    table(out, "numpy_array_equal", "numpy.array_equal (float arrays of any rank)", cases,
          lambda a, b, equal_nan: bool(np.array_equal(np.array(a, dtype=float), np.array(b, dtype=float),
                                                      equal_nan=equal_nan)),
          "shapes must match; with equal_nan NaN equals NaN")


def gen_all_any(out: Path) -> None:
    cases = [{"a": a} for a in ([], [True], [False], [True, True], [True, False], [False, False])]
    rows = table(out, "numpy_all_any", "numpy.all / numpy.any (1-d bool arrays)", cases,
                 lambda a: [bool(np.all(np.array(a, dtype=bool))), bool(np.any(np.array(a, dtype=bool)))],
                 "out = [all, any]")
    assert rows[0]["out"] == [True, False]


def gen_det2(out: Path) -> None:
    rng = c.rng_for("c02.det2")
    cases = []
    sp = [0.0, -0.0, 1.0, -1.0, 2.0, 1e-300, 1e300, NAN, INF, -INF, 0.5, 3.0]
    for a in sp:
        for b in sp[:8]:
            for cc in sp[:8]:
                for d in sp[:8]:
                    if (a + b + cc + d) % 3 == 0 or (a, b, cc, d) == (1.0, 1.0, 1.0, 1.0):
                        cases.append({"m": [[a, b], [cc, d]]})
    for _ in range(2000):
        scale = c.mixed_scale(rng, 1e-6, 1e3)
        m = (rng.normal(size=(2, 2)) * scale).tolist()
        cases.append({"m": m})
    for _ in range(2000):  # unit vectors, like angle_between_vectors on directions
        t1, t2 = rng.uniform(0, 2 * math.pi, size=2)
        cases.append({"m": [[math.cos(t1), math.sin(t1)], [math.cos(t2), math.sin(t2)]]})
    for _ in range(1000):  # |c| > |a| and |c| < |a| both, ill-conditioned
        a = float(rng.normal())
        cc = a * float(rng.choice([0.999999, 1.000001, 1.0, -1.0, 3.0, 1e-3, -1e3]))
        b = float(rng.normal())
        d = b * float(rng.choice([0.999999, 1.000001, 1.0, -1.0, 3.0])) + float(rng.normal()) * 1e-12
        cases.append({"m": [[a, b], [cc, d]]})
    table(out, "numpy_det2", "numpy.linalg.det of a 2x2 matrix [[a, b], [c, d]]", cases,
          lambda m: np.linalg.det(np.array(m, dtype=float)),
          "LAPACK getrf, then sign * exp(sum(log|u_ii|)) as numpy's umath_linalg does; CONTRACT 5.6 lists "
          "the tolerance exception on other platforms")


# --------------------------------------------------------------------------------------
# scipy.optimize.toms748
# --------------------------------------------------------------------------------------

_ECONVERGED = 0


def _nan_if_right(x: float) -> float:
    return NAN if x > 0.5 else x - 1.0


def _recip(x: float) -> float:
    return 1.0 / x - 1.0


# name -> (python function f(x, p), parameters). The Rust test mirrors the formulas, same names, same
# operation order (crates/pooltool/tests/c02.rs, fn toms_function).
TOMS_FUNCTIONS: dict[str, Callable[..., float]] = {
    "cubic": lambda x, p: x * x * x - 1.0,
    "cubic_2x_5": lambda x, p: x * x * x - 2.0 * x - 5.0,
    "cos_minus_x": lambda x, p: math.cos(x) - x,
    "exp_minus_p": lambda x, p: math.exp(x) - p[0],
    "log_minus_1": lambda x, p: math.log(x) - 1.0,
    "sin": lambda x, p: math.sin(x),
    "steep_exp": lambda x, p: math.exp(p[0] * x) - p[1],
    "ninth_power": lambda x, p: (x - 1.0) * (x - 1.0) * (x - 1.0) * (x - 1.0) * (x - 1.0) * (x - 1.0) * (x - 1.0)
    * (x - 1.0) * (x - 1.0),
    "gauss_x": lambda x, p: x * math.exp(-x * x),
    "step": lambda x, p: -1.0 if x < p[0] else 1.0,
    "recip_minus_2": lambda x, p: 1.0 / x - 2.0,
    "linear_shift": lambda x, p: x - p[0],
    "x_times_x_minus_1": lambda x, p: x * (x - 1.0),
    "quadratic_roots": lambda x, p: (x - 1.0) * (x - 2.0),
    "three_minus_x2": lambda x, p: 3.0 - x * x,
    "scaled_line": lambda x, p: p[0] * (x - p[1]),
    "fifth_minus_p": lambda x, p: x * x * x * x * x - p[0],
    "wiggle": lambda x, p: math.sin(10.0 * x) + 0.1 * x - p[0],
    "no_sign_change": lambda x, p: x * x + 1.0,
    "nan_right": lambda x, p: _nan_if_right(x),
    "inf_at_zero": lambda x, p: (1.0 / x if x != 0.0 else INF) - 1.0,
    "zero_division": lambda x, p: _recip(x),
    "atan_like": lambda x, p: x / (1.0 + x * x) - p[0],
    "tanh_like": lambda x, p: (math.exp(x) - math.exp(-x)) / (math.exp(x) + math.exp(-x)) - p[0],
    "flat_then_steep": lambda x, p: (x - p[0]) * (x - p[0]) * (x - p[0]) + 1e-3 * (x - p[0]),
}

# (function, params, a, b, options)
_TOMS_BASE: list[tuple[str, list[float], float, float, dict]] = [
    ("cubic", [], 0.0, 2.0, {}),
    ("cubic", [], 0.0, 2.0, {"k": 2}),
    ("cubic", [], 0.0, 2.0, {"k": 3}),
    ("cubic", [], -3.0, 5.0, {"k": 1}),
    ("cubic_2x_5", [], 2.0, 3.0, {}),
    ("cubic_2x_5", [], 2.0, 3.0, {"k": 2}),
    ("cos_minus_x", [], 0.0, 1.0, {}),
    ("cos_minus_x", [], 0.0, 1.0, {"xtol": 5e-324}),
    ("cos_minus_x", [], -5.0, 5.0, {"xtol": 1e-14}),
    ("exp_minus_p", [3.0], 0.0, 5.0, {}),
    ("exp_minus_p", [3.0], -10.0, 50.0, {"k": 2}),
    ("log_minus_1", [], 1.0, 10.0, {}),
    ("log_minus_1", [], 1.0, 1e6, {"k": 2}),
    ("sin", [], 3.0, 4.0, {}),
    ("sin", [], 3.0, 4.0, {"xtol": 5e-324}),
    ("steep_exp", [100.0, 1e5], 0.0, 1.0, {}),
    ("steep_exp", [100.0, 1e5], 0.0, 1.0, {"k": 2}),
    ("steep_exp", [700.0, 1e300], 0.0, 1.0, {}),
    ("ninth_power", [], 0.0, 3.0, {}),
    ("ninth_power", [], 0.0, 3.0, {"k": 2}),
    ("ninth_power", [], 0.0, 3.0, {"maxiter": 4}),
    ("ninth_power", [], 0.0, 3.0, {"maxiter": 4, "disp": False}),
    ("gauss_x", [], -1.0, 2.0, {}),
    ("gauss_x", [], -1.0, 2.0, {"xtol": 5e-324}),
    ("gauss_x", [], -1.0, 2.0, {"xtol": 1e-300, "k": 2}),
    ("step", [0.3], 0.0, 1.0, {}),
    ("step", [0.3], 0.0, 1.0, {"k": 2}),
    ("step", [1e-5], 0.0, 1.0, {"xtol": 1e-12}),
    ("recip_minus_2", [], 0.1, 5.0, {}),
    ("recip_minus_2", [], 0.1, 5.0, {"k": 2}),
    ("linear_shift", [1e-10], 0.0, 1.0, {}),
    ("linear_shift", [0.5], 0.0, 1.0, {}),
    ("linear_shift", [0.0], -1.0, 1.0, {}),
    ("linear_shift", [1e-300], -1.0, 1.0, {}),
    ("x_times_x_minus_1", [], 0.0, 2.0, {}),
    ("quadratic_roots", [], 0.5, 2.0, {}),
    ("quadratic_roots", [], 1.5, 3.0, {}),
    ("three_minus_x2", [], 0.0, 5.0, {}),
    ("three_minus_x2", [], 0.0, 5.0, {"k": 2}),
    ("scaled_line", [1e6, 123456.789], 0.0, 1e7, {}),
    ("scaled_line", [1e-6, 0.4], 0.0, 1.0, {}),
    ("fifth_minus_p", [1e-3], 0.0, 1.0, {}),
    ("fifth_minus_p", [1e-3], 0.0, 1.0, {"k": 2}),
    ("fifth_minus_p", [1e-30], 0.0, 1.0, {}),
    ("wiggle", [0.0], 0.1, 0.5, {}),
    ("wiggle", [0.2], 0.0, 1.0, {}),
    ("wiggle", [0.2], 0.0, 1.0, {"k": 2}),
    ("atan_like", [0.4], 0.0, 1.0, {}),
    ("atan_like", [0.25], 0.0, 1.0, {"k": 2}),
    ("tanh_like", [0.5], 0.0, 5.0, {}),
    ("tanh_like", [0.9999], 0.0, 20.0, {}),
    ("flat_then_steep", [0.7], 0.0, 2.0, {}),
    ("flat_then_steep", [0.7], 0.0, 2.0, {"k": 2}),
    ("no_sign_change", [], 0.0, 2.0, {}),
    ("nan_right", [], 0.0, 1.0, {}),
    ("inf_at_zero", [], 0.0, 2.0, {}),
    ("zero_division", [], 0.0, 2.0, {}),
    ("cubic", [], 0.0, 2.0, {"maxiter": 1}),
    ("cubic", [], 0.0, 2.0, {"maxiter": 2, "disp": False}),
    # invalid arguments
    ("cubic", [], 2.0, 0.0, {}),
    ("cubic", [], 1.0, 1.0, {}),
    ("cubic", [], -INF, 2.0, {}),
    ("cubic", [], 0.0, INF, {}),
    ("cubic", [], NAN, 2.0, {}),
    ("cubic", [], 0.0, 2.0, {"xtol": 0.0}),
    ("cubic", [], 0.0, 2.0, {"xtol": -1.0}),
    ("cubic", [], 0.0, 2.0, {"rtol": 1e-16}),
    ("cubic", [], 0.0, 2.0, {"rtol": 2.5 * EPS}),
    ("cubic", [], 0.0, 2.0, {"maxiter": 0}),
    ("cubic", [], 0.0, 2.0, {"k": 0}),
    ("cubic", [], 0.0, 2.0, {"k": -3}),
    ("cubic", [], 0.0, 2.0, {"xtol": 1e-3, "rtol": 1e-3}),
    ("cubic", [], 0.0, 2.0, {"xtol": 1e-6, "rtol": 1e-6, "k": 2}),
]

_STRONGE_N = 32


def _toms_options(opts: dict) -> dict:
    d = {"k": 1, "xtol": 2e-12, "rtol": 4 * EPS, "maxiter": 100, "disp": True}
    d.update(opts)
    return d


def _run_toms(f, a, b, o) -> dict:
    root, res = spo.toms748(f, a, b, k=o["k"], xtol=o["xtol"], rtol=o["rtol"], maxiter=o["maxiter"],
                            full_output=True, disp=o["disp"])
    flag = {"converged": 0, "convergence error": -2}[res.flag]
    return {"root": float(root), "function_calls": int(res.function_calls), "iterations": int(res.iterations),
            "flag": flag}


def _stronge_cases(fixtures: Path) -> list[dict]:
    import json

    def load(name: str) -> list[dict]:
        text = (fixtures / "unit" / "resolve" / name).read_text(encoding="utf-8")
        return json.loads(text)["cases"]

    cases: list[dict] = []
    # take every case of the stronge tables, but keep the file small: the first N non-trivial inputs of each
    for case in load("stronge__slip_time_for_initial_stick.json")[:_STRONGE_N * 2]:
        i = case["in"]
        cases.append({"function": "stronge_slip_time_for_initial_stick", "params": [
            i["v_t_0_by_v_n_0"], i["omega_t"], i["omega_n"], i["mu"], i["e_n"], i["eta_squared"]],
            "a": i["t_c"], "b": i["t_f"], **_toms_options({})})
    for case in load("stronge__slip_time_for_stick.json")[:_STRONGE_N * 2]:
        i = case["in"]
        cases.append({"function": "stronge_slip_time_for_stick", "params": [
            i["v_t_0"], i["v_n_0"], i["omega_t"], i["omega_n"], i["mu"], i["e_n"], i["eta_squared"],
            i["t_stick"], i["u_t_stick"], i["v_t_stick"]], "a": i["t_c"], "b": i["t_f"], **_toms_options({})})
    return cases


def _stronge_f(name: str, p: list[float]) -> Callable[[float], float]:
    """The closures of slip_time_for_initial_stick and slip_time_for_stick, verbatim."""
    from pooltool.physics.resolve.stronge_compliant import phase_angle_restitution

    if name == "stronge_slip_time_for_initial_stick":
        v_t_0_by_v_n_0, omega_t, omega_n, mu, e_n, eta_squared = p

        def f(t):
            return abs(-v_t_0_by_v_n_0 * math.sin(omega_t * t)) - (
                mu * eta_squared * omega_t / omega_n * math.sin(phase_angle_restitution(t, omega_n, e_n)))

        return f
    v_t_0, v_n_0, omega_t, omega_n, mu, e_n, eta_squared, t_stick, u_t_stick, v_t_stick = p

    def g(t):
        return abs(
            omega_n / (mu * v_n_0)
            * (u_t_stick * math.cos(omega_t * (t - t_stick)) - v_t_stick / omega_t * math.sin(omega_t * (t - t_stick)))
        ) - eta_squared * math.sin(phase_angle_restitution(t, omega_n, e_n))

    return g


def gen_toms748(out: Path) -> None:
    cases: list[dict] = []
    for name, params, a, b, opts in _TOMS_BASE:
        cases.append({"function": name, "params": params, "a": a, "b": b, **_toms_options(opts)})
    # the stronge tables are read from the committed fixtures (written by gen_unit_resolve.py)
    cases += _stronge_cases(c.FIXTURES_DIR)

    def call(function, params, a, b, k, xtol, rtol, maxiter, disp):
        if function.startswith("stronge_"):
            f = _stronge_f(function, params)
        else:
            py = TOMS_FUNCTIONS[function]
            f = lambda x: py(x, params)  # noqa: E731
        return _run_toms(f, a, b, {"k": k, "xtol": xtol, "rtol": rtol, "maxiter": maxiter, "disp": disp})

    rows = table(out, "scipy_toms748", "scipy.optimize.toms748 (full_output=True)", cases, call,
                 "out = {root, function_calls, iterations, flag} (flag 0 converged, -2 convergence error with "
                 "disp=False); named functions mirror TOMS_FUNCTIONS of oracle/gen_c02.py; the stronge_* cases "
                 "bracket [t_c, t_f] of the slip-time closures of stronge_compliant.py with the arguments of "
                 "unit/resolve/stronge__slip_time_*.json")
    # sanity: the generator exercises converged runs, errors of every kind, and a convergence failure
    n_ok = sum(1 for r in rows if "out" in r)
    assert n_ok > 40, n_ok
    kinds = {r.get("error") for r in rows}
    assert {"ValueError", "RuntimeError", "ZeroDivisionError"} <= kinds, kinds
    assert any(r.get("out", {}).get("flag") == -2 for r in rows)


# --------------------------------------------------------------------------------------
# CPython random
# --------------------------------------------------------------------------------------


def _run_ops(seed: int, ops: list[list]) -> list:
    r = random.Random()
    r.seed(seed)
    res: list = []
    for op in ops:
        kind = op[0]
        if kind == "random":
            res += [r.random() for _ in range(op[1])]
        elif kind == "getrandbits":
            res += [ints_or_str(r.getrandbits(op[1])) for _ in range(op[2])]
        elif kind == "randrange":
            res += [ints_or_str(r.randrange(op[1])) for _ in range(op[2])]
        elif kind == "choice":
            seq = op[1]
            res += [r.choice(seq) for _ in range(op[2])]
        else:
            raise ValueError(kind)
    return res


def gen_py_random(out: Path) -> None:
    seeds = [0, 1, 2, 7, 42, 123, 2**31 - 1, 2**32 - 1, 2**32, 2**32 + 1, 2**53, 2**63, 2**64 - 1, 2**64, 2**100 + 12345,
             -1, -42, -(2**40), -(2**70), 987654321987654321, 4294967296 * 4294967296 * 4294967296]
    cases = []
    for seed in seeds:
        sk = ints_or_str(seed)
        cases.append({"seed": sk, "ops": [["random", 12]]})
        cases.append({"seed": sk, "ops": [["getrandbits", 32, 6], ["getrandbits", 1, 6], ["getrandbits", 31, 4],
                                          ["getrandbits", 53, 4], ["getrandbits", 33, 3], ["getrandbits", 64, 3]]})
        cases.append({"seed": sk, "ops": [["getrandbits", 65, 2], ["getrandbits", 100, 2], ["getrandbits", 0, 2],
                                          ["getrandbits", 128, 1]]})
        cases.append({"seed": sk, "ops": [["randrange", n, 3] for n in (1, 2, 3, 4, 5, 7, 8, 9, 10, 15, 16, 17, 100,
                                                                         1024, 1025, 2**32, 2**32 + 1, 2**40, 2**63 - 1)]})
        for n_items in range(2, 16):
            seq = [f"ball_{i}" for i in range(n_items)]
            cases.append({"seed": sk, "ops": [["choice", seq, 5]]})
        # a mix: the stream must stay aligned for later draws (CONTRACT 5.5)
        cases.append({"seed": sk, "ops": [["random", 3], ["choice", [f"x{i}" for i in range(15)], 4], ["getrandbits", 7, 3],
                                          ["random", 2], ["randrange", 6, 4], ["choice", ["a", "b"], 3], ["random", 1]]})
    # the real call pattern of generate_layout: seed, then one draw per remaining ball, shrinking list
    for seed in (0, 1, 2, 3, 4, 5, 6, 7, 42):
        cases.append({"seed": seed, "ops": [["choice", [f"b{i}" for i in range(n)], 1] for n in range(15, 0, -1)]})

    def call(seed, ops):
        return _run_ops(int(seed), ops)

    # seeds arrive as ints or decimal strings; normalise before the call and record the input as written
    rows = []
    for case in cases:
        res = c.record(call, case["seed"], case["ops"])
        rows.append({"in": case, **res})
    meta = {"function": "random.Random.seed / random / getrandbits / randrange / choice", "n_cases": len(rows),
            "n_errors": sum(1 for r in rows if "error" in r),
            "note": "seed: int, or a decimal string when beyond 2**53 (the sign is part of the string); ops run "
                    "in order on one generator; out is the concatenation of every draw (floats, ints, or decimal "
                    "strings beyond 2**53, chosen strings)"}
    c.write_table(out / SUB / "py_random.json", meta, rows)
    c.say(f"  {SUB}/py_random: {len(rows)} cases")

    # error cases: each one alone
    err_cases = [
        {"seed": 1, "ops": [["randrange", 0, 1]]},
        {"seed": 1, "ops": [["randrange", -3, 1]]},
        {"seed": 1, "ops": [["getrandbits", -1, 1]]},
        {"seed": 1, "ops": [["choice", [], 1]]},
    ]
    rows = []
    for case in err_cases:
        res = c.record(call, case["seed"], case["ops"])
        rows.append({"in": case, **res})
    assert [r.get("error") for r in rows] == ["ValueError", "ValueError", "ValueError", "IndexError"], rows
    c.write_table(out / SUB / "py_random_errors.json",
                  {"function": "random.Random.randrange / getrandbits / choice errors", "n_cases": len(rows),
                   "n_errors": len(rows), "note": "one failing draw per case"}, rows)


GENERATORS = [gen_isclose, gen_allclose, gen_arange, gen_linspace, gen_searchsorted, gen_diff, gen_argmax,
              gen_array_equal, gen_all_any, gen_det2, gen_toms748, gen_py_random]


def generate(out: Path) -> None:
    for gen in GENERATORS:
        gen(out)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out.resolve())
    c.say(f"c02 done -> {args.out}")


if __name__ == "__main__":
    sys.exit(main())
