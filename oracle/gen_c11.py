"""Reference data of work package C11 (layouts and racks) -> fixtures/c11/.

Run it on its own (``.\\oracle\\run.ps1 oracle\\gen_c11.py [--out DIR]``); ``generate(out)`` has the
signature of the other generators, so that ``gen_all.py`` can list it as ``"c11": "gen_c11"``.

What ``fixtures/layouts/`` already covers (and this one does not repeat): the blueprints of every
game, ``get_rack`` for every game on every table with seeds 0..7, ``generate_layout`` of the nine-ball
blueprint, ``Dir.translation_map`` and ``Jump.eval`` for every constructor. Those racks were made with
``PYTHONHASHSEED=0``; the assignment of ball ids to slots follows CPython's set order of strings, which
the port does not reproduce (CONTRACT.md 5.5, D7).

This generator removes that gap and adds what the older tables do not show. **Every rack here is made
with ``random.choice`` replaced by a version that sorts its sequence first** (``choice(sorted(seq))``),
which is the order the port uses (D7). The port must then match the oracle in every ball id and in every
orientation, and the generators must be at the same place afterwards (``next_random``, ``next_rand``).

Tables (``{"meta", "cases": [{"in", "out" | "error", "message", "streams"}]}`` as in
``fixtures/README.md``). ``streams`` is ``{"random": random.random(), "numpy": np.random.rand()}``, drawn
after the call (also after a failed call), so that the Python and the numpy stream positions are checked.

* ``racks``: ``get_rack(game, table, ball_params, ballset, spacing_factor)`` after
  ``random.seed(g); np.random.seed(g)``; ``out`` = the balls in dict order: ``id``, ``xyz``, ``s``,
  ``ballset`` (name), ``params``, ``orientation`` (``pos``, ``sphere``). The eight-ball rack drops
  ``ball_params`` (upstream quirk Q-L1), which the cases with explicit params show.
* ``generate_layout``: explicit blueprints (``in.blueprint``: ``{"kind": "ballpos" | "pos", "loc",
  "relative_to", "ids"}``, ``loc`` entries are ``Dir`` values or radians, ``relative_to`` is ``[x, y]`` or
  a nested position), tables, ball params, spacing factors and seeds, including the failing ones.
* ``wiggle``: ``np.random.seed(seed)``, ``_wiggle(x, y, spacer)``.
* ``jump_eval``: ``Jump.eval`` for translations the older table has not got (negative quantities, zero and
  negative radius, large angles, NaN).
* ``rack_functions``: the private rack functions called with explicit ``seed`` and ``spacing_factor``
  keywords (the ``**kwargs`` path), which ``get_rack`` never uses.
"""

from __future__ import annotations

import argparse
import math
import random
from pathlib import Path
from typing import Any, Callable

import common as c  # noqa: F401  (isolation check first)
import numpy as np

from pooltool import layouts
from pooltool.game.datatypes import GameType
from pooltool.layouts import BallPos, Dir, Jump, Pos
from pooltool.objects import BallParams
from pooltool.objects.ball.sets import get_ballset
from pooltool.objects.table.collection import TableName

SUB = "c11"
GLOBAL_SEED = 77


class SortedChoice:
    """Replace ``random.choice`` by ``choice(sorted(seq))`` (the port's order, D7)."""

    def __enter__(self) -> None:
        self.orig = random.choice
        orig = self.orig

        def choice(seq):  # type: ignore[no-untyped-def]
            return orig(sorted(seq))

        random.choice = choice  # type: ignore[assignment]

    def __exit__(self, *exc: Any) -> None:
        random.choice = self.orig  # type: ignore[assignment]


def dump_ball(ball: Any) -> dict[str, Any]:
    return {
        "id": ball.id,
        "xyz": ball.state.rvw[0].tolist(),
        "s": int(ball.state.s),
        "ballset": None if ball.ballset is None else ball.ballset.name,
        "params": c.dump_params(ball.params),
        "orientation": {
            "pos": [float(v) for v in ball.initial_orientation.pos],
            "sphere": [float(v) for v in ball.initial_orientation.sphere],
        },
    }


def streams() -> dict[str, float]:
    return {"random": random.random(), "numpy": float(np.random.rand())}


