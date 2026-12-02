"""Full simulations with stepwise-parity data -> fixtures/simulation/.

One msgpack file per shot (see fixtures/README.md, "simulation"). Files:

    simulation/<game>/default_NN.msgpack        default 2D physics, 10 shots per game
    simulation/<game>/3d_NN.msgpack             3D engine (cue elevation, jumps), 3 shots per game
    simulation/models/<slot>__<model>__<k>.msgpack   one non-default resolver slot, 5 shots each
    simulation/index.json                       list of all shots with sizes and event counts
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import common as c
import attrs
import numpy as np

import pooltool as pt
import pooltool.constants as const
import pooltool.physics as ph
from pooltool.evolution.engine import SimulationEngine
from pooltool.evolution.event_based.cache import CollisionCache, TransitionCache
from pooltool.evolution.event_based.detect import EventDetector
from pooltool.game.datatypes import GameType
from pooltool.objects import BallParams, Cue, Table
from pooltool.physics.resolve.ball_ball.friction import (
    AlciatoreBallBallFriction,
    AverageBallBallFriction,
)
from pooltool.physics.resolve.resolver import (
    Resolver,
    default_resolver,
    default_resolver_3d,
)
from pooltool.serialize import SerializeFormat, conversion
from pooltool.system.datatypes import System

SUB = "simulation"
N_DEFAULT = 10
N_3D = 3
N_MODEL = 5
MAX_EVENTS = 4000


# ------------------------------------------------------------------------------ helpers


def dump_resolver(resolver: Resolver) -> dict[str, Any]:
    return c.to_data(conversion[SerializeFormat.JSON].unstructure(resolver))


def agent_object(agent: Any, obj: Any) -> Any:
    """Slim dump of an agent state (static table geometry is not repeated)."""
    if obj is None:
        return None
    t = agent.agent_type.value
    if t == "ball":
        return {"rvw": obj.state.rvw.tolist(), "s": int(obj.state.s), "t": float(obj.state.t)}
    if t == "cue":
        return c.to_data(obj)
    if t == "pocket":
        return {"contains": sorted(obj.contains)}
    return None


def slim_event(event: Any) -> dict[str, Any]:
    return {
        "event_type": event.event_type.value,
        "time": float(event.time),
        "agents": [
            {
                "id": a.id,
                "agent_type": a.agent_type.value,
                "initial": agent_object(a, a.initial),
                "final": agent_object(a, a.final),
            }
            for a in event.agents
        ],
    }


def table_name_of(table: Table) -> str:
    for n in c.TableName:
        if c.dump_table(c.table_by_name(n)) == c.dump_table(table):
            return n.value
    raise ValueError("table is not a prebuilt table")


def input_of(system: System, table_name: str) -> dict[str, Any]:
    return {
        "cue": c.dump_cue(system.cue),
        "table": {"name": table_name, "table_type": system.table.table_type.value},
        "balls": [c.dump_ball(b) for b in system.balls.values()],
        "t": float(system.t),
    }


def fresh_next_events(shot: System, engine: SimulationEngine) -> list[Any]:
    """For every event index k: the detector result on a fresh cache from the state after event k."""
    det = engine.detector
    out: list[Any] = []
    n = len(shot.events)
    for k in range(n):
        probe = shot.copy()
        for ball in probe.balls.values():
            ball.state = shot.balls[ball.id].history[k].copy()
        probe.t = shot.events[k].time
        ev = det.get_next_event(
            probe,
            transition_cache=TransitionCache.create(probe),
            collision_cache=CollisionCache.create(),
        )
        out.append(c.dump_event_brief(ev))
    return out


def run_scenario(
    sid: str,
    description: str,
    system: System,
    engine: SimulationEngine,
    table_name: str,
    seed: int,
    extra_meta: dict[str, Any] | None = None,
) -> dict[str, Any]:
    inp = input_of(system, table_name)
    shot = pt.simulate(system, engine=engine, max_events=MAX_EVENTS)
    n = len(shot.events)
    ids = list(shot.balls)
    events = [slim_event(e) for e in shot.events]
    states = [
        [
            {"rvw": shot.balls[i].history[k].rvw.tolist(), "s": int(shot.balls[i].history[k].s),
             "t": float(shot.balls[i].history[k].t)}
            for i in ids
        ]
        for k in range(n)
    ]
    fresh = fresh_next_events(shot, engine)
    meta = {
        "id": sid,
        "description": description,
        "seed": seed,
        "engine": {"is_3d": engine.is_3d, "resolver": dump_resolver(engine.resolver)},
        "n_events": n,
        "ball_order": ids,
        "final_t": float(shot.t),
    }
    meta.update(extra_meta or {})
    return {"meta": meta, "input": inp, "events": events, "states": states, "fresh_next": fresh, "_shot": shot}


def rack_system(game: GameType, seed: int) -> tuple[System, str]:
    c.seed_globals(seed)
    table = Table.from_game_type(game)
    balls = pt.get_rack(game, table, ball_params=None, ballset=None, spacing_factor=1e-3)
    cue = Cue.from_game_type(game)
    ruleset = pt.get_ruleset(game)()
    cue.cue_ball_id = ruleset.shot_constraints.cueball(balls)
    return System(cue=cue, table=table, balls=balls), c.GAME_TABLE[game].value


def aim_random(system: System, rng: np.random.Generator, v_lo: float, v_hi: float,
               allow_spin: bool = True, theta: float = 0.0) -> str:
    cue_id = system.cue.cue_ball_id
    others = [b for b in system.balls if b != cue_id]
    target = str(rng.choice(others))
    cut = float(rng.uniform(-40, 40))
    try:
        phi = pt.aim.at_ball(system, target, cut=cut)
    except Exception:  # noqa: BLE001
        phi = pt.aim.at_ball(system, target)
    a = float(rng.uniform(-0.5, 0.5)) if allow_spin else 0.0
    b = float(rng.uniform(-0.5, 0.5)) if allow_spin else 0.0
    system.strike(V0=float(rng.uniform(v_lo, v_hi)), phi=float(phi), theta=theta, a=a, b=b)
    return target


def pot_or_aim(system: System, rng: np.random.Generator, v_lo: float, v_hi: float,
               theta: float = 0.0) -> str:
    """Try to pot a random object ball (pocket tables); otherwise aim at one."""
    from pooltool.ai.pot.core import calc_potting_angle, pick_easiest_pot

    cue_id = system.cue.cue_ball_id
    if system.table.has_pockets:
        others = [b for b in system.balls if b != cue_id]
        for bid in rng.permutation(others):
            ball = system.balls[str(bid)]
            try:
                pocket = pick_easiest_pot(system, ball)
                if pocket is None:
                    continue
                phi = calc_potting_angle(system.balls[cue_id], ball, system.table, pocket)
            except Exception:  # noqa: BLE001
                continue
            system.strike(V0=float(rng.uniform(v_lo, v_hi)), phi=float(phi), theta=theta,
                          a=float(rng.uniform(-0.2, 0.2)), b=float(rng.uniform(-0.3, 0.3)))
            return f"{bid} (pot attempt, pocket {pocket.id})"
    return aim_random(system, rng, v_lo, v_hi, theta=theta)


def small_scene(rng: np.random.Generator, game: GameType, n_balls: int) -> tuple[System, str]:
    tname = c.GAME_TABLE[game]
    table = c.table_by_name(tname)
    params = BallParams.default(game)
    xy = c.random_positions(rng, table, n_balls, params.R, margin=0.03)
    ids = ["cue"] + [str(i) for i in range(1, n_balls)]
    balls = {i: pt.Ball.create(i, xy=tuple(p), **attrs.asdict(params)) for i, p in zip(ids, xy)}
    cue = Cue.from_game_type(game)
    cue.cue_ball_id = "cue"
    return System(cue=cue, table=table, balls=balls), tname.value


# ------------------------------------------------------------------------------ scenarios


def default_scenarios() -> list[tuple[str, str, Any]]:
    """(relative path, description, builder) ; builder() -> (system, engine, table_name, seed)"""
    out = []
    for game in c.GAMES:
        slug = c.game_slug(game)
        for k in range(N_DEFAULT):
            sid = f"{slug}/default_{k:02d}"

            def build(game=game, k=k, sid=sid):
                seed = c.seed_for(sid)
                rng = c.rng_for(sid)
                system, tname = rack_system(game, seed)
                engine = SimulationEngine()
                if k == 0:
                    target = min((b for b in system.balls if b != system.cue.cue_ball_id),
                                 key=lambda b: float(np.linalg.norm(
                                     system.balls[b].xyz - system.balls[system.cue.cue_ball_id].xyz)))
                    phi = pt.aim.at_ball(system, target)
                    v0 = 3.5 if game in (GameType.THREECUSHION, GameType.SUMTOTHREE) else 7.5
                    system.strike(V0=v0, phi=float(phi), a=0.0, b=0.0)
                    desc = f"break from the rack, aimed at ball {target}, V0={v0}"
                else:
                    system.randomize_positions(
                        [b for b in system.balls], niter=1000)
                    if k % 3 == 2:
                        target = pot_or_aim(system, rng, 2.0, 6.0)
                    else:
                        target = aim_random(system, rng, 1.5, 7.0)
                    desc = f"random positions, aimed at ball {target}"
                return system, engine, tname, seed, desc
            out.append((sid, build))
    return out


def threed_scenarios() -> list[tuple[str, Any]]:
    out = []
    for game in c.GAMES:
        slug = c.game_slug(game)
        for k in range(N_3D):
            sid = f"{slug}/3d_{k:02d}"

            def build(game=game, k=k, sid=sid):
                seed = c.seed_for(sid)
                rng = c.rng_for(sid)
                system, tname = small_scene(rng, game, int(rng.integers(3, 7)))
                engine = SimulationEngine(is_3d=True, resolver=default_resolver_3d())
                theta = float(rng.uniform(15, 60))
                target = aim_random(system, rng, 2.0, 9.0, theta=theta)
                desc = f"3D engine, cue elevation theta={theta:.3f} deg, aimed at ball {target}"
                return system, engine, tname, seed, desc
            out.append((sid, build))
    return out


def pot_scenarios() -> list[tuple[str, Any]]:
    """Pot attempts on pocket tables (pockets, jaws, many cushion hits); 2D and 3D engines."""
    out = []
    for game in (GameType.EIGHTBALL, GameType.NINEBALL, GameType.SNOOKER):
        slug = c.game_slug(game)
        for k in range(8):
            sid = f"{slug}/pot_{k:02d}"

            def build(game=game, k=k, sid=sid):
                seed = c.seed_for(sid)
                rng = c.rng_for(sid)
                system, tname = small_scene(rng, game, int(rng.integers(3, 8)))
                is_3d = k >= 5
                engine = (SimulationEngine(is_3d=True, resolver=default_resolver_3d()) if is_3d
                          else SimulationEngine())
                theta = float(rng.uniform(0, 25)) if is_3d else 0.0
                target = pot_or_aim(system, rng, 3.5, 8.0, theta=theta)
                desc = f"pot attempt on ball {target} ({'3D' if is_3d else '2D'} engine, theta={theta:.3f})"
                return system, engine, tname, seed, desc
            out.append((sid, build))
    return out


def with_slot(resolver: Resolver, slot: str, obj: Any) -> Resolver:
    return attrs.evolve(resolver, **{slot: obj})


def model_variants() -> list[tuple[str, str, bool, Any]]:
    """(slot, label, is_3d, resolver) for every non-default strategy that a SimulationEngine accepts."""
    slots = {
        "ball_ball": ph.ball_ball_models,
        "ball_linear_cushion": ph.ball_lcushion_models,
        "ball_circular_cushion": ph.ball_ccushion_models,
        "ball_pocket": ph.ball_pocket_models,
        "stick_ball": ph.stick_ball_models,
        "ball_table": ph.ball_table_models,
        "ball_off_table": ph.ball_off_table_models,
        "transition": ph.ball_transition_models,
    }
    out = []
    for is_3d, base_f in ((False, default_resolver), (True, default_resolver_3d)):
        base = base_f()
        for slot, models in slots.items():
            current = getattr(base, slot)
            for model, cls in models.items():
                if model == current.model and not (slot == "ball_ball" and False):
                    continue
                inst = cls()
                resolver = with_slot(base, slot, inst)
                if not is_3d and slot in ("ball_table", "ball_off_table"):
                    continue  # no such events in a 2D engine
                try:
                    SimulationEngine(is_3d=is_3d, resolver=resolver)
                except Exception:  # noqa: BLE001
                    continue
                out.append((slot, model.value, is_3d, resolver))
    # parameter variants of default-dimension models
    variants = [
        ("ball_ball", "frictional_inelastic_2d_average_friction", False,
         with_slot(default_resolver(), "ball_ball",
                   cls_of("ball_ball", "frictional_inelastic_2d")(friction=AverageBallBallFriction()))),
        ("ball_ball", "frictional_mathavan_average_friction", False,
         with_slot(default_resolver(), "ball_ball",
                   cls_of("ball_ball", "frictional_mathavan")(friction=AverageBallBallFriction(), num_iterations=500))),
        ("ball_linear_cushion", "stronge_compliant_2d_omega_1_3", False,
         with_slot(with_slot(default_resolver(), "ball_linear_cushion",
                             cls_of("ball_linear_cushion", "stronge_compliant_2d")(omega_ratio=1.3)),
                   "ball_circular_cushion", cls_of("ball_circular_cushion", "stronge_compliant_2d")(omega_ratio=1.3))),
        ("ball_linear_cushion", "unrealistic_restitution", False,
         with_slot(with_slot(default_resolver(), "ball_linear_cushion",
                             cls_of("ball_linear_cushion", "unrealistic")(restitution=True)),
                   "ball_circular_cushion", cls_of("ball_circular_cushion", "unrealistic")(restitution=True))),
        ("stick_ball", "instantaneous_point_2d_throttles", False,
         with_slot(default_resolver(), "stick_ball",
                   cls_of("stick_ball", "instantaneous_point_2d")(english_throttle=0.5, squirt_throttle=1.5))),
        ("ball_table", "frictional_inelastic_min_bounce_0_02", True,
         with_slot(default_resolver_3d(), "ball_table",
                   cls_of("ball_table", "frictional_inelastic")(min_bounce_height=0.02))),
        ("ball_linear_cushion", "stronge_compliant_3d_omega_1_3", True,
         with_slot(with_slot(default_resolver_3d(), "ball_linear_cushion",
                             cls_of("ball_linear_cushion", "stronge_compliant_3d")(omega_ratio=1.3)),
                   "ball_circular_cushion", cls_of("ball_circular_cushion", "stronge_compliant_3d")(omega_ratio=1.3))),
    ]
    return out + variants


def cls_of(slot: str, model_value: str) -> Any:
    reg = {
        "ball_ball": ph.ball_ball_models, "ball_linear_cushion": ph.ball_lcushion_models,
        "ball_circular_cushion": ph.ball_ccushion_models, "stick_ball": ph.stick_ball_models,
        "ball_table": ph.ball_table_models,
    }[slot]
    for m, cls in reg.items():
        if m.value == model_value:
            return cls
    raise KeyError(model_value)


def model_scenarios() -> list[tuple[str, Any]]:
    out = []
    games = [GameType.EIGHTBALL, GameType.THREECUSHION, GameType.SNOOKER, GameType.NINEBALL]
    for vi, (slot, label, is_3d, resolver) in enumerate(model_variants()):
        dim = "3d" if is_3d else "2d"
        for k in range(N_MODEL):
            sid = f"models/{slot}__{label}__{dim}__{k}"

            def build(vi=vi, k=k, sid=sid, is_3d=is_3d, resolver=resolver, slot=slot, label=label):
                seed = c.seed_for(sid)
                rng = c.rng_for(sid)
                game = games[(vi + k) % len(games)]
                system, tname = small_scene(rng, game, int(rng.integers(3, 6)))
                engine = SimulationEngine(is_3d=is_3d, resolver=resolver)
                theta = float(rng.uniform(10, 50)) if is_3d else 0.0
                # make sure the slot under test gets exercised: strong, spinning shots
                target = (pot_or_aim(system, rng, 2.5, 7.0, theta=theta) if k % 2 == 0
                          else aim_random(system, rng, 2.5, 7.0, theta=theta))
                desc = f"{slot} = {label} ({'3D' if is_3d else '2D'} engine), game table {tname}, aimed at {target}"
                return system, engine, tname, seed, desc
            out.append((sid, build))
    return out


def generate(out: Path) -> None:
    index = []
    all_scen = default_scenarios() + threed_scenarios() + pot_scenarios() + model_scenarios()
    for sid, build in all_scen:
        system, engine, tname, seed, desc = build()
        rec = run_scenario(sid, desc, system, engine, tname, seed)
        shot = rec.pop("_shot")
        # golden files in pooltool's own serialization: every input system, a subset of simulated systems
        for ext in ("json", "msgpack"):
            if ext == "json" and not sid.endswith(("/default_00", "/default_01", "/3d_00", "/pot_00")):
                continue  # json only for a subset of the inputs (size budget); msgpack for all
            c.pt_save(out / "serialization/systems" / f"{sid}.input.{ext}", system.save)
            if sid.endswith(("/default_01", "/3d_00", "/pot_00")):
                c.pt_save(out / "serialization/systems" / f"{sid}.simulated.{ext}", shot.save)
        assert System.load(out / "serialization/systems" / f"{sid}.input.msgpack") == system
        path = out / SUB / f"{sid}.msgpack"
        c.write_msgpack(path, rec)
        counts: dict[str, int] = {}
        for e in rec["events"]:
            counts[e["event_type"]] = counts.get(e["event_type"], 0) + 1
        index.append({"id": sid, "file": f"{sid}.msgpack", "bytes": path.stat().st_size,
                      "n_events": rec["meta"]["n_events"], "is_3d": engine.is_3d, "event_counts": counts})
        c.say(f"  {sid}: {rec['meta']['n_events']} events, {path.stat().st_size} bytes")
    c.write_json(out / SUB / "index.json", {"shots": index})
