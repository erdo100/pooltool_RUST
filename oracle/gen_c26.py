"""Reference data of work package C26 (snooker) -> fixtures/c26/game_over.json.

``fixtures/rules/snooker`` has no frame-ending shot (the random sequences never reach the final
black), so this generator plays hand-built strokes on the final black, one fresh ``_Snooker`` game
per case, the way ``tests/ruleset/test_snooker.py`` builds them (every ball on its spot, the reds in
a row, the balls in ``down`` pocketed at the start, events and end states assembled, no physics).

Run it on its own (``.\\oracle\\run.ps1 oracle\\gen_c26.py [--out DIR]``); ``generate(out)`` has the
signature of the other generators.

File layout: ``{"meta": {...}, "cases": [case]}``; a case is

* ``name``, ``note``
* ``initial``: ``players``, ``score`` (name -> int), ``phase``, ``constraints`` (``ShotConstraints``)
* ``shot``: the stroke in the format of ``fixtures/rules`` (``table``, ``cue``, ``balls`` with ``first``
  and ``last``, ``events``)
* ``error``: the exception class name if ``process_and_advance`` raised, else absent
* ``shot_info``: ``ShotInfo`` after ``process_shot`` (present also when the respotting raised)
* ``game_after``, ``cue_ball_id_after``, ``balls_after``, ``log``: as in ``fixtures/rules`` (``game_after``,
  ``balls_after`` and ``cue_ball_id_after`` only without error; ``log`` always)
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import common as c  # isolation check first
import gen_rules as g

import pooltool.constants as const
from pooltool.events.factory import (
    ball_ball_collision,
    ball_linear_cushion_collision,
    ball_off_table_collision,
    ball_pocket_collision,
)
from pooltool.objects import Ball, Cue, Table
from pooltool.objects.table.datatypes import TableType
from pooltool.ruleset.datatypes import BallInHandOptions, Player, ShotConstraints
from pooltool.ruleset.snooker.balls import BallGroup
from pooltool.ruleset.snooker.core import _Snooker
from pooltool.ruleset.snooker.utils import GamePhase, spot_of
from pooltool.system.datatypes import System

SUB = "c26"
SNOOKER = Table.default(TableType.SNOOKER)
POCKET_TABLE = Table.default()
L = SNOOKER.l
REDS = BallGroup.REDS.balls
COLOURS = BallGroup.COLORS.balls


def frame(down: tuple[str, ...] = (), **positions: tuple[float, float]) -> System:
    balls = {}
    for i, red in enumerate(REDS):
        balls[red] = Ball.create(red, xy=(0.1 + 0.11 * i, 0.65 * L))
    for colour in (*COLOURS, "white"):
        balls[colour] = Ball.create(colour, xy=(0.0, 0.0))
    shot = System(cue=Cue(cue_ball_id="white"), table=SNOOKER, balls=balls)
    for colour in (*COLOURS, "white"):
        balls[colour].state.rvw[0, :2] = spot_of(shot, colour)
    for ball_id, xy in positions.items():
        balls[ball_id].state.rvw[0, :2] = xy
    for ball_id in down:
        balls[ball_id].state.s = const.pocketed
    for ball in balls.values():
        ball.history.add(ball.state)
    return shot


def hit(shot: System, a: str, b: str, t: float) -> None:
    shot.events.append(ball_ball_collision(shot.balls[a], shot.balls[b], t))


def rail(shot: System, ball_id: str, t: float) -> None:
    cushion = POCKET_TABLE.cushion_segments.linear["3"]
    shot.events.append(ball_linear_cushion_collision(shot.balls[ball_id], cushion, t))


def pocket(shot: System, ball_id: str, t: float) -> None:
    shot.events.append(ball_pocket_collision(shot.balls[ball_id], POCKET_TABLE.pockets["lb"], t))
    shot.balls[ball_id].state.s = const.pocketed


def off_table(shot: System, ball_id: str, t: float) -> None:
    shot.events.append(ball_off_table_collision(shot.balls[ball_id], t))
    shot.balls[ball_id].state.s = const.off_table


def on_colour(colour: str, score: dict[str, int]) -> _Snooker:
    game = _Snooker(players=[Player("A"), Player("B")])
    game.phase = GamePhase.SEQUENTIAL
    game.shot_constraints = ShotConstraints(
        ball_in_hand=BallInHandOptions.NONE,
        movable=[],
        cueable=["white"],
        hittable=(colour,),
        call_shot=True,
        ball_call=colour,
        pocket_call="lb",
    )
    for name, points in score.items():
        game.score[name] = points
    return game


FINAL = (*REDS, "yellow", "green", "brown", "blue", "pink")


def case(name: str, note: str, score: dict[str, int], build: Any) -> dict[str, Any]:
    game = on_colour("black", score)
    shot = build()
    for ball in shot.balls.values():
        ball.history.add(ball.state)
    initial = {
        "players": [p.name for p in game.players],
        "score": dict(score),
        "phase": str(game.phase),
        "constraints": c.to_data(game.shot_constraints),
    }
    inp = g.dump_shot_input(shot, "Generic Snooker")
    row: dict[str, Any] = {"name": name, "note": note, "initial": initial, "shot": inp}
    try:
        game.process_and_advance(shot)
    except Exception as e:  # noqa: BLE001
        row["error"] = type(e).__name__
        row["shot_info"] = g.dump_info(game.shot_info)
    else:
        row["shot_info"] = g.dump_info(game.shot_info)
        row["game_after"] = g.dump_game(game)
        row["cue_ball_id_after"] = shot.cue.cue_ball_id
        row["balls_after"] = {b.id: g.state_xyzs(b) for b in shot.balls.values()}
    row["log"] = g.log_msgs(game)
    return row


def no_ball() -> System:
    return frame(FINAL)


def miss_black() -> System:
    shot = frame(FINAL)
    hit(shot, "white", "black", 0.1)
    rail(shot, "black", 0.3)
    return shot


def pot_black() -> System:
    shot = frame(FINAL)
    hit(shot, "white", "black", 0.1)
    pocket(shot, "black", 0.2)
    return shot


def scratch_on_black() -> System:
    shot = frame(FINAL)
    hit(shot, "white", "black", 0.1)
    pocket(shot, "white", 0.3)
    return shot


def pot_black_and_scratch() -> System:
    shot = frame(FINAL)
    hit(shot, "white", "black", 0.1)
    pocket(shot, "black", 0.2)
    pocket(shot, "white", 0.4)
    return shot


def black_off_table() -> System:
    shot = frame(FINAL)
    hit(shot, "white", "black", 0.1)
    off_table(shot, "black", 0.3)
    return shot


def generate(out: Path) -> None:
    cases = [
        case("foul_tie", "no ball contacted on the final black, scores level afterwards (7 for B)",
             {"A": 7, "B": 0}, no_ball),
        case("foul_a_wins", "no ball contacted, A far ahead", {"A": 20, "B": 7}, no_ball),
        case("foul_b_wins", "no ball contacted, B ahead already", {"A": 3, "B": 10}, no_ball),
        case("foul_no_score_yet", "no ball contacted, nobody scored: B 7 is the top score", {}, no_ball),
        case("miss_continues", "black hit, not potted: legal, turn over, game goes on",
             {"A": 3, "B": 10}, miss_black),
        case("scratch_on_black", "cue ball pocketed after hitting the black: foul 7, frame over",
             {"A": 5, "B": 5}, scratch_on_black),
        case("pot_black_legal", "black potted legally: the frame ends, but respot_balls raises (min of [])",
             {"A": 20, "B": 7}, pot_black),
        case("pot_black_and_scratch", "black potted and cue ball pocketed: foul, respot_balls raises",
             {"A": 0, "B": 0}, pot_black_and_scratch),
        case("black_forced_off", "black forced off the table: foul 7, frame over, black respotted",
             {"A": 7, "B": 0}, black_off_table),
    ]
    meta = {
        "function": "_Snooker.process_and_advance (final black)",
        "note": "see the module docstring of oracle/gen_c26.py",
        "n_cases": len(cases),
        "n_errors": sum(1 for r in cases if "error" in r),
    }
    c.write_table(out / SUB / "game_over.json", meta, cases)
    c.say(f"  {SUB}/game_over: {len(cases)} cases ({meta['n_errors']} errors)")


def main() -> None:
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
