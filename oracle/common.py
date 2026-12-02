"""Shared helpers of the oracle generators.

Import order matters: ``oracle_env`` runs the isolation check before pooltool is
imported, so every generator imports this module first.

Value encoding (see fixtures/README.md, "Common encoding"):

* float -> number, ints -> ints, bool -> bool, None -> null
* numpy arrays -> nested lists (``tolist()``), complex numbers -> ``[re, im]``
* StrEnum -> its string value, sets -> sorted lists, tuples -> lists
* JSON files: non-finite floats are the strings "NaN", "Infinity", "-Infinity"
  (msgpack files carry them as native float64)
"""

from __future__ import annotations

import functools
import json
import math
import platform
import sys
import zlib
from collections import Counter
from enum import Enum
from importlib import metadata
from pathlib import Path
from typing import Any

import oracle_env  # noqa: F401  (must stay before any pooltool import)

import attrs
import msgpack
import numpy as np

import pooltool as pt
import pooltool.constants as const
from pooltool.objects.ball.datatypes import Ball, BallState

import warnings

warnings.simplefilter("ignore")
np.seterr(all="ignore")

FIXTURES_DIR = oracle_env.FIXTURES_DIR
UPSTREAM_SHA = oracle_env.UPSTREAM_SHA
def _upstream_tests() -> Path:
    import os

    env = os.environ.get("ORACLE_UPSTREAM_TESTS")
    if env:
        return Path(env)
    return oracle_env.ORACLE_DIR / ".upstream" / "tests"


UPSTREAM_TESTS = _upstream_tests()  # run oracle/fetch_upstream.py to create it

# --------------------------------------------------------------------------------------
# Random numbers
# --------------------------------------------------------------------------------------


def rng_for(name: str) -> np.random.Generator:
    """A reproducible numpy Generator (PCG64) keyed by a name."""
    return np.random.default_rng(zlib.crc32(name.encode("utf-8")))


def seed_for(name: str) -> int:
    return zlib.crc32(name.encode("utf-8"))


def seed_globals(seed: int) -> None:
    """Seed the global RNGs that pooltool consults (``np.random``, ``random``)."""
    import random

    random.seed(seed)
    np.random.seed(seed)


# --------------------------------------------------------------------------------------
# Encoding
# --------------------------------------------------------------------------------------


def _cached_property_values(obj: Any) -> dict[str, Any]:
    out: dict[str, Any] = {}
    for klass in type(obj).__mro__:
        for name, member in vars(klass).items():
            if isinstance(member, functools.cached_property) and name not in out:
                try:
                    out[name] = getattr(obj, name)
                except Exception:  # noqa: BLE001
                    pass
    return out


# Fields that are noise for physics fixtures.
BALL_SKIP = ("history", "history_cts", "initial_orientation", "ballset")


def to_data(x: Any, *, skip: tuple[str, ...] = ()) -> Any:
    """Convert pooltool/numpy objects to plain python data (see module docstring)."""
    if x is None or isinstance(x, (bool, str)):
        return x
    if isinstance(x, Enum):
        return x.value
    if isinstance(x, (np.bool_,)):
        return bool(x)
    if isinstance(x, (int, np.integer)):
        return int(x)
    if isinstance(x, (float, np.floating)):
        return float(x)
    if isinstance(x, (complex, np.complexfloating)):
        return [float(x.real), float(x.imag)]
    if isinstance(x, np.ndarray):
        if np.iscomplexobj(x):
            return np.stack([x.real, x.imag], axis=-1).tolist()
        return x.tolist()
    if isinstance(x, (list, tuple)):
        return [to_data(v) for v in x]
    if isinstance(x, (set, frozenset)):
        return sorted(to_data(v) for v in x)
    if isinstance(x, Counter):
        return {str(k): to_data(v) for k, v in x.items()}
    if isinstance(x, dict):
        return {str(k): to_data(v) for k, v in x.items()}
    if attrs.has(type(x)):
        return dump_attrs(x, skip=skip)
    if type(x).__name__ == "Rotation":
        return {"matrix": x.as_matrix().tolist(), "quat_xyzw": x.as_quat().tolist()}
    raise TypeError(f"cannot encode {type(x)!r}")


def dump_attrs(x: Any, skip: tuple[str, ...] = ()) -> dict[str, Any]:
    """All attrs fields, plus every cached property, of an object."""
    if isinstance(x, Ball):
        skip = tuple(set(skip) | set(BALL_SKIP))
    out: dict[str, Any] = {}
    for f in attrs.fields(type(x)):
        if f.name in skip:
            continue
        out[f.name] = to_data(getattr(x, f.name))
    for name, val in _cached_property_values(x).items():
        if name not in out and name not in skip:
            out[name] = to_data(val)
    return out