def run(fn: Callable[[], Any], global_seed: int | None = GLOBAL_SEED, record_streams: bool = True) -> dict[str, Any]:
    """Seed both global generators, call, and record the result and the streams afterwards."""
    if global_seed is not None:
        c.seed_globals(global_seed)
    row: dict[str, Any] = {}
    try:
        with SortedChoice():
            row["out"] = c.to_data(fn())
    except Exception as e:  # noqa: BLE001
        row["error"] = type(e).__name__
        row["message"] = str(e)
    if record_streams:
        row["streams"] = streams()
    return row


def write(out: Path, name: str, function: str, cases: list[dict[str, Any]], note: str) -> None:
    meta = {
        "function": function,
        "note": note,
        "n_cases": len(cases),
        "n_errors": sum(1 for r in cases if "error" in r),
    }
    c.write_table(out / SUB / f"{name}.json", meta, cases)
    c.say(f"  {SUB}/{name}: {len(cases)} cases ({meta['n_errors']} errors)")


# --------------------------------------------------------------------------------------
# Encoding of blueprints
# --------------------------------------------------------------------------------------


def enc_translation(t: Any) -> Any:
    return t.value if isinstance(t, Dir) else float(t)


def enc_pos(p: Any) -> dict[str, Any]:
    rel = p.relative_to
    return {
        "kind": "ballpos" if isinstance(p, BallPos) else "pos",
        "loc": [enc_translation(t) for t in p.loc],
        "relative_to": list(rel) if isinstance(rel, tuple) else enc_pos(rel),
        "ids": sorted(p.ids) if isinstance(p, BallPos) else None,
    }


def ids(*items: str) -> set[str]:
    return set(items)


def blueprint_cases() -> list[tuple[str, list[BallPos]]]:
    """Named blueprints that are not the rack ones."""
    cases: list[tuple[str, list[BallPos]]] = []

    ball_one = BallPos([], relative_to=(0.5, 0.5), ids={"1", "2"})
    cases.append(("two_ball_left", [ball_one, BallPos(Jump.LEFT(1), relative_to=ball_one, ids={"1", "2"})]))

    anchor = BallPos([], (0.3, 0.4), {"a", "b", "c"})
    mid = Pos(Jump.UPRIGHT(2) + Jump.ANGLE(15.0, 2), relative_to=anchor)
    cases.append(("pos_in_chain", [
        anchor,
        BallPos(Jump.DOWNLEFT(1), relative_to=mid, ids={"a", "b", "c"}),
        BallPos(Jump.ANGLE(-33.3, 1) + Jump.UP(1), relative_to=mid, ids={"c"}),
        BallPos([], relative_to=(0.9, 0.1), ids={"a", "b", "c", "d"}),
    ]))

    cases.append(("empty", []))
    cases.append(("single_empty_loc", [BallPos([], (0.0, 0.0), {"x"})]))
    cases.append(("corner_top_right", [BallPos([], (1.0, 1.0), {"x"}), BallPos(Jump.DOWN(2), (1.0, 1.0), {"y", "x"})]))
    cases.append(("negative_quantity", [BallPos(Jump.LEFT(-2) + Jump.UP(0), (0.5, 0.5), {"z"})]))
    cases.append(("unsatisfiable_same_id", [BallPos([], (0.5, 0.25), {"a"}), BallPos([], (0.5, 0.75), {"a"})]))
    cases.append(("unsatisfiable_empty_ids", [BallPos([], (0.5, 0.25), set())]))
    cases.append(("unsatisfiable_after_choice", [
        BallPos([], (0.5, 0.25), {"a", "b"}),
        BallPos([], (0.5, 0.5), {"a", "b"}),
        BallPos([], (0.5, 0.75), {"a", "b"}),
    ]))
    cases.append(("forced_by_union", [
        BallPos([], (0.2, 0.2), {"a", "b", "c"}),
        BallPos([], (0.4, 0.4), {"c"}),
        BallPos([], (0.6, 0.6), {"a", "b"}),
        BallPos([], (0.8, 0.8), {"a", "b", "x"}),
    ]))
    cases.append(("ten_ids_one_slot", [BallPos([], (0.5, 0.5), {str(i) for i in range(1, 11)}) for _ in range(10)]))
    cases.append(("word_ids", [BallPos([], (0.1 * i, 0.1 * i), {"cue", "red_01", "red_10", "Zed", "10", "9"}) for i in range(1, 6)]))
    return cases


