"""Work package C05: the cases of upstream ``tests/evolution/event_based/test_torus.py``.

The upstream test draws its trajectories from ``np.random.default_rng(seed)``
(PCG64, ``uniform``, ``normal``, ``choice``) and compares ``parabola_torus_contact_time``
with two references that need scipy and ``np.roots`` (a brute-force sampler with
Brent refinement and the degree-eight polynomial). Rust has none of these, so this
generator runs the upstream test module's own helpers once, with the same seeds in
the same order, and records for every case

* the inputs (``p0``, ``v``, the jaw's ``r`` and ``D``),
* the two reference values the upstream test compares against (``expected``),
* the value ``parabola_torus_contact_time`` returned (``actual``).

The Rust test (``crates/pooltool/tests/c05.rs``) replays every case and makes the
upstream assertions against ``expected`` as well as the parity check against
``actual``.

    .\\oracle\\run.ps1 oracle\\gen_c05.py                -> fixtures/c05/
    .\\oracle\\run.ps1 oracle\\gen_c05.py --out some\\dir

The upstream test file is read from ``$ORACLE_UPSTREAM_TESTS`` (the ``tests``
directory of a pooltool checkout at the pin) or from ``oracle/.upstream/tests``.
``pytest`` is not installed in the oracle environment; the test module only uses
``pytest.mark.parametrize`` and ``pytest.approx`` and neither is called here, so a
stub module stands in.
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import sys
import types
from pathlib import Path

import common as c  # noqa: E402  (isolation check first)

import numpy as np


def _stub_pytest() -> None:
    if "pytest" in sys.modules:
        return
    stub = types.ModuleType("pytest")

    class _Mark:
        @staticmethod
        def parametrize(*_args, **_kwargs):
            return lambda f: f

    stub.mark = _Mark()  # type: ignore[attr-defined]
    stub.approx = lambda *a, **k: None  # type: ignore[attr-defined]
    sys.modules["pytest"] = stub


def _load_test_module():
    _stub_pytest()
    root = os.environ.get("ORACLE_UPSTREAM_TESTS")
    base = Path(root) if root else c.oracle_env.ORACLE_DIR / ".upstream" / "tests"
    path = base / "evolution" / "event_based" / "test_torus.py"
    if not path.exists():
        raise SystemExit(f"{path} not found: set ORACLE_UPSTREAM_TESTS")
    spec = importlib.util.spec_from_file_location("upstream_test_torus", path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _f(x) -> float:
    return float(x)


def _vec(a) -> list[float]:
    return [float(v) for v in a]


def generate(out: Path) -> None:
    t = _load_test_module()
    G, FULL = t.G, t.FULL_RING

    def case(p0, v, r, D, family, expected=None):
        actual = _f(t.parabola_torus_contact_time(p0, v, G, r, D, 0.0, FULL))
        d = {
            "family": family,
            "p0": _vec(p0),
            "v": _vec(v),
            "actual": actual,
        }
        if expected is not None:
            d["expected"] = _f(expected)
        return d

    data: dict = {
        "meta": {
            "generator": "oracle/gen_c05.py",
            "source": "tests/evolution/event_based/test_torus.py at the pin",
            "G": G,
            "FULL_RING": _f(FULL),
        },
        "jaws": {name: {"r": _f(r), "D": _f(D)} for name, (r, D) in t.JAWS.items()},
    }

    for key, seed, reference in (
        ("brute_force", 0, t._reference_contact),
        ("octic", 3, t._octic_contact),
    ):
        per_jaw = {}
        for jaw, (r, D) in t.JAWS.items():
            rng = np.random.default_rng(seed)
            cases = []
            for family in t.FAMILIES:
                for p0, v in t._cases(rng, family, r, D, 120):
                    cases.append(case(p0, v, r, D, family.__name__, reference(p0, v, r, D)))
            per_jaw[jaw] = cases
            c.say(f"  {key} {jaw}: {len(cases)} cases")
        data[key] = per_jaw

    # test_detected_contact_is_on_the_surface_and_approaching
    r, D = t.JAWS["pool_corner"]
    rng = np.random.default_rng(1)
    data["on_the_surface"] = [
        case(p0, v, r, D, "_aimed") for p0, v in t._cases(rng, t._aimed, r, D, 200)
    ]

    # test_penetrating_graze_is_detected (the rng is consumed exactly as upstream does)
    rng = np.random.default_rng(2)
    graze = []
    tau = 0.03
    for _ in range(50):
        azimuth = rng.uniform(0, 2 * np.pi)
        polar = rng.uniform(-0.28, 0.5 * np.pi)
        nose_point = np.array([r * np.cos(azimuth), r * np.sin(azimuth), 0.0])
        normal = np.array(
            [
                np.cos(polar) * np.cos(azimuth),
                np.cos(polar) * np.sin(azimuth),
                np.sin(polar),
            ]
        )
        point = nose_point + (D - 1e-6) * normal
        v = rng.normal(size=3)
        v -= np.dot(v, normal) * normal
        v *= 2.0 / np.linalg.norm(v)
        p0 = point - v * tau - np.array([0.0, 0.0, 0.5 * G * tau**2])
        v = v + np.array([0.0, 0.0, G * tau])
        graze.append(case(p0, v, r, D, "graze"))
    data["penetrating_graze"] = {"tau": tau, "cases": graze}

    c.write_json(out / "c05" / "torus_upstream_cases.json", data)
    c.say(f"  c05: wrote {out / 'c05' / 'torus_upstream_cases.json'}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out.resolve())


if __name__ == "__main__":
    main()
