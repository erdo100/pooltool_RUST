"""Rack layouts, blueprints, Jump math and RNG streams -> fixtures/layouts/ and fixtures/rng/."""

from __future__ import annotations

import random
from pathlib import Path
from typing import Any

import attrs
import common as c
import numpy as np

import pooltool as pt
from pooltool import layouts
from pooltool.game.datatypes import GameType
from pooltool.objects import BallParams
from pooltool.objects.table.collection import TableName

SUB = "layouts"
SEEDS = list(range(8))


def blueprint_for(game: GameType, table: Any) -> list[Any]:
    """Re-create the blueprint that the rack function uses (via its source: the jump sequences)."""
    from pooltool.layouts import _game_rack_map  # noqa: F401  (documented: racks call generate_layout)

    captured: list[Any] = []
    orig = layouts.generate_layout

    def spy(blueprint, *a, **k):
        captured.append(blueprint)
        return orig(blueprint, *a, **k)

    layouts.generate_layout = spy  # type: ignore[assignment]
    try:
        layouts.get_rack(game, table)
    finally:
        layouts.generate_layout = orig  # type: ignore[assignment]
    return captured[0]


def pos_dump(p: Any) -> dict[str, Any]:
    d = {"ids": sorted(p.ids), "relative_to": [list(map(float, t)) if isinstance(t, tuple) else t for t in p.relative_to],
         "translation": [str(t) for t in p.translation] if hasattr(p, "translation") else None}
    return c.to_data({k: (sorted(v) if isinstance(v, set) else v) for k, v in attrs.asdict(p, recurse=False).items()})