def dump_ball_state(ball: Ball) -> dict[str, Any]:
    """The kinematic state only: ``{"rvw": 3x3, "s": int, "t": float}``."""
    return {
        "rvw": ball.state.rvw.tolist(),
        "s": int(ball.state.s),
        "t": float(ball.state.t),
    }


def dump_state(state: BallState) -> dict[str, Any]:
    return {"rvw": state.rvw.tolist(), "s": int(state.s), "t": float(state.t)}


def dump_params(params: Any) -> dict[str, Any]:
    d = dump_attrs(params)
    return d


def dump_ball(ball: Ball, with_params: bool = True) -> dict[str, Any]:
    d: dict[str, Any] = {"id": ball.id, "state": dump_ball_state(ball)}
    if with_params:
        d["params"] = dump_params(ball.params)
    return d


def dump_table(table: Any) -> dict[str, Any]:
    return {
        "table_type": table.table_type.value,
        "height": float(table.height),
        "lights_height": float(table.lights_height),
        "w": float(table.w),
        "l": float(table.l),
        "model_descr": to_data(table.model_descr),
        "linear": {k: to_data(v) for k, v in table.cushion_segments.linear.items()},
        "circular": {k: to_data(v) for k, v in table.cushion_segments.circular.items()},
        "pockets": {k: to_data(v) for k, v in table.pockets.items()},
    }


def dump_cue(cue: Any) -> dict[str, Any]:
    return to_data(cue)


def dump_system_input(system: Any) -> dict[str, Any]:
    """The inputs of a shot: cue, table, ball states and parameters."""
    return {
        "cue": dump_cue(system.cue),
        "table": dump_table(system.table),
        "balls": [dump_ball(b) for b in system.balls.values()],
        "t": float(system.t),
    }


def dump_event(event: Any) -> dict[str, Any]:
    return {
        "event_type": event.event_type.value,
        "time": float(event.time),
        "agents": [
            {
                "id": a.id,
                "agent_type": a.agent_type.value,
                "initial": to_data(a.initial) if a.initial is not None else None,
                "final": to_data(a.final) if a.final is not None else None,
            }
            for a in event.agents
        ],
    }


# --------------------------------------------------------------------------------------
# Writing
# --------------------------------------------------------------------------------------

_NONFINITE = {"nan": "NaN", "inf": "Infinity", "-inf": "-Infinity"}


def _jsonable(x: Any) -> Any:
    if isinstance(x, float):
        if math.isnan(x):
            return "NaN"
        if math.isinf(x):
            return "Infinity" if x > 0 else "-Infinity"
        return x
    if isinstance(x, list):
        return [_jsonable(v) for v in x]
    if isinstance(x, dict):
        return {k: _jsonable(v) for k, v in x.items()}
    return x


def _dumps(x: Any) -> str:
    return json.dumps(_jsonable(x), separators=(",", ":"), allow_nan=False)


