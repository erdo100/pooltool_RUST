"""Objects, registries, events, AI -> fixtures/unit/objects, unit/events, unit/ai, unit/registry."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import attrs
import common as c
import numpy as np

import pooltool as pt
import pooltool.ai.aim as aim
import pooltool.constants as const
import pooltool.ai.pot.core as pot
import pooltool.events as ev
import pooltool.physics as ph
from pooltool.events import EventType
from pooltool.game.datatypes import GameType
from pooltool.objects import (
    BallParams,
    Cue,
    CueSpecs,
    PrebuiltBallParams,
    PrebuiltCueSpecs,
    Table,
    TableType,
    get_ballset,
    get_ballset_names,
)
from pooltool.objects.table.collection import TABLE_SPECS, TableName, default_specs_from_game_type
from pooltool.objects.table.collection import default_specs_from_table_type
from pooltool.physics.resolve.resolver import default_resolver, default_resolver_3d
from pooltool.serialize import SerializeFormat, conversion

A = np.asarray


def generate(out: Path) -> None:
    rng = c.rng_for("objects")

    # ------------------------------------------------------------------ constants & enums
    c.write_json(out / "unit/registry/constants.json", {
        "EPS": const.EPS, "MIN_DIST": const.MIN_DIST,
        "states": {str(k): v for k, v in const.state_dict.items()},
        "on_table": sorted(const.on_table), "nontranslating": sorted(const.nontranslating),
        "out_of_play": sorted(const.out_of_play), "energetic": sorted(const.energetic),
        "game_types": {g.name: g.value for g in GameType},
        "table_types": {t.name: t.value for t in TableType},
        "table_names": {t.name: t.value for t in TableName},
        "event_types": {t.name: t.value for t in EventType},
        "event_type_flags": {t.value: {"is_collision": t.is_collision(), "is_transition": t.is_transition(),
                                       "has_ball": t.has_ball(), "has_cushion": t.has_cushion(),
                                       "has_pocket": t.has_pocket(), "has_stick": t.has_stick()}
                             for t in EventType},
        "prebuilt_ball_params": {t.name: t.value for t in PrebuiltBallParams},
        "prebuilt_cue_specs": {t.name: t.value for t in PrebuiltCueSpecs},
    })

    # ------------------------------------------------------------------ resolver registry
    slots = {
        "ball_ball": (ph.ball_ball_models, ph.BallBallModel), "ball_linear_cushion": (ph.ball_lcushion_models, ph.BallLCushionModel),
        "ball_circular_cushion": (ph.ball_ccushion_models, ph.BallCCushionModel), "ball_pocket": (ph.ball_pocket_models, ph.BallPocketModel),
        "stick_ball": (ph.stick_ball_models, ph.StickBallModel), "ball_table": (ph.ball_table_models, ph.BallTableModel),
        "ball_off_table": (ph.ball_off_table_models, ph.BallOffTableModel),
        "transition": (ph.ball_transition_models, ph.BallTransitionModel),
    }
    registry: dict[str, Any] = {}
    for slot, (models, enum) in slots.items():
        entries = {}
        for m, cls in models.items():
            fields = []
            for f in attrs.fields(cls):
                default = f.default
                if isinstance(default, attrs.Factory):  # type: ignore[attr-defined]
                    default = c.to_data(conversion[SerializeFormat.JSON].unstructure(default.factory()))
                elif default is attrs.NOTHING:
                    default = None
                else:
                    default = c.to_data(default)
                fields.append({"name": f.name, "init": f.init, "default": default})
            entries[m.value] = {"class": cls.__name__, "fields": fields}
        registry[slot] = {"enum": [m.value for m in enum], "models": entries}
    registry["ball_ball_friction"] = {"enum": [m.value for m in ph.BallBallFrictionModel],
                                      "models": {m.value: {"class": cls.__name__, "fields": [
                                          {"name": f.name, "init": f.init, "default": c.to_data(f.default)}
                                          for f in attrs.fields(cls)]}
                                          for m, cls in ph.ball_ball_friction_models.items()}}
    c.write_json(out / "unit/registry/models.json", registry)
    c.write_json(out / "unit/registry/default_resolvers.json", {
        "2d": c.to_data(conversion[SerializeFormat.JSON].unstructure(default_resolver())),
        "3d": c.to_data(conversion[SerializeFormat.JSON].unstructure(default_resolver_3d())),
    })

    # ------------------------------------------------------------------ tables
    tables = {}
    for name in TableName:
        t = c.table_by_name(name)
        specs = TABLE_SPECS[name]
        tables[name.value] = {
            "name": name.value, "specs": c.to_data(specs), "table": c.dump_table(t),
            "model_path_nonpbr": None, "default_for_table_type": [tt.value for tt in TableType
                                                                  if tt != TableType.OTHER and default_specs_from_table_type(tt) is specs],
            "default_for_game_type": [g.value for g in GameType if default_specs_from_game_type(g) is specs],
        }
        try:
            tables[name.value]["model_path_nonpbr"] = Path(specs.model_descr.get_path(False)).name
        except Exception as e:  # noqa: BLE001
            tables[name.value]["model_path_nonpbr"] = f"error:{type(e).__name__}"
    c.write_json(out / "unit/objects/tables.json", tables)
    c.say("  unit/objects/tables.json")

    # cushion/pocket methods
    cases = []
    for name in TableName:
        table = c.table_by_name(name)
        for kind, segs in (("linear", table.cushion_segments.linear), ("circular", table.cushion_segments.circular)):
            for seg in segs.values():
                for k in range(8):
                    if kind == "linear":
                        P = seg.p1 + (seg.p2 - seg.p1) * rng.uniform(0, 1)
                        xyz = P + rng.normal(size=3) * 0.05
                    else:
                        xyz = seg.center + rng.normal(size=3) * 0.1
                    cases.append({"table": name.value, "kind": kind, "cushion": seg.id, "xyz": xyz})
    tab_cache = {n.value: c.table_by_name(n) for n in TableName}

    def _seg(i):
        s = tab_cache[i["table"]].cushion_segments
        return (s.linear if i["kind"] == "linear" else s.circular)[i["cushion"]]

    c.case_table(out, "unit/objects", "cushion_get_normal_xy", "LinearCushionSegment/CircularCushionSegment.get_normal_xy",
                 cases, lambda i: _seg(i).get_normal_xy(A(i["xyz"]).copy()))
    c.case_table(out, "unit/objects", "cushion_get_normal_3d", "get_normal_3d", cases,
                 lambda i: _seg(i).get_normal_3d(A(i["xyz"]).copy()))
    c.case_table(out, "unit/objects", "circular_cushion_nearest_nose_point", "CircularCushionSegment.nearest_nose_point",
                 [x for x in cases if x["kind"] == "circular"], lambda i: _seg(i).nearest_nose_point(A(i["xyz"])))
    sch = []
    for name in TableName:
        for h in (0.02, 0.0366, 0.05):
            sch.append({"table": name.value, "height": h})

    def _set_h(i):
        t = c.table_by_name(TableName(i["table"]))
        t.set_cushion_height(i["height"])
        return c.dump_table(t)

    c.case_table(out, "unit/objects", "table_set_cushion_height", "Table.set_cushion_height", sch, _set_h)

    # ------------------------------------------------------------------ params, cue specs, ballsets
    bp = {p.value: c.to_data(BallParams.prebuilt(p)) for p in PrebuiltBallParams}
    bpd = {g.value: c.to_data(BallParams.default(g)) for g in GameType}
    cs = {p.value: c.to_data(CueSpecs.prebuilt(p)) for p in PrebuiltCueSpecs}
    csd = {g.value: c.to_data(CueSpecs.default(g)) for g in GameType}
    cuedef = {g.value: c.to_data(Cue.from_game_type(g)) for g in GameType}
    cuedef["__Cue.default()__"] = c.to_data(Cue.default())
    c.write_json(out / "unit/objects/params_and_specs.json", {
        "ball_params_prebuilt": bp, "ball_params_default_by_game": bpd,
        "cue_specs_prebuilt": cs, "cue_specs_default_by_game": csd, "cue_from_game_type": cuedef,
        "ball_params_validation": [
            {"field": f, "value": v, "valid": _valid_params(f, v)}
            for f in ("u_s", "u_r", "u_sp_proportionality", "u_b", "f_c") for v in (-1.0, 0.0, 1e-9, 0.5)],
    })
    bsets = {}
    for name in sorted(get_ballset_names()):
        bs = get_ballset(name)
        ids = sorted(bs.ids)
        conv = {k: v for k, v in sorted(bs._conversion_dict.items())}
        bsets[name] = {"model_ids": ids, "conversion": conv,
                       "ball_paths": {i: Path(bs.ball_path(i)).name for i in ids + sorted(conv)}}
    c.write_json(out / "unit/objects/ballsets.json", bsets)

    # ------------------------------------------------------------------ BallHistory / state helpers via a real shot
    # (covered in playback)

    # ------------------------------------------------------------------ events: filters
    shot = pt.simulate(_filter_system())
    events = shot.events
    filt = []
    ids = list(shot.balls)
    for et in EventType:
        filt.append({"query": {"by_type": [et.value]}, "indices": _idx(events, ev.filter_type(events, et))})
    filt.append({"query": {"by_type": ["ball_ball", "ball_linear_cushion"]},
                 "indices": _idx(events, ev.filter_type(events, [EventType.BALL_BALL, EventType.BALL_LINEAR_CUSHION]))})
    for bid in ids:
        filt.append({"query": {"by_ball": [bid], "keep_nonevent": False}, "indices": _idx(events, ev.filter_ball(events, bid))})
        filt.append({"query": {"by_ball": [bid], "keep_nonevent": True}, "indices": _idx(events, ev.filter_ball(events, bid, keep_nonevent=True))})
    filt.append({"query": {"by_ball": ids[:2], "keep_nonevent": False}, "indices": _idx(events, ev.filter_ball(events, ids[:2]))})
    for t in (0.0, 0.1, 0.5, 1.0, 2.5, 100.0):
        for after in (True, False):
            filt.append({"query": {"by_time": t, "after": after}, "indices": _idx(events, ev.filter_time(events, t, after=after))})
    filt.append({"query": {"chain": [{"by_type": ["ball_ball"]}, {"by_time": 0.2, "after": True}]},
                 "indices": _idx(events, ev.filter_events(events, ev.by_type(EventType.BALL_BALL), ev.by_time(0.2, after=True)))})
    filt.append({"query": {"chain": [{"by_ball": [ids[0]], "keep_nonevent": False}, {"by_type": ["ball_linear_cushion", "ball_ball"]}]},
                 "indices": _idx(events, ev.filter_events(events, ev.by_ball(ids[0]), ev.by_type([EventType.BALL_LINEAR_CUSHION, EventType.BALL_BALL])))})
    c.write_json(out / "unit/events/filters.json", {
        "note": "events of unit/events/filter_system.msgpack (see 'indices' = positions in system.events)",
        "filter_system": "simulation shot below; indices refer to its event list",
        "events": [c.dump_event(e) for e in events],
        "ball_ids": ids, "queries": filt})
    # ------------------------------------------------------------------ AI: aim and pot
    _gen_ai(out, rng)
    gen_system_methods(out)


def _valid_params(field: str, value: float) -> bool:
    try:
        BallParams(**{field: value})
        return True
    except ValueError:
        return False


def _idx(events: list[Any], sel: list[Any]) -> list[int]:
    ids = {id(e): i for i, e in enumerate(events)}
    return [ids[id(e)] for e in sel]


def _filter_system() -> Any:
    c.seed_globals(1234)
    system = pt.System.example()
    system.strike(V0=3.0, phi=94.0, a=-0.2, b=0.1)
    return system


def _gen_ai(out: Path, rng: np.random.Generator) -> None:
    A = np.asarray
    cases = []
    for k in range(200):
        tname = c.TableName.SEVEN_FOOT_SHOWOOD
        system = c.scene_system(rng, tname, 3, regimes=("stationary",), game=GameType.EIGHTBALL)
        cue_b = system.balls["cue"]
        obj = system.balls["1"]
        cases.append({"cue_ball": c.dump_ball(cue_b), "object_ball": c.dump_ball(obj),
                      "cut": float(rng.uniform(-80, 80)) if k % 3 else 0.0})
    from gen_unit_resolve import mk

    c.case_table(out, "unit/ai", "aim_at_ball", "ai.aim.at_ball", cases,
                 lambda i: aim.at_ball(mk(i["cue_ball"]), mk(i["object_ball"]), cut=i["cut"]),
                 note="degrees; error = AssertionError for |cut| > 89")
    pos_cases = [{"cue_ball": x["cue_ball"], "pos": np.array([rng.uniform(0, 1), rng.uniform(0, 2), 0.0])} for x in cases]
    c.case_table(out, "unit/ai", "aim_at_pos", "ai.aim.at_pos", pos_cases,
                 lambda i: aim.at_pos(mk(i["cue_ball"]), A(i["pos"])))
    # pot helpers on a 8-ball table with several balls
    table = c.table_by_name(c.TableName.SEVEN_FOOT_SHOWOOD)
    pocket_ids = list(table.pockets)
    rows_angle = []
    rows_viable = []
    rows_pick = []
    for k in range(120):
        system = c.scene_system(rng, c.TableName.SEVEN_FOOT_SHOWOOD, int(rng.integers(2, 8)), regimes=("stationary",),
                                game=GameType.EIGHTBALL)
        sysd = c.dump_system_input(system)
        sysd["table"] = {"name": c.TableName.SEVEN_FOOT_SHOWOOD.value, "table_type": "pocket"}
        cue_b = system.balls["cue"]
        obj = system.balls["1"]
        pid = pocket_ids[k % len(pocket_ids)]
        pocket = system.table.pockets[pid]
        rows_angle.append({"cue_ball": c.dump_ball(cue_b), "object_ball": c.dump_ball(obj), "pocket": pid})
        rows_viable.append({"system": sysd, "object_ball": "1"})
        rows_pick.append({"system": sysd, "object_ball": "1"})

    def _sys(sysd):
        balls = {b["id"]: mk(b) for b in sysd["balls"]}
        cue = Cue(cue_ball_id="cue")
        return pt.System(cue=cue, table=c.table_by_name(c.TableName(sysd["table"]["name"])), balls=balls)

    tc = {n.value: c.table_by_name(n) for n in c.TableName}
    c.case_table(out, "unit/ai", "pot_calc_potting_angle", "ai.pot.calc_potting_angle", [dict(x, table="7 Ft Showood") for x in rows_angle],
                 lambda i: pot.calc_potting_angle(mk(i["cue_ball"]), mk(i["object_ball"]), tc[i["table"]], tc[i["table"]].pockets[i["pocket"]]))
    c.case_table(out, "unit/ai", "pot_calc_shadow_ball_center", "ai.pot.calc_shadow_ball_center", [dict(x, table="7 Ft Showood") for x in rows_angle],
                 lambda i: pot.calc_shadow_ball_center(mk(i["object_ball"]), tc[i["table"]], tc[i["table"]].pockets[i["pocket"]]))
    c.case_table(out, "unit/ai", "pot_get_potting_point", "ai.pot.get_potting_point", [dict(x, table="7 Ft Showood") for x in rows_angle],
                 lambda i: pot.get_potting_point(mk(i["object_ball"]), tc[i["table"]], tc[i["table"]].pockets[i["pocket"]]))
    c.case_table(out, "unit/ai", "pot_viable_pockets", "ai.pot.viable_pockets", rows_viable,
                 lambda i: (lambda s: pot.viable_pockets(s.balls["cue"], s.balls[i["object_ball"]], s.table, list(s.balls.values())))(_sys(i["system"])),
                 note="out = list of [pocket id, required precision], sorted by precision")
    c.case_table(out, "unit/ai", "pot_pick_easiest_pot", "ai.pot.pick_easiest_pot", rows_pick,
                 lambda i: (lambda s: (lambda p: None if p is None else p.id)(pot.pick_easiest_pot(s, s.balls[i["object_ball"]])))(_sys(i["system"])),
                 note="out = pocket id or null")
    c.case_table(out, "unit/ai", "pot_open_pockets", "ai.pot.open_pockets", rows_pick,
                 lambda i: (lambda s: sorted(pot.open_pockets(s.balls[i["object_ball"]], s.table, list(s.balls.values()))))(_sys(i["system"])))


def gen_system_methods(out: Path) -> None:
    """System / Ball / Cue methods and validation -> unit/objects/system_methods.json"""
    rng = c.rng_for("system-methods")
    cases = []

    def sysd(system: Any, tname: Any = c.TableName.SEVEN_FOOT_SHOWOOD) -> dict[str, Any]:
        d = c.dump_system_input(system)
        d["table"] = {"name": tname.value, "table_type": d["table"]["table_type"]}
        return d

    # stop_balls
    for k in range(20):
        system = c.scene_system(rng, c.TableName.SEVEN_FOOT_SHOWOOD, 6, regimes=c.ALL_REGIMES)
        before = sysd(system)
        system.stop_balls()
        cases.append({"op": "stop_balls", "system": before, "out": [c.dump_ball_state(b) for b in system.balls.values()]})
    # is_balls_overlapping
    for k in range(40):
        system = c.scene_system(rng, c.TableName.SEVEN_FOOT_SHOWOOD, 5, regimes=("stationary",))
        if k % 2:
            ids = list(system.balls)
            a, b = system.balls[ids[0]], system.balls[ids[1]]
            b.state.rvw[0] = a.state.rvw[0] + np.array([rng.choice([0.5, 1.0, 1.9999, 2.0, 2.0001]) * a.params.R, 0.0, 0.0])
        cases.append({"op": "is_balls_overlapping", "system": sysd(system), "out": system.is_balls_overlapping()})
    # randomize_positions under np.random.seed
    for k in range(10):
        system = c.scene_system(rng, c.TableName.SEVEN_FOOT_SHOWOOD, 5, regimes=("stationary",))
        seed = int(rng.integers(0, 10000))
        before = sysd(system)
        np.random.seed(seed)
        ok = system.randomize_positions(niter=100)
        cases.append({"op": "randomize_positions", "seed": seed, "system": before, "out": {"ok": ok, "xyz": [b.xyz.tolist() for b in system.balls.values()]}})
    # strike / cue.set_state / reset_state
    for k in range(10):
        system = c.scene_system(rng, c.TableName.SEVEN_FOOT_SHOWOOD, 3, regimes=("stationary",))
        kw = {"V0": float(rng.uniform(0, 8)), "phi": float(rng.uniform(0, 360)), "theta": float(rng.uniform(0, 80)),
              "a": float(rng.uniform(-1, 1)), "b": float(rng.uniform(-1, 1))}
        if k % 3 == 0:
            kw = {"V0": kw["V0"]}
        before = c.to_data(system.cue)
        system.strike(**kw)
        cases.append({"op": "strike", "cue_before": before, "kwargs": kw, "out": c.to_data(system.cue)})
        system.cue.reset_state()
        cases.append({"op": "cue.reset_state", "cue_before": c.to_data(system.cue), "out": c.to_data(system.cue)})
    # validation
    ball_a = pt.Ball.create("cue", xy=(0.5, 0.5))
    ball_b = pt.Ball.create("1", xy=(0.3, 0.3), R=0.03)
    for name, builder in {
        "unequal_radius": lambda: pt.System(cue=Cue(), table=Table.default(), balls={"cue": ball_a, "1": ball_b}),
        "unequal_mass": lambda: pt.System(cue=Cue(), table=Table.default(), balls={"cue": ball_a, "1": pt.Ball.create("1", xy=(0.3, 0.3), m=0.2)}),
        "key_mismatch": lambda: pt.System(cue=Cue(), table=Table.default(), balls={"x": ball_a}),
        "missing_cue_ball": lambda: pt.System(cue=Cue(cue_ball_id="nope"), table=Table.default(), balls={"cue": ball_a}),
        "balls_as_list": lambda: pt.System(cue=Cue(), table=Table.default(), balls=[ball_a]),
        "valid": lambda: pt.System(cue=Cue(), table=Table.default(), balls={"cue": ball_a}),
    }.items():
        cases.append({"op": "System() validation", "case": name, **c.record(lambda b=builder: {"ok": True, "n_balls": len(b().balls)})})
    # copy independence, simulated / continuized flags
    sim = pt.simulate(pt.System.example())
    cases.append({"op": "flags", "out": {"example_simulated": pt.System.example().simulated, "after_simulate": sim.simulated,
                                          "continuized": sim.continuized, "continuized_after": pt.simulate(pt.System.example(), continuous=True).continuized}})
    # reset_balls / reset_history
    sim2 = pt.simulate(pt.System.example())
    sim2.reset_balls()
    cases.append({"op": "reset_balls", "out": [c.dump_ball_state(b) for b in sim2.balls.values()]})
    sim3 = sim2.copy()
    sim3.reset_history()
    cases.append({"op": "reset_history", "out": {"t": sim3.t, "n_events": len(sim3.events),
                                                 "history_lens": [len(b.history) for b in sim3.balls.values()],
                                                 "ball_t": [b.state.t for b in sim3.balls.values()]}})
    # set_ballset errors
    from pooltool.objects import BallSet

    bs_cases = []
    for ballset in get_ballset_names():
        for bid in ("cue", "1", "8", "red_03", "white", "yellow", "red", "99"):
            bs_cases.append({"ballset": ballset, "ball_id": bid,
                             **c.record(lambda ballset=ballset, bid=bid: (lambda b: (b.set_ballset(get_ballset(ballset)), "ok")[1])(pt.Ball.create(bid, xy=(0.5, 0.5))))})
    cases.append({"op": "Ball.set_ballset", "cases": bs_cases})
    c.write_json(out / "unit/objects/system_methods.json", {
        "note": "operations on System/Ball/Cue; 'system' is the state before the operation (cue, table, balls with params), "
                "'out' the result", "cases": cases})
    c.say(f"  unit/objects/system_methods: {len(cases)} cases")
