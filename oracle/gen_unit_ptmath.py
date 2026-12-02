"""Unit tables for pooltool.ptmath (utils, roots) -> fixtures/unit/ptmath/."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any, Callable

import common as c  # noqa: F401  (isolation check first)
import numpy as np

import pooltool.ptmath as ptmath
from pooltool.ptmath.roots import quadratic, quartic
from pooltool.ptmath.roots import core as roots_core

SUB = "unit/ptmath"


def table(out: Path, name: str, fn: str, cases, call, note: str = "") -> None:
    c.case_table(out, SUB, name, fn, cases, call, note)


def vec3_list(rng: np.random.Generator, n_random: int) -> list[np.ndarray]:
    vs = c.special_vectors()
    for _ in range(n_random):
        scale = c.mixed_scale(rng, 1e-8, 1e3)
        v = rng.normal(size=3)
        v = v / np.linalg.norm(v) * scale
        vs.append(v)
    return vs


def pair_list(rng: np.random.Generator, n: int) -> list[tuple[np.ndarray, np.ndarray]]:
    sp = c.special_vectors()
    pairs: list[tuple[np.ndarray, np.ndarray]] = []
    # edge combinations
    for i in range(len(sp)):
        pairs.append((sp[i], sp[(i * 7 + 3) % len(sp)]))
        pairs.append((sp[i], sp[i]))
    for _ in range(n):
        kind = rng.integers(0, 6)
        a = rng.normal(size=3) * c.mixed_scale(rng, 1e-3, 1e2)
        if kind == 0:
            b = rng.normal(size=3) * c.mixed_scale(rng, 1e-3, 1e2)
        elif kind == 1:  # parallel
            b = a * rng.uniform(0.1, 5)
        elif kind == 2:  # antiparallel
            b = -a * rng.uniform(0.1, 5)
        elif kind == 3:  # orthogonal
            tmp = rng.normal(size=3)
            b = np.cross(a, tmp)
        elif kind == 4:  # nearly parallel
            b = a + rng.normal(size=3) * np.linalg.norm(a) * 10 ** rng.uniform(-14, -6)
        else:  # nearly antiparallel
            b = -a + rng.normal(size=3) * np.linalg.norm(a) * 10 ** rng.uniform(-14, -6)
        pairs.append((a, b))
    return pairs


def generate(out: Path) -> None:
    rng = c.rng_for("ptmath")
    A = np.asarray

    vecs = vec3_list(rng, 160)
    pairs = pair_list(rng, 140)

    # ---- norms
    for name, fn in (
        ("norm3d", ptmath.norm3d),
        ("squared_norm3d", ptmath.squared_norm3d),
    ):
        table(out, name, f"ptmath.{name}", [{"vec": v} for v in vecs],
              lambda i, fn=fn: fn(A(i["vec"])))
    v2 = [v[:2].copy() for v in vecs]
    for name, fn in (("norm2d", ptmath.norm2d), ("squared_norm2d", ptmath.squared_norm2d)):
        table(out, name, f"ptmath.{name}", [{"vec": v} for v in v2],
              lambda i, fn=fn: fn(A(i["vec"])))

    # ---- unit vectors
    table(out, "unit_vector", "ptmath.unit_vector",
          [{"vector": v, "handle_zero": hz} for v in vecs for hz in (False, True)],
          lambda i: ptmath.unit_vector(A(i["vector"]), i["handle_zero"]),
          note="3D only. Zero vector without handle_zero gives NaN (0/0).")
    cases = [{"vector": v, "handle_zero": hz} for v in vecs[:120] for hz in (False, True)]
    cases += [{"vector": v, "handle_zero": hz} for v in v2[:60] for hz in (False, True)]
    # 2D-batch (N, k) inputs
    for _ in range(10):
        m = rng.normal(size=(int(rng.integers(1, 6)), 3)) * c.mixed_scale(rng, 1e-3, 1e2)
        m[int(rng.integers(0, len(m)))] = 0.0
        cases.append({"vector": m, "handle_zero": bool(rng.integers(0, 2))})
    table(out, "unit_vector_slow", "ptmath.unit_vector_slow", cases,
          lambda i: ptmath.unit_vector_slow(A(i["vector"]), i["handle_zero"]),
          note="1D vectors of length 2 or 3, and (N,3) matrices (row-wise).")

    # ---- cross, angle, angle_between_vectors
    table(out, "cross", "ptmath.cross", [{"u": a, "v": b} for a, b in pairs],
          lambda i: ptmath.cross(A(i["u"]), A(i["v"])))
    table(out, "angle", "ptmath.angle",
          [{"v2": a, "v1": b} for a, b in pairs]
          + [{"v2": a, "v1": None} for a, _ in pairs[:80]],
          lambda i: (ptmath.angle(A(i["v2"])) if i["v1"] is None
                     else ptmath.angle(A(i["v2"]), A(i["v1"]))),
          note="v1=null means the default x axis argument. Result in [0, 2pi).")
    table(out, "angle_between_vectors", "ptmath.angle_between_vectors",
          [{"a": a, "b": b} for a, b in pairs],
          lambda i: ptmath.angle_between_vectors(A(i["a"]), A(i["b"])),
          note="np.acos of the normalized dot; may be NaN when |cos| rounds above 1.")

    # ---- rotations
    table(out, "rotation_from_vector_to_vector", "ptmath.rotation_from_vector_to_vector",
          [{"a": a, "b": b} for a, b in pairs],
          lambda i: ptmath.rotation_from_vector_to_vector(A(i["a"]), A(i["b"])),
          note="scipy Rotation; out = {matrix: 3x3, quat_xyzw: [x,y,z,w]}.")
    mat_cases = [{"a": a, "b": b} for a, b in pairs]
    table(out, "rotation_matrix_from_vector_to_vector",
          "ptmath.rotation_matrix_from_vector_to_vector", mat_cases,
          lambda i: ptmath.rotation_matrix_from_vector_to_vector(A(i["a"]), A(i["b"])))

    mats = []
    for a, b in pairs:
        try:
            mats.append(ptmath.rotation_matrix_from_vector_to_vector(A(a), A(b)))
        except Exception:  # noqa: BLE001
            pass
    mats = [m for m in mats if np.all(np.isfinite(m))][:120]
    rv_cases = []
    for k, m in enumerate(mats):
        rv_cases.append({"m": m, "v": vecs[(k * 5) % len(vecs)]})
    rv_cases.append({"m": np.eye(3), "v": np.array([1.0, 2.0, 3.0])})
    table(out, "rotate_vector", "ptmath.rotate_vector", rv_cases,
          lambda i: ptmath.rotate_vector(A(i["m"]), A(i["v"])))
    rvs_cases = []
    for k, m in enumerate(mats[:60]):
        n = int(rng.integers(0, 6))
        rvs_cases.append({"m": m, "vectors": rng.normal(size=(n, 3)) * 3.0})
    table(out, "rotate_vectors", "ptmath.rotate_vectors", rvs_cases,
          lambda i: ptmath.rotate_vectors(A(i["m"]), A(i["vectors"])),
          note="vectors is an (N,3) array, N may be 0.")

    cr_cases = []
    for k in range(150):
        phi = float(rng.uniform(-8, 8)) if k % 3 else float(rng.choice([0.0, math.pi / 2, math.pi, -math.pi / 2, 2 * math.pi, math.pi / 4]))
        if k % 2:
            v = rng.normal(size=3) * c.mixed_scale(rng, 1e-3, 1e2)
        else:
            v = rng.normal(size=(3, int(rng.integers(1, 5)))) * 2.0
        cr_cases.append({"v": v, "phi": phi})
    table(out, "coordinate_rotation", "ptmath.coordinate_rotation", cr_cases,
          lambda i: ptmath.coordinate_rotation(A(i["v"]), i["phi"]),
          note="v is a 3-vector or a 3xN matrix (columns are vectors; rvw.T in pooltool).")

    # ---- decomposition, closest point
    dn_cases = []
    for a, b in pairs:
        n = b / np.linalg.norm(b) if np.linalg.norm(b) > 0 else b
        for flip in (False, True):
            dn_cases.append({"v": a, "n": n, "flip_tangent_direction": flip})
    table(out, "decompose_normal_tangent", "ptmath.decompose_normal_tangent", dn_cases,
          lambda i: ptmath.decompose_normal_tangent(A(i["v"]), A(i["n"]), i["flip_tangent_direction"]),
          note="n is a unit vector (or zero). out = [v_n, v_t, t].")
    pl_cases = []
    for k in range(150):
        p1 = rng.normal(size=3) * 2
        p2 = p1 + rng.normal(size=3) * c.mixed_scale(rng, 1e-3, 5)
        p0 = rng.normal(size=3) * 2
        pl_cases.append({"p1": p1, "p2": p2, "p0": p0})
    pl_cases.append({"p1": np.zeros(3), "p2": np.zeros(3), "p0": np.ones(3)})
    table(out, "point_on_line_closest_to_point", "ptmath.point_on_line_closest_to_point",
          pl_cases, lambda i: ptmath.point_on_line_closest_to_point(A(i["p1"]), A(i["p2"]), A(i["p0"])))

    # ---- 2D helpers
    table(out, "convert_2D_to_3D", "ptmath.convert_2D_to_3D",
          [{"array": v} for v in v2 + [rng.normal(size=2) for _ in range(40)]],
          lambda i: ptmath.convert_2D_to_3D(A(i["array"])))
    sp_cases = []
    for k in range(200):
        p = rng.uniform(-1, 1, size=(4, 2))
        if k % 5 == 0:
            p[3] = p[2]
        if k % 7 == 0:
            p[2] = p[0] + (p[1] - p[0]) * rng.uniform(-1, 2)  # collinear with the line
        sp_cases.append({"p1": p[0], "p2": p[1], "p3": p[2], "p4": p[3]})
    for k in range(20):
        p = rng.uniform(-1, 1, size=(4, 3))
        sp_cases.append({"p1": p[0], "p2": p[1], "p3": p[2], "p4": p[3]})
    table(out, "are_points_on_same_side", "ptmath.are_points_on_same_side", sp_cases,
          lambda i: ptmath.are_points_on_same_side(i["p1"], i["p2"], i["p3"], i["p4"]),
          note="Only the first two coordinates are used. Returns a bool.")
    fi_cases = []
    for k in range(200):
        l = rng.normal(size=6) * c.mixed_scale(rng, 1e-2, 10)
        if k % 11 == 0:
            l[3:5] = l[0:2] * rng.uniform(-3, 3)  # parallel lines
        if k % 13 == 0:
            l[0], l[1] = 0.0, 0.0
        fi_cases.append(dict(zip(["l1x", "l1y", "l10", "l2x", "l2y", "l20"], l)))
    table(out, "find_intersection_2D", "ptmath.find_intersection_2D", fi_cases,
          lambda i: ptmath.find_intersection_2D(i["l1x"], i["l1y"], i["l10"], i["l2x"], i["l2y"], i["l20"]),
          note="error = ValueError when the determinant is exactly 0.")
    io_cases = []
    for k in range(200):
        r1 = rng.uniform(-0.1, 0.1, size=(3, 3))
        r2 = r1.copy()
        r2[0] += rng.normal(size=3) * 10 ** rng.uniform(-3, -1)
        R1 = float(rng.choice([0.028575, 0.0307975, 0.02619375]))
        R2 = R1 if k % 4 else float(rng.choice([0.028575, 0.0307975]))
        sp = 0.0 if k % 3 else float(10 ** rng.uniform(-9, -3))
        io_cases.append({"rvw1": r1, "rvw2": r2, "R1": R1, "R2": R2, "min_spacer": sp})
    # exact boundaries
    for d in (0.0, 1e-12, -1e-12):
        r1 = np.zeros((3, 3)); r2 = np.zeros((3, 3)); r2[0, 0] = 2 * 0.028575 + d
        io_cases.append({"rvw1": r1, "rvw2": r2, "R1": 0.028575, "R2": 0.028575, "min_spacer": 0.0})
    table(out, "is_overlapping", "ptmath.is_overlapping", io_cases,
          lambda i: ptmath.is_overlapping(A(i["rvw1"]), A(i["rvw2"]), i["R1"], i["R2"], i["min_spacer"]))

    # ---- wiggle (np.random): seeded by the case
    wg_cases = []
    for k in range(60):
        wg_cases.append({"x": float(rng.normal() * 5), "val": float(c.mixed_scale(rng, 1e-6, 2)),
                         "seed": int(rng.integers(0, 2**31 - 1))})

    def _wiggle(i):
        np.random.seed(i["seed"])
        return ptmath.wiggle(i["x"], i["val"])

    table(out, "wiggle", "ptmath.wiggle", wg_cases, _wiggle,
          note="np.random.seed(seed) is called first (legacy MT19937, one rand() draw).")

    # ---- solve_transcendental with named functions
    funcs: dict[str, Callable[[float], float]] = {
        "x_minus_half": lambda x: x - 0.5,
        "x_squared_minus_two": lambda x: x * x - 2.0,
        "cos_minus_x": lambda x: math.cos(x) - x,
        "exp_minus_3": lambda x: math.exp(x) - 3.0,
        "x_cubed_minus_x_minus_2": lambda x: x**3 - x - 2.0,
        "sin": lambda x: math.sin(x),
        "tanh_minus_quarter": lambda x: math.tanh(x) - 0.25,
        "step": lambda x: -1.0 if x < 0.3 else 1.0,
    }
    st_cases = []
    for name in funcs:
        for k in range(26):
            a = float(rng.uniform(-2, 1))
            b = a + float(rng.uniform(0.1, 4))
            tol = float(10 ** rng.uniform(-12, -2)) if k % 3 else 1e-5
            mi = int(rng.choice([100, 100, 5, 20, 1000]))
            st_cases.append({"f": name, "a": a, "b": b, "tol": tol, "max_iter": mi})
    table(out, "solve_transcendental", "ptmath.solve_transcendental", st_cases,
          lambda i: ptmath.solve_transcendental(funcs[i["f"]], i["a"], i["b"], i["tol"], i["max_iter"]),
          note="f names: x_minus_half, x_squared_minus_two, cos_minus_x, exp_minus_3, "
               "x_cubed_minus_x_minus_2, sin, tanh_minus_quarter, step (-1 for x<0.3 else 1). "
               "error = ValueError (no sign change). Returns the last midpoint if max_iter is reached.")

    # ---- roots: is_real_number etc
    complex_pool: list[complex] = []
    for _ in range(300):
        scale = c.mixed_scale(rng, 1e-12, 1e3)
        re = rng.normal() * scale
        im_kind = rng.integers(0, 5)
        if im_kind == 0:
            im = 0.0
        elif im_kind == 1:
            im = rng.normal() * scale * 1e-4
        elif im_kind == 2:
            im = rng.normal() * 1e-10
        elif im_kind == 3:
            im = rng.normal() * scale
        else:
            im = rng.normal() * 1e-3 * abs(re)
        complex_pool.append(complex(re, im))
    complex_pool += [0j, complex(0, 1e-300), complex(1e-3, 1e-9), complex(1e-3, 1.0000000001e-9),
                     complex(0.0010000001, 1e-9), complex(-1e-3, 1e-9), complex(1.0, 9.9999e-10),
                     complex(1.0, 1.0001e-9), complex(5e-4, 4.9e-7), complex(5e-4, 5.1e-7), complex(0.0, 1e-30)]
    cutoff = c.np.float64(roots_core.__dict__.get("ABS_OR_REL_CUTOFF", 1e-3))
    ir_cases = []
    for z in complex_pool:
        ir_cases.append({"number": z, "abs_or_rel_cutoff": 1e-3, "rtol": 1e-3, "atol": 1e-9})
    for z in complex_pool[:100]:
        ir_cases.append({"number": z, "abs_or_rel_cutoff": float(10 ** rng.uniform(-6, 0)),
                         "rtol": float(10 ** rng.uniform(-6, -1)), "atol": float(10 ** rng.uniform(-12, -6))})
    del cutoff
    table(out, "is_real_number", "ptmath.roots.is_real_number", ir_cases,
          lambda i: ptmath.roots.is_real_number(np.complex128(i["number"]), i["abs_or_rel_cutoff"], i["rtol"], i["atol"]),
          note="number is [re, im]; defaults ABS_OR_REL_CUTOFF=1e-3, RTOL=1e-3, ATOL=1e-9.")

    def root_set() -> np.ndarray:
        n = int(rng.integers(0, 6))
        if n == 0:
            return np.zeros(0, dtype=np.complex128)
        zs = []
        for _ in range(n):
            kind = rng.integers(0, 4)
            scale = c.mixed_scale(rng, 1e-9, 10)
            if kind == 0:
                zs.append(complex(rng.normal() * scale, 0.0))
            elif kind == 1:
                zs.append(complex(rng.normal() * scale, rng.normal() * scale))
            elif kind == 2:
                zs.append(complex(rng.normal() * scale, rng.normal() * 1e-12))
            else:
                zs.append(complex(abs(rng.normal()) * scale, 0.0))
        return np.array(zs, dtype=np.complex128)

    rs_cases = []
    for k in range(220):
        rs_cases.append({"roots": root_set(), "abs_or_rel_cutoff": 1e-3, "rtol": 1e-3, "atol": 1e-9})
    rs_cases.append({"roots": np.array([-1.0, 2.0, 3.0 + 1e-3j, 1.5 + 0j], dtype=np.complex128),
                     "abs_or_rel_cutoff": 1e-3, "rtol": 1e-3, "atol": 1e-9})
    for name, fn in (
        ("get_real_positive_smallest_root", roots_core.get_real_positive_smallest_root),
        ("get_real_smallest_magnitude_root", roots_core.get_real_smallest_magnitude_root),
    ):
        table(out, name, f"ptmath.roots.{name}", rs_cases,
              lambda i, fn=fn: fn(np.asarray(i["roots"], dtype=np.complex128), i["abs_or_rel_cutoff"], i["rtol"], i["atol"]),
              note="roots: list of [re, im]; empty list allowed (result inf).")
    mrs_cases = []
    for k in range(80):
        m = int(rng.integers(0, 6))
        n = int(rng.integers(1, 5))
        rr = np.array([[complex(rng.normal() * c.mixed_scale(rng, 1e-6, 5), rng.normal() * 10 ** rng.uniform(-14, 0) * (k % 2))
                        for _ in range(n)] for _ in range(m)], dtype=np.complex128).reshape(m, n)
        mrs_cases.append({"roots": rr, "abs_or_rel_cutoff": 1e-3, "rtol": 1e-3, "atol": 1e-9})
    table(out, "get_real_positive_smallest_roots", "ptmath.roots.get_real_positive_smallest_roots",
          mrs_cases,
          lambda i: roots_core.get_real_positive_smallest_roots(np.asarray(i["roots"], dtype=np.complex128).reshape(len(i["roots"]), -1) if len(i["roots"]) else np.zeros((0, 4), dtype=np.complex128), i["abs_or_rel_cutoff"], i["rtol"], i["atol"]),
          note="roots: m x n matrix of [re, im]; m may be 0 (then n=4 is assumed).")

    # ---- quadratic
    q_cases = []
    for k in range(260):
        scale = c.mixed_scale(rng, 1e-6, 1e4)
        a, b, cc = rng.normal(size=3) * scale
        kind = k % 10
        if kind == 0:
            a = 0.0
        elif kind == 1:
            a, b = 0.0, 0.0
        elif kind == 2:
            cc = 0.0
        elif kind == 3:  # double root
            r = rng.normal() * scale
            a = rng.normal(); b = -2 * a * r; cc = a * r * r
        elif kind == 4:  # complex roots
            a = abs(a) + 1e-3; cc = abs(cc) + b * b / (4 * a) + 1e-3
        elif kind == 5:  # catastrophic cancellation
            a = 1.0; b = 1e8 * (1 if rng.integers(0, 2) else -1); cc = 1.0
        elif kind == 6:
            a = 1e-15 * rng.normal()
        q_cases.append({"a": float(a), "b": float(b), "c": float(cc)})
    q_cases += [{"a": 1.0, "b": 0.0, "c": 0.0}, {"a": 0.0, "b": 0.0, "c": 0.0}, {"a": -0.0, "b": 2.0, "c": 4.0},
                {"a": 1.0, "b": -3.0, "c": 2.0}, {"a": 1.0, "b": 2.0, "c": 5.0}]
    table(out, "quadratic_solve", "ptmath.roots.quadratic.solve", q_cases,
          lambda i: quadratic.solve(i["a"], i["b"], i["c"]),
          note="out: two [re, im] roots, NaN-padded for the linear and degenerate cases; "
               "root order is the order of the numba implementation.")

    # ---- quartic
    def poly_from_roots(rts: np.ndarray, lead: float) -> np.ndarray:
        return lead * np.poly(rts).real

    qt_cases = []
    for k in range(300):
        kind = k % 8
        lead = float(rng.normal() * c.mixed_scale(rng, 1e-3, 1e3)) or 1.0
        if kind == 0:  # 4 real roots
            rts = rng.uniform(-5, 5, size=4)
        elif kind == 1:  # 2 real + conjugate pair
            z = complex(rng.normal(), rng.uniform(0.1, 3))
            rts = np.array([rng.uniform(-5, 5), rng.uniform(-5, 5), z, z.conjugate()])
        elif kind == 2:  # 2 conjugate pairs
            z1 = complex(rng.normal(), rng.uniform(0.1, 3)); z2 = complex(rng.normal(), rng.uniform(0.1, 3))
            rts = np.array([z1, z1.conjugate(), z2, z2.conjugate()])
        elif kind == 3:  # near repeated
            r = rng.uniform(-3, 3)
            rts = np.array([r, r + 1e-6, rng.uniform(-3, 3), rng.uniform(-3, 3)])
        elif kind == 4:  # widely separated scales
            rts = np.array([1e-4, 1e-2, 1e2, 1e4]) * rng.choice([-1, 1], size=4)
        elif kind == 5:  # pooltool-like: tiny leading coefficient
            rts = rng.uniform(0.01, 5, size=4)
            lead = float(10 ** rng.uniform(-9, -3))
        elif kind == 6:  # zero constant term / zero b,d
            rts = np.array([0.0, rng.uniform(-3, 3), rng.uniform(-3, 3), rng.uniform(-3, 3)])
        else:  # biquadratic
            p = rng.uniform(0.1, 4, size=2)
            rts = np.array([p[0], -p[0], p[1], -p[1]])
        co = poly_from_roots(rts, lead)
        qt_cases.append({"a": float(co[0]), "b": float(co[1]), "c": float(co[2]), "d": float(co[3]), "e": float(co[4])})
    qt_cases.append({"a": 0.0, "b": 1.0, "c": 2.0, "d": 3.0, "e": 4.0})
    qt_cases.append({"a": 1.0, "b": 0.0, "c": 0.0, "d": 0.0, "e": 0.0})
    qt_cases.append({"a": 1.0, "b": 0.0, "c": 0.0, "d": 0.0, "e": -1.0})
    qt_cases.append({"a": 1.0, "b": 0.0, "c": 0.0, "d": 0.0, "e": 1.0})
    qt_cases.append({"a": 1.0, "b": 1e300, "c": 1e300, "d": 1e300, "e": 1e300})
    table(out, "quartic_solve", "ptmath.roots.quartic.solve", qt_cases,
          lambda i: quartic.solve(i["a"], i["b"], i["c"], i["d"], i["e"]),
          note="out: four [re, im] roots in the order returned by the numba implementation "
               "(Algorithm 1010 'oqs' port). error = ValueError when a == 0.")

    sm_cases = []
    for k in range(40):
        m = int(rng.integers(0, 12))
        coeffs = []
        for _ in range(m):
            rts = rng.uniform(-3, 3, size=4) if k % 2 else np.concatenate([rng.uniform(-3, 3, size=2), [complex(1, 1), complex(1, -1)]])
            coeffs.append(np.poly(rts).real * (rng.normal() or 1.0))
        sm_cases.append({"ps": np.array(coeffs, dtype=np.float64).reshape(m, 5)})
    table(out, "quartic_solve_many", "ptmath.roots.quartic.solve_many", sm_cases,
          lambda i: quartic.solve_many(np.asarray(i["ps"], dtype=np.float64).reshape(len(i["ps"]), 5)),
          note="ps: m x 5 coefficient rows [a,b,c,d,e]; out: m x 4 [re, im] roots.")

    # ---- full-size runs over the upstream coefficient sets (npy complex128, shape (N, 4))
    src = c.UPSTREAM_TESTS / "ptmath/roots/data"
    for name in ("quartic_coeffs", "hard_quartic_coeffs", "1010_reference_coeffs"):
        coeffs = np.load(src / f"{name}.npy")
        roots = quartic.solve_many(np.ascontiguousarray(coeffs, dtype=np.float64))
        path = out / SUB / f"quartic_solve_many_{name}.roots.npy"
        path.parent.mkdir(parents=True, exist_ok=True)
        np.save(path, roots)
        c.say(f"  ptmath/{path.name}: {roots.shape}")