def write_json(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(_dumps(data) + "\n", encoding="utf-8", newline="\n")


def write_table(path: Path, meta: dict[str, Any], cases: list[Any]) -> None:
    """``{"meta": {...}, "cases": [ one case per line ]}``"""
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = ['{"meta":' + _dumps(meta) + ',"cases":[']
    for i, c in enumerate(cases):
        lines.append(_dumps(c) + ("," if i + 1 < len(cases) else ""))
    lines.append("]}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def case_table(
    out: Path,
    sub: str,
    name: str,
    fn: str,
    cases: list[dict[str, Any]],
    call: Any,
    note: str = "",
    echo: bool = True,
) -> list[dict[str, Any]]:
    """Run ``call`` on every input dict and write ``<sub>/<name>.json``.

    Each case is ``{"in": {...}, "out": ...}`` or ``{"in": {...}, "error": "ExcName"}``.
    """
    import copy

    rows = []
    for inp in cases:
        in_data = to_data(inp)  # snapshot before the call: callees may mutate arrays in place
        res = record(call, copy.deepcopy(inp))
        rows.append({"in": in_data, **res})
    meta = {
        "function": fn,
        "note": note,
        "n_cases": len(rows),
        "n_errors": sum(1 for r in rows if "error" in r),
    }
    write_table(out / sub / f"{name}.json", meta, rows)
    if echo:
        say(f"  {sub}/{name}: {len(rows)} cases ({meta['n_errors']} errors)")
    return rows


def normalize_newlines(path: Path) -> None:
    """pooltool writes json/yaml in text mode, which gives CRLF on Windows; store LF everywhere."""
    if path.suffix in (".json", ".yaml", ".yml"):
        data = path.read_bytes()
        crlf = bytes([13, 10])
        if crlf in data:
            path.write_bytes(data.replace(crlf, bytes([10])))


def pt_save(path: Path, saver: Any) -> None:
    """Run a pooltool save function (``saver(path)``) and normalize line endings."""
    path.parent.mkdir(parents=True, exist_ok=True)
    saver(path)
    normalize_newlines(path)


def write_msgpack(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(msgpack.packb(data, use_bin_type=True))


def write_any(path: Path, data: Any) -> None:
    if path.suffix == ".json":
        write_json(path, data)
    elif path.suffix == ".msgpack":
        write_msgpack(path, data)
    else:
        raise ValueError(path)


# --------------------------------------------------------------------------------------
# Environment description
# --------------------------------------------------------------------------------------


def environment() -> dict[str, Any]:
    return {
        "pooltool_commit": UPSTREAM_SHA,
        "pooltool_version": pt.__version__,
        "python": platform.python_version(),
        "numpy": metadata.version("numpy"),
        "numba": metadata.version("numba"),
        "scipy": metadata.version("scipy"),
        "attrs": metadata.version("attrs"),
        "cattrs": metadata.version("cattrs"),
        "msgpack": metadata.version("msgpack"),
        "msgpack-numpy": metadata.version("msgpack-numpy"),
        "PyYAML": metadata.version("PyYAML"),
        "platform": f"{platform.system()} {platform.release()} {platform.machine()}",
    }


# --------------------------------------------------------------------------------------
# Random inputs
# --------------------------------------------------------------------------------------

R_POOL = 0.028575
M_POOL = 0.170097


def rand_vec(rng: np.random.Generator, scale: float = 1.0, dim: int = 3) -> np.ndarray:
    return rng.uniform(-scale, scale, size=dim)


def mixed_scale(rng: np.random.Generator, lo: float = 1e-6, hi: float = 10.0) -> float:
    """A scale spread log-uniformly over the range, to hit tiny and large inputs."""
    return float(10 ** rng.uniform(math.log10(lo), math.log10(hi)))


def special_vectors() -> list[np.ndarray]:
    """Edge-case 3-vectors: zeros, axes, negative zero, tiny, huge, denormal."""
    v = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, -1.0],
        [-0.0, -0.0, -0.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, -1.0],
        [1e-300, 0.0, 0.0],
        [5e-324, 0.0, 0.0],
        [1e-12, -1e-12, 1e-12],
        [1e150, 1e150, 0.0],
        [1e200, 0.0, 0.0],
        [3.0, 4.0, 0.0],
        [0.0, 3.0, 4.0],
        [2.0, 3.0, 6.0],
        [1.0, 1e-9, 0.0],
        [1.0, 1e-17, 0.0],
    ]
    return [np.array(x, dtype=np.float64) for x in v]


def regime_rvw(
    rng: np.random.Generator,
    regime: str,
    R: float = R_POOL,
    x_range: tuple[float, float] = (0.1, 0.9),
    y_range: tuple[float, float] = (0.1, 1.8),
    vmax: float = 3.0,
    wmax: float = 60.0,
) -> tuple[np.ndarray, int]:
    """A random kinematic state in a given motion regime. Returns (rvw, state label)."""
    rvw = np.zeros((3, 3), dtype=np.float64)
    rvw[0] = [rng.uniform(*x_range), rng.uniform(*y_range), R]
    phi = rng.uniform(0, 2 * np.pi)
    speed = float(rng.uniform(0.2, vmax)) if rng.random() < 0.7 else mixed_scale(rng, 1e-3, vmax)
    vel = np.array([np.cos(phi), np.sin(phi), 0.0]) * speed
    if regime == "stationary":
        return rvw, const.stationary
    if regime == "spinning":
        rvw[2, 2] = rng.uniform(-wmax, wmax)
        return rvw, const.spinning
    if regime == "rolling":
        rvw[1] = vel
        # rolling: w_xy = rotate(v / R, 90 deg), wz free
        rvw[2] = [-vel[1] / R, vel[0] / R, rng.uniform(-wmax, wmax)]
        return rvw, const.rolling
    if regime == "sliding":
        rvw[1] = vel
        rvw[2] = rng.uniform(-wmax, wmax, size=3)
        return rvw, const.sliding
    if regime == "airborne":
        rvw[0, 2] = R + mixed_scale(rng, 1e-4, 0.3)
        rvw[1] = [vel[0], vel[1], rng.uniform(-3, 3)]
        rvw[2] = rng.uniform(-wmax, wmax, size=3)
        return rvw, const.airborne
    if regime == "airborne_landing":
        rvw[0, 2] = R + mixed_scale(rng, 1e-6, 0.05)
        rvw[1] = [vel[0], vel[1], rng.uniform(-3, 0.5)]
        rvw[2] = rng.uniform(-wmax, wmax, size=3)
        return rvw, const.airborne
    if regime == "pocketed":
        rvw[0, 2] = -rng.uniform(0.0, 0.1)
        return rvw, const.pocketed
    if regime == "off_table":
        return rvw, const.off_table
    raise ValueError(regime)


