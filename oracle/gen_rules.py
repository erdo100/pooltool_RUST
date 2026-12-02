"""Ruleset sequences -> fixtures/rules/<game>/seq_*.json.

Every sequence plays a fresh game (two players "Player 1", "Player 2") shot by shot. Per shot the
file stores what the ruleset was given (a simulated or synthetic shot) and what it produced. A Rust test
replays the same shots through its ruleset and compares the outputs.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import attrs
import common as c
import numpy as np

import pooltool as pt
import pooltool.constants as const
from gen_simulation import aim_random, pot_or_aim, rack_system
from pooltool.events.factory import (
    ball_ball_collision,
    ball_circular_cushion_collision,
    ball_linear_cushion_collision,
    ball_pocket_collision,
)
from pooltool.game.datatypes import GameType
from pooltool.ruleset.datatypes import BallInHandOptions, Player, Ruleset

SUB = "rules"
SIM_SEQUENCES = 3
SIM_SHOTS = 12
SYN_SEQUENCES = 4
SYN_SHOTS = 24


def state_xyzs(ball: Any) -> dict[str, Any]:
    return {"xyz": ball.state.rvw[0].tolist(), "s": int(ball.state.s)}


def hist_state(state: Any) -> dict[str, Any]:
    return {"xyz": state.rvw[0].tolist(), "s": int(state.s)}


def dump_shot_input(shot: Any, table_name: str) -> dict[str, Any]:
    return {
        "table": table_name,
        "cue": {"cue_ball_id": shot.cue.cue_ball_id, "V0": float(shot.cue.V0), "phi": float(shot.cue.phi),
                "theta": float(shot.cue.theta), "a": float(shot.cue.a), "b": float(shot.cue.b)},
        "balls": [
            {"id": b.id, "R": float(b.params.R), "history_len": len(b.history),
             "first": hist_state(b.history[0]), "last": hist_state(b.history[-1])}
            for b in shot.balls.values()
        ],
        "events": [c.dump_event_brief(e) for e in shot.events],
        "simulated": bool(shot.simulated),
    }


def dump_game(game: Ruleset) -> dict[str, Any]:
    out: dict[str, Any] = {}
    for k, v in vars(game).items():
        if k in ("log", "shot_info"):
            continue
        if k == "players":
            out[k] = [p.name for p in v]
        elif k == "score":
            out[k] = {str(a): int(b) for a, b in sorted(v.items())}
        else:
            try:
                out[k] = c.to_data(v)
            except TypeError:
                out[k] = repr(v)
    return out


def dump_info(info: Any) -> dict[str, Any]:
    return {"player": info.player.name, "legal": info.legal, "reason": info.reason, "turn_over": info.turn_over,
            "game_over": info.game_over, "winner": None if info.winner is None else info.winner.name,
            "score": {str(a): int(b) for a, b in sorted(info.score.items())}, "rerack": info.rerack}


def log_msgs(game: Ruleset) -> list[dict[str, Any]]:
    return [{"msg": m["msg"], "sentiment": m["sentiment"], "quiet": m["quiet"]} for m in game.log.msgs]


def place_cue_ball(system: Any, constraints: Any, rng: np.random.Generator) -> bool:
    """Ball in hand: put the cue ball at a random free spot (behind the head string if required)."""
    if constraints.ball_in_hand == BallInHandOptions.NONE:
        return False
    cue = system.balls[system.cue.cue_ball_id]
    R = cue.params.R
    others = [b for b in system.balls.values() if b is not cue and b.state.s in const.on_table]
    for _ in range(500):
        y_hi = system.table.l / 4 if constraints.ball_in_hand == BallInHandOptions.BEHIND_LINE else system.table.l - R
        p = np.array([rng.uniform(R, system.table.w - R), rng.uniform(R, y_hi)])
        if all(np.linalg.norm(p - b.state.rvw[0, :2]) > 2.2 * R for b in others):
            cue.state.rvw[0] = [p[0], p[1], R]
            cue.state.rvw[1:] = 0.0
            cue.state.s = const.stationary
            return True
    return False


def set_calls(game: Ruleset, system: Any, rng: np.random.Generator) -> None:
    sc = game.shot_constraints
    if not sc.call_shot or not system.table.has_pockets:
        return
    pool = [b for b in sc.hittable if b in system.balls and system.balls[b].state.s in const.on_table]
    if not pool:
        pool = [b for b in system.balls if b != system.cue.cue_ball_id and system.balls[b].state.s in const.on_table]
    if not pool:
        return
    sc.ball_call = str(rng.choice(pool))
    sc.pocket_call = str(rng.choice(list(system.table.pockets)))


def run_step(game: Ruleset, shot: Any, table_name: str, extra: dict[str, Any], before_calls: dict[str, Any]) -> dict[str, Any]:
    inp = dump_shot_input(shot, table_name)
    game.process_and_advance(shot)
    res = {
        "source": extra["source"], "note": extra.get("note", ""),
        "constraints_before": before_calls,
        "shot": inp,
        "shot_info": dump_info(game.shot_info),
        "game_after": dump_game(game),
        "cue_ball_id_after": shot.cue.cue_ball_id,
        "balls_after": {b.id: state_xyzs(b) for b in shot.balls.values()},
        "log": log_msgs(game),
    }
    return res


def constraints_dump(game: Ruleset) -> dict[str, Any]:
    return c.to_data(game.shot_constraints)


# ----------------------------------------------------------------------------- sequences


def simulated_sequence(game_type: GameType, idx: int) -> dict[str, Any]:
    sid = f"{c.game_slug(game_type)}/sim_{idx:02d}"
    rng = c.rng_for(sid)
    seed = c.seed_for(sid)
    system, table_name = rack_system(game_type, seed)
    game = pt.get_ruleset(game_type)()
    game.players = [Player("Player 1"), Player("Player 2")]
    system.cue.cue_ball_id = game.shot_constraints.cueball(system.balls)
    steps = []
    for n in range(SIM_SHOTS):
        place_cue_ball(system, game.shot_constraints, rng)
        set_calls(game, system, rng)
        sc = game.shot_constraints
        if n == 0:
            target = min((b for b in system.balls if b != system.cue.cue_ball_id),
                         key=lambda b: float(np.linalg.norm(system.balls[b].xyz - system.balls[system.cue.cue_ball_id].xyz)))
            phi = pt.aim.at_ball(system, target)
            system.strike(V0=float(rng.uniform(5, 8)) if game_type in (GameType.EIGHTBALL, GameType.NINEBALL, GameType.SNOOKER)
                          else float(rng.uniform(2.5, 4.5)), phi=float(phi), a=0.0, b=0.0)
            how = f"break aimed at {target}"
        else:
            mode = int(rng.integers(0, 3))
            if mode == 0:
                how = "pot attempt: " + pot_or_aim(system, rng, 2.0, 6.5)
            elif mode == 1 and sc.hittable:
                bid = str(rng.choice([b for b in sc.hittable if b in system.balls and system.balls[b].state.s in const.on_table] or list(sc.hittable)))
                phi = pt.aim.at_ball(system, bid) if bid in system.balls else float(rng.uniform(0, 360))
                system.strike(V0=float(rng.uniform(1.5, 6.5)), phi=float(phi), a=float(rng.uniform(-0.3, 0.3)), b=float(rng.uniform(-0.3, 0.3)))
                how = f"aimed at legal target {bid}"
            else:
                how = "random: " + aim_random(system, rng, 1.5, 7.0)
        before = {"constraints": constraints_dump(game), "cue": {"V0": system.cue.V0, "phi": system.cue.phi, "a": system.cue.a, "b": system.cue.b,
                                                           "cue_ball_id": system.cue.cue_ball_id}}
        shot = pt.simulate(system, max_events=4000)
        steps.append(run_step(game, shot, table_name, {"source": "simulated", "note": how}, before))
        if game.shot_info.game_over:
            break
        system = shot.copy()
        system.reset_history()
        system.cue.reset_state()
        system.cue.cue_ball_id = shot.cue.cue_ball_id
    return {"meta": {"id": sid, "game": game_type.value, "table": table_name, "kind": "simulated", "seed": seed,
                     "players": ["Player 1", "Player 2"], "n_shots": len(steps)}, "steps": steps}


def synthetic_shot(system: Any, rng: np.random.Generator, game: Ruleset) -> tuple[Any, str]:
    """Hand-built events and end states (no physics), in the spirit of tests/ruleset/_helpers.py."""
    on = [b for b in system.balls.values() if b.state.s in const.on_table]
    cue_id = system.cue.cue_ball_id
    others = [b.id for b in on if b.id != cue_id]
    pockets = list(system.table.pockets.values())
    linear = list(system.table.cushion_segments.linear.values())
    circ = list(system.table.cushion_segments.circular.values())
    system.reset_history()
    for b in system.balls.values():
        b.history.add(b.state)
    events = []
    t = 0.0
    note = []
    cue_ball = system.balls[cue_id]
    # first contact
    first = None
    if others and rng.random() < 0.9:
        sc = game.shot_constraints
        legal = [b for b in sc.hittable if b in others]
        first = str(rng.choice(legal)) if legal and rng.random() < 0.6 else str(rng.choice(others))
        t += float(rng.uniform(0.05, 0.4))
        events.append(ball_ball_collision(cue_ball, system.balls[first], t))
        note.append(f"cue hits {first} first")
    else:
        note.append("cue hits nothing")
    # rails
    def rail(bid: str) -> None:
        nonlocal t
        t += float(rng.uniform(0.01, 0.3))
        if linear and (not circ or rng.random() < 0.85):
            events.append(ball_linear_cushion_collision(system.balls[bid], linear[int(rng.integers(0, len(linear)))], t))
        elif circ:
            events.append(ball_circular_cushion_collision(system.balls[bid], circ[int(rng.integers(0, len(circ)))], t))

    n_rails = int(rng.choice([0, 1, 2, 3, 4, 5], p=[0.2, 0.2, 0.2, 0.15, 0.15, 0.1]))
    movers = [cue_id] + ([first] if first else [])
    for _ in range(n_rails):
        rail(str(rng.choice(movers)))
        note.append("rail")
    # carom games: the cue ball may touch a second object ball after the rails
    if first and len(others) >= 2 and rng.random() < 0.55:
        second = str(rng.choice([b for b in others if b != first]))
        t += float(rng.uniform(0.05, 0.4))
        events.append(ball_ball_collision(cue_ball, system.balls[second], t))
        note.append(f"cue hits {second} second")
    # extra ball-ball hits
    for _ in range(int(rng.choice([0, 0, 1, 2]))):
        if len(others) >= 2:
            a, b = rng.choice(others, size=2, replace=False)
            t += float(rng.uniform(0.01, 0.3))
            events.append(ball_ball_collision(system.balls[str(a)], system.balls[str(b)], t))
    # pockets
    if pockets:
        candidates = others + ([cue_id] if rng.random() < 0.12 else [])
        for bid in candidates:
            if rng.random() < (0.12 if bid != cue_id else 1.0):
                pk = pockets[int(rng.integers(0, len(pockets)))]
                t += float(rng.uniform(0.01, 0.3))
                events.append(ball_pocket_collision(system.balls[bid], pk, t))
                system.balls[bid].state.s = const.pocketed
                note.append(f"{bid} pocketed")
    # three-cushion style: make plenty of rails sometimes for the carom games
    system.events.extend(sorted(events, key=lambda e: e.time))
    for b in system.balls.values():
        b.history.add(b.state)
    return system, "; ".join(note)


def synthetic_sequence(game_type: GameType, idx: int) -> dict[str, Any]:
    sid = f"{c.game_slug(game_type)}/syn_{idx:02d}"
    rng = c.rng_for(sid)
    seed = c.seed_for(sid)
    system, table_name = rack_system(game_type, seed)
    game = pt.get_ruleset(game_type)()
    game.players = [Player("Player 1"), Player("Player 2")]
    system.cue.cue_ball_id = game.shot_constraints.cueball(system.balls)
    steps = []
    for n in range(SYN_SHOTS):
        place_cue_ball(system, game.shot_constraints, rng)
        set_calls(game, system, rng)
        before = {"constraints": constraints_dump(game), "cue": {"cue_ball_id": system.cue.cue_ball_id}}
        shot, how = synthetic_shot(system, rng, game)
        steps.append(run_step(game, shot, table_name, {"source": "synthetic", "note": how}, before))
        if game.shot_info.game_over:
            break
        system = shot.copy()
        system.reset_history()
        system.cue.cue_ball_id = shot.cue.cue_ball_id
        # shuffle the balls that are still on the table, as a real game would between shots
        movable = [b.id for b in system.balls.values() if b.state.s in const.on_table]
        if rng.random() < 0.7 and len(movable) > 1:
            system.randomize_positions(movable, niter=500)
    return {"meta": {"id": sid, "game": game_type.value, "table": table_name, "kind": "synthetic", "seed": seed,
                     "players": ["Player 1", "Player 2"], "n_shots": len(steps)}, "steps": steps}


def generate(out: Path) -> None:
    index = []
    for game_type in c.GAMES:
        for i in range(SIM_SEQUENCES):
            rec = simulated_sequence(game_type, i)
            path = out / SUB / f"{rec['meta']['id']}.json"
            c.write_json(path, rec)
            index.append({"id": rec["meta"]["id"], "file": f"{rec['meta']['id']}.json", "bytes": path.stat().st_size,
                          "n_shots": rec["meta"]["n_shots"], "kind": "simulated"})
        for i in range(SYN_SEQUENCES):
            rec = synthetic_sequence(game_type, i)
            path = out / SUB / f"{rec['meta']['id']}.json"
            c.write_json(path, rec)
            index.append({"id": rec["meta"]["id"], "file": f"{rec['meta']['id']}.json", "bytes": path.stat().st_size,
                          "n_shots": rec["meta"]["n_shots"], "kind": "synthetic"})
        c.say(f"  rules/{c.game_slug(game_type)} done")
    # ruleless mode
    for game_type in (GameType.EIGHTBALL,):
        sid = "sandbox/syn_00"
        rng = c.rng_for(sid)
        system, table_name = rack_system(game_type, c.seed_for(sid))
        game = pt.get_ruleset(game_type, enforce_rules=False)()
        game.players = [Player("Player 1"), Player("Player 2")]
        steps = []
        for n in range(12):
            before = {"constraints": constraints_dump(game), "cue": {"cue_ball_id": system.cue.cue_ball_id}}
            shot, how = synthetic_shot(system, rng, game)
            steps.append(run_step(game, shot, table_name, {"source": "synthetic", "note": how}, before))
            system = shot.copy()
            system.reset_history()
        path = out / SUB / f"{sid}.json"
        c.write_json(path, {"meta": {"id": sid, "game": "ruleless (get_ruleset(game, enforce_rules=False))",
                                     "table": table_name, "kind": "synthetic", "players": ["Player 1", "Player 2"],
                                     "n_shots": len(steps)}, "steps": steps})
        index.append({"id": sid, "file": f"{sid}.json", "bytes": path.stat().st_size, "n_shots": len(steps), "kind": "synthetic"})
    c.write_json(out / SUB / "index.json", {"sequences": index})