def generate(out: Path) -> None:
    racks = []
    for game in c.GAMES:
        for tname in (c.GAME_TABLE[game],):
            table = c.table_by_name(tname)
            blueprint = blueprint_for(game, table)
            for spacing in (1e-3, 0.0, 0.05):
                for seed in SEEDS:
                    c.seed_globals(seed)
                    balls = pt.get_rack(game, table, ball_params=None, ballset=None, spacing_factor=spacing)
                    racks.append({
                        "game": game.value, "table": tname.value, "seed": seed, "spacing_factor": spacing,
                        "balls": [{"id": b.id, "xyz": b.state.rvw[0].tolist(), "s": int(b.state.s),
                                   "ballset": None if b.ballset is None else b.ballset.name,
                                   "params": c.dump_params(b.params)} for b in balls.values()],
                    })
            c.write_json(out / SUB / f"blueprint_{c.game_slug(game)}.json", {
                "game": game.value, "table": tname.value,
                "note": "blueprint positions in the order generate_layout visits them; 'ids' are the "
                        "admissible ball ids (sorted); other fields are the attrs fields of BallPos",
                "positions": [c.to_data(pos) for pos in blueprint]})
    # also the rack functions on every other table, same seeds
    cross = []
    for game in c.GAMES:
        for tname in c.TableName:
            if tname == c.GAME_TABLE[game]:
                continue
            table = c.table_by_name(tname)
            for seed in (0, 1, 2):
                c.seed_globals(seed)
                try:
                    balls = pt.get_rack(game, table)
                    cross.append({"game": game.value, "table": tname.value, "seed": seed,
                                  "balls": [{"id": b.id, "xyz": b.state.rvw[0].tolist()} for b in balls.values()]})
                except Exception as e:  # noqa: BLE001
                    cross.append({"game": game.value, "table": tname.value, "seed": seed, "error": type(e).__name__})
    c.write_json(out / SUB / "racks.json", {
        "note": "get_rack(game, table, spacing_factor) after random.seed(seed) and np.random.seed(seed). "
                "The assignment of ball ids to slots uses random.choice over a python set of strings, whose "
                "order depends on PYTHONHASHSEED; the oracle runs with PYTHONHASHSEED=0. Slot positions do not "
                "depend on ids.",
        "racks": racks})
    c.write_json(out / SUB / "racks_other_tables.json", {"racks": cross})

    # explicit generate_layout with seed
    gl = []
    table = c.table_by_name(TableName.SEVEN_FOOT_SHOWOOD)
    bp = blueprint_for(GameType.NINEBALL, table)
    for seed in (None, 3, 11):
        for params in (BallParams.default(GameType.EIGHTBALL), BallParams.default(GameType.SNOOKER)):
            if seed is None:
                c.seed_globals(99)
            res = layouts.generate_layout(bp, table, ball_params=params, seed=seed)
            gl.append({"seed_arg": seed, "global_seed_if_none": 99, "R": params.R,
                       "balls": [{"id": b.id, "xyz": b.state.rvw[0].tolist()} for b in res.values()]})
    c.write_json(out / SUB / "generate_layout.json", {"note": "nine-ball blueprint on the 7ft table", "cases": gl})

    # Jump math: every Jump constructor, evaluated at several radii
    jump_cases = []
    for R in (0.028575, 0.02619375, 0.03075):
        for jname in ("LEFT", "RIGHT", "UP", "DOWN", "UPLEFT", "UPRIGHT", "DOWNRIGHT", "DOWNLEFT"):
            for q in (1, 2, 3):
                tr = getattr(layouts.Jump, jname)(q)
                jump_cases.append({"in": {"jump": jname, "quantity": q, "R": R},
                                   "translations": [x.value for x in tr], "out": list(layouts.Jump.eval(tr, R))})
        for deg in (0.0, 30.0, 60.0, 90.0, 123.4, -45.0):
            for q in (1, 2):
                tr = layouts.Jump.ANGLE(deg, q)
                jump_cases.append({"in": {"jump": "ANGLE", "degrees": deg, "quantity": q, "R": R},
                                   "translations": [float(x) for x in tr], "out": list(layouts.Jump.eval(tr, R))})
        mixed = layouts.Jump.UPLEFT(1) + layouts.Jump.RIGHT(2) + layouts.Jump.ANGLE(10.0, 1)
        jump_cases.append({"in": {"jump": "mixed UPLEFT(1)+RIGHT(2)+ANGLE(10,1)", "R": R},
                           "translations": [x.value if hasattr(x, "value") else float(x) for x in mixed],
                           "out": list(layouts.Jump.eval(mixed, R))})
    c.write_json(out / SUB / "jump.json", {
        "note": "translations: Dir values (strings) or angles in radians (floats); out = (dx, dy)",
        "dir_translation_map": {k.value: list(map(float, v)) for k, v in layouts.Dir.translation_map.items()},
        "cases": jump_cases})

    # RNG streams
    rng_cases = []
    for seed in (0, 1, 2, 7, 42, 123, 2**31 - 1):
        random.seed(seed)
        py_random = [random.random() for _ in range(10)]
        random.seed(seed)
        py_randbelow = [[random.randrange(n) for n in range(1, 21)] for _ in range(2)]
        random.seed(seed)
        py_getrandbits32 = [random.getrandbits(32) for _ in range(10)]
        np.random.seed(seed)
        np_rand = [float(np.random.rand()) for _ in range(20)]
        np.random.seed(seed)
        np_rand4 = np.random.rand(4).tolist()
        np.random.seed(seed)
        np_uniform = [float(np.random.uniform(0.1, 0.9)) for _ in range(5)]
        np.random.seed(seed)
        np_u32 = [int(x) for x in np.random.randint(0, 2**32, size=5, dtype=np.uint64)]
        rng_cases.append({"seed": seed, "random.random": py_random, "random.randrange(1..20) x2": py_randbelow,
                          "random.getrandbits(32)": py_getrandbits32, "np.random.rand() x20": np_rand,
                          "np.random.rand(4)": np_rand4, "np.random.uniform(0.1,0.9) x5": np_uniform,
                          "np.random.randint(0,2**32,uint64) x5": np_u32})
    # BallOrientation.random and wiggle under a seed
    ori = []
    for seed in (0, 1, 5):
        np.random.seed(seed)
        o = pt.objects.BallOrientation.random()
        ori.append({"seed": seed, "pos": list(o.pos), "sphere": list(o.sphere)})
    c.write_json(out / "rng/streams.json", {
        "note": "Streams of the python / numpy RNGs that pooltool consults (random.choice in "
                "generate_layout = seq[randrange(len(seq))]; np.random.rand in _wiggle, wiggle, "
                "BallOrientation.random).",
        "cases": rng_cases, "ball_orientation_random": ori})