ON_TABLE_REGIMES = ("stationary", "spinning", "rolling", "sliding")
ALL_REGIMES = ON_TABLE_REGIMES + ("airborne", "airborne_landing", "pocketed", "off_table")


def make_ball(
    ball_id: str,
    rvw: np.ndarray,
    s: int,
    t: float = 0.0,
    **params: float,
) -> Ball:
    ball = Ball.create(ball_id, **params)
    ball.state = BallState(np.array(rvw, dtype=np.float64), s, t)
    return ball


def record(fn, *args, **kwargs) -> dict[str, Any]:
    """Call fn and record either ``{"out": ...}`` or ``{"error": ExceptionName}``."""
    try:
        return {"out": to_data(fn(*args, **kwargs))}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def say(*a: Any) -> None:
    print(*a, file=sys.stderr, flush=True)


# --------------------------------------------------------------------------------------
# Tables, games, scenes
# --------------------------------------------------------------------------------------

from pooltool.game.datatypes import GameType  # noqa: E402
from pooltool.objects import BallParams, Cue, Table  # noqa: E402
from pooltool.objects.table.collection import TableName, prebuilt_specs  # noqa: E402
from pooltool.system.datatypes import System  # noqa: E402

GAME_TABLE = {
    GameType.EIGHTBALL: TableName.SEVEN_FOOT_SHOWOOD,
    GameType.NINEBALL: TableName.SEVEN_FOOT_SHOWOOD,
    GameType.THREECUSHION: TableName.BILLIARD_WIP,
    GameType.SNOOKER: TableName.SNOOKER_GENERIC,
    GameType.SUMTOTHREE: TableName.SUMTOTHREE_WIP,
}
GAMES = list(GAME_TABLE)


def game_slug(game: GameType) -> str:
    return game.name.lower()


def table_by_name(name: TableName) -> Table:
    return Table.from_table_specs(prebuilt_specs(name))


def table_slug(name: TableName) -> str:
    return name.name.lower()


def random_positions(
    rng: np.random.Generator, table: Table, n: int, R: float, margin: float = 0.0
) -> np.ndarray:
    """n non-overlapping ball centers (x, y) on the table."""
    pts: list[np.ndarray] = []
    tries = 0
    while len(pts) < n:
        tries += 1
        if tries > 10000:
            raise RuntimeError("cannot place balls")
        p = np.array([rng.uniform(R + margin, table.w - R - margin),
                      rng.uniform(R + margin, table.l - R - margin)])
        if all(np.linalg.norm(p - q) > 2 * R * 1.001 for q in pts):
            pts.append(p)
    return np.array(pts)


def scene_system(
    rng: np.random.Generator,
    table_name: TableName,
    n_balls: int,
    regimes: tuple[str, ...] = ON_TABLE_REGIMES,
    game: GameType = GameType.EIGHTBALL,
    aim_at_others: float = 0.5,
    vmax: float = 3.0,
) -> System:
    """A system with balls in random motion regimes (positions non-overlapping)."""
    table = table_by_name(table_name)
    params = BallParams.default(game)
    R = params.R
    xy = random_positions(rng, table, n_balls, R)
    balls = {}
    ids = ["cue"] + [str(i) for i in range(1, n_balls)]
    for i, bid in enumerate(ids):
        regime = str(rng.choice(regimes))
        rvw, s = regime_rvw(rng, regime, R=R, vmax=vmax)
        rvw[0, 0], rvw[0, 1] = xy[i]
        if regime in ("airborne", "airborne_landing"):
            pass
        elif regime in ("pocketed",):
            rvw[0] = [xy[i][0], xy[i][1], -0.02]
        if s in (const.sliding, const.rolling) and n_balls > 1 and rng.random() < aim_at_others:
            j = int(rng.integers(0, n_balls))
            if j != i:
                d = xy[j] - xy[i]
                d = d / np.linalg.norm(d)
                sp = float(np.linalg.norm(rvw[1, :2]))
                rvw[1, :2] = d * sp
                if s == const.rolling:
                    rvw[2, :2] = [-rvw[1, 1] / R, rvw[1, 0] / R]
        ball = Ball.create(bid, **attrs.asdict(params))
        ball.state = BallState(rvw, s, 0.0)
        balls[bid] = ball
    cue = Cue.from_game_type(game)
    cue.cue_ball_id = "cue"
    return System(cue=cue, table=table, balls=balls)


def dump_event_brief(event: Any) -> dict[str, Any]:
    return {"event_type": event.event_type.value, "time": float(event.time), "ids": list(event.ids)}