def rack_blueprint(game: GameType, table: Any) -> list[BallPos]:
    captured: list[Any] = []
    orig = layouts.generate_layout

    def spy(blueprint, *a, **k):  # type: ignore[no-untyped-def]
        captured.append(blueprint)
        return orig(blueprint, *a, **k)

    layouts.generate_layout = spy  # type: ignore[assignment]
    try:
        layouts.get_rack(game, table)
    finally:
        layouts.generate_layout = orig  # type: ignore[assignment]
    return captured[0]


PARAMS = {
    "default": None,
    "pool": lambda: BallParams.default(GameType.EIGHTBALL),
    "snooker": lambda: BallParams.default(GameType.SNOOKER),
    "billiard": lambda: BallParams.default(GameType.THREECUSHION),
    "r03": lambda: BallParams(R=0.03, u_s=0.3, e_c=0.8),
}


def params_for(name: str) -> BallParams | None:
    f = PARAMS[name]
    return None if f is None else f()


# --------------------------------------------------------------------------------------


def gen_racks(out: Path) -> None:
    cases = []
    for game in c.GAMES:
        table_name = c.GAME_TABLE[game]
        table = c.table_by_name(table_name)
        for seed in range(4):
            for spacing in (1e-3, 0.0, 0.1):
                for pname, ballset in (("default", None), ("snooker", "billiard"), ("r03", "generic_snooker")):
                    inp = {"game": game.value, "table": table_name.value, "global_seed": seed,
                           "spacing_factor": spacing, "ball_params": pname, "ballset": ballset}
                    cases.append({"in": inp, **run(lambda: [dump_ball(b) for b in layouts.get_rack(
                        game, table, ball_params=params_for(pname),
                        ballset=None if ballset is None else get_ballset(ballset),
                        spacing_factor=spacing).values()], seed)})
        for other in TableName:
            if other == table_name:
                continue
            table = c.table_by_name(other)
            for seed in (0, 1):
                inp = {"game": game.value, "table": other.value, "global_seed": seed,
                       "spacing_factor": 1e-3, "ball_params": "default", "ballset": None}
                cases.append({"in": inp, **run(lambda: [dump_ball(b) for b in layouts.get_rack(game, table).values()], seed)})
    write(out, "racks", "get_rack", cases,
          "random.choice sorted (the port's order); out = balls in dict order; streams after the call")


def gen_rack_functions(out: Path) -> None:
    cases = []
    table_for = {GameType.EIGHTBALL: TableName.SEVEN_FOOT_SHOWOOD, GameType.NINEBALL: TableName.SEVEN_FOOT_SHOWOOD,
                 GameType.THREECUSHION: TableName.BILLIARD_WIP, GameType.SNOOKER: TableName.SNOOKER_GENERIC,
                 GameType.SUMTOTHREE: TableName.SUMTOTHREE_WIP}
    for game in c.GAMES:
        fn = layouts._game_rack_map[game]
        table_name = table_for[game]
        table = c.table_by_name(table_name)
        for kwargs in ({}, {"seed": 5}, {"seed": 5, "spacing_factor": 0.02}, {"spacing_factor": 0.0},
                       {"seed": 0}, {"seed": 2**32 - 1}, {"seed": 2**32}, {"seed": -3}):
            inp = {"game": game.value, "table": table_name.value, "global_seed": 9, "kwargs": kwargs}
            cases.append({"in": inp, **run(lambda: [dump_ball(b) for b in fn(table, **kwargs).values()], 9)})
    write(out, "rack_functions", "layouts._game_rack_map[game](table, **kwargs)", cases,
          "the **kwargs path (seed, spacing_factor); seeds out of range fail in np.random.seed after random.seed")


def dec_pos_table(table_name: TableName) -> Any:
    return c.table_by_name(table_name)


def gen_generate_layout(out: Path) -> None:
    cases = []
    table_names = [TableName.SEVEN_FOOT_SHOWOOD, TableName.SNOOKER_GENERIC, TableName.BILLIARD_WIP,
                   TableName.SUMTOTHREE_WIP]

    def add(bp_name: str, bp: list[BallPos], table_name: TableName, pname: str, ballset: str | None,
            spacing: float, seed: int | None) -> None:
        table = c.table_by_name(table_name)
        inp = {"blueprint_name": bp_name, "blueprint": [enc_pos(p) for p in bp], "table": table_name.value,
               "ball_params": pname, "ballset": ballset, "spacing_factor": spacing, "seed": seed,
               "global_seed": GLOBAL_SEED}
        cases.append({"in": inp, **run(lambda: [dump_ball(b) for b in layouts.generate_layout(
            bp, table, ballset=None if ballset is None else get_ballset(ballset),
            ball_params=params_for(pname), spacing_factor=spacing, seed=seed).values()])})

    for bp_name, bp in blueprint_cases():
        for spacing in (1e-3, 0.1):
            for seed in (None, 42):
                add(bp_name, bp, TableName.SEVEN_FOOT_SHOWOOD, "default", None, spacing, seed)
        add(bp_name, bp, TableName.SNOOKER_GENERIC, "snooker", "generic_snooker", 0.0, 3)
        add(bp_name, bp, TableName.BILLIARD_WIP, "billiard", "billiard", 0.05, None)
    for seed in (0, 1, 2, 3, 4, 5, 2**32 - 1, 2**32, -1, 2**40, 12345678901):
        add("two_ball_left", blueprint_cases()[0][1], TableName.SEVEN_FOOT_SHOWOOD, "r03", None, 0.1, seed)
    for table_name in table_names:
        table = c.table_by_name(table_name)
        for game in c.GAMES:
            bp = rack_blueprint(game, table)
            add(f"rack_{c.game_slug(game)}", bp, table_name, "default", None, 1e-3, 21)
    for spacing in (-0.5, 1.0, 1e-9, 0.5):
        add("two_ball_left", blueprint_cases()[0][1], TableName.SEVEN_FOOT_SHOWOOD, "default", None, spacing, 8)
    write(out, "generate_layout", "layouts.generate_layout", cases,
          "random.choice sorted (the port's order); out = balls in dict order with orientation; "
          "when seed is null the global generators were seeded with global_seed")


def gen_wiggle(out: Path) -> None:
    cases = []
    for seed in (0, 1, 2, 42, 1000, 2**32 - 1):
        for (x, y, spacer) in ((0.0, 0.0, 0.0), (1.0, 2.0, 0.001), (0.5, 1.5, 0.0285), (-3.0, 7.25, 1.0),
                               (1e6, -1e6, 1e-3), (0.25, 0.25, -0.01)):
            inp = {"seed": seed, "x": x, "y": y, "spacer": spacer}
            cases.append({"in": inp, **run(lambda: list(layouts._wiggle(x, y, spacer)), seed)})
    write(out, "wiggle", "layouts._wiggle", cases, "np.random.seed(seed) then _wiggle; two numpy draws")


def gen_jump_eval(out: Path) -> None:
    cases = []

    def tr(spec: list[Any]) -> list[Any]:
        res: list[Any] = []
        for item in spec:
            res.append(Dir(item) if isinstance(item, str) else item)
        return res

    specs = [
        ["left", "left", "up"],
        [],
        ["upleft", "upright", "downleft", "downright"],
        [0.0, math.pi / 2, math.pi, 3 * math.pi / 2, 2 * math.pi],
        [1e10, -1e10, 1e15],
        [0.5235987755982988, "right", 1.0471975511965976],
        [float("nan")],
        ["left", float("nan")],
        [math.pi / 6] * 5 + ["up"] * 3,
    ]
    for spec in specs:
        for radius in (0.028575, 0.0, -0.03, 1e-300, 1e300, float("nan")):
            t = tr(spec)
            inp = {"translations": [enc_translation(x) for x in t], "R": radius}
            cases.append({"in": inp, **run(lambda: list(Jump.eval(t, radius)), None, record_streams=False)})
    for jump, q in (("LEFT", -1), ("RIGHT", 0), ("UPLEFT", -5), ("DOWNRIGHT", 0)):
        t = getattr(Jump, jump)(q)
        inp = {"jump": jump, "quantity": q, "translations": [enc_translation(x) for x in t]}
        cases.append({"in": inp, "out": [enc_translation(x) for x in t]})
    for deg in (0.0, 1e-9, 45.0, 89.99999, 180.0, 359.9, 720.0, -720.0, 1e6, float("inf"), float("nan")):
        t = Jump.ANGLE(deg, 1)
        inp = {"degrees": deg}
        cases.append({"in": inp, "out": [enc_translation(x) for x in t]})
    write(out, "jump_eval", "Jump.eval / Jump.ANGLE / quantities", cases,
          "rows with 'translations' in the input evaluate Jump.eval; rows with 'jump' or 'degrees' list the "
          "translations a constructor returns; no streams")


def generate(out: Path) -> None:
    gen_racks(out)
    gen_rack_functions(out)
    gen_generate_layout(out)
    gen_wiggle(out)
    gen_jump_eval(out)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
