"""Golden files in pooltool's own serialization formats -> fixtures/serialization/.

Systems of all simulation shots (unsimulated) are written by gen_simulation.py into
serialization/systems/. This module writes the remaining golden files:
  - simulated systems (with history, with continuized history), MultiSystem
  - Resolver and Settings files (yaml / json) plus first-run, malformed and out-of-date config behaviour
  - single objects through the converters (Cue, Ball, Table, ...)
  - a matrix of which object/format combinations pooltool supports
"""

from __future__ import annotations

import shutil
import tempfile
from pathlib import Path
from typing import Any

import attrs
import common as c
import numpy as np

import pooltool as pt
from pooltool.config import Settings, SettingsProxy
from pooltool.evolution import continuize
from pooltool.evolution.engine import SimulationEngine
from pooltool.evolution.event_based.introspection import SimulationSnapshotSequence, simulate_with_snapshots
from pooltool.game.datatypes import GameType
from pooltool.objects.table.collection import TableName
from pooltool.physics.resolve import resolver as resolver_mod
from pooltool.physics.resolve.resolver import Resolver, default_resolver, default_resolver_3d
from pooltool.serialize import SerializeFormat, conversion
from pooltool.system.datatypes import MultiSystem, System

SUB = "serialization"
FORMATS = ("json", "msgpack", "yaml")


def roundtrip_check(obj: Any, path: Path, loader) -> str:
    try:
        loaded = loader(path)
        if loaded == obj:
            return "equal"
        return "loaded_but_not_equal"
    except Exception as e:  # noqa: BLE001
        return f"load_error:{type(e).__name__}"


def save_obj(obj: Any, path: Path) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        c.pt_save(path, lambda p: conversion.unstructure_to(obj, p))
        return "ok"
    except Exception as e:  # noqa: BLE001
        if path.exists():
            path.unlink()
        return f"save_error:{type(e).__name__}"


def example_shot(seed: int = 7) -> System:
    c.seed_globals(seed)
    s = System.example()
    return s


def generate(out: Path) -> None:
    base = out / SUB
    matrix: list[dict[str, Any]] = []

    def put(name: str, obj: Any, cls: type, formats=FORMATS, subdir: str = "objects") -> None:
        for fmt in formats:
            path = base / subdir / f"{name}.{fmt}"
            status = save_obj(obj, path)
            rt = roundtrip_check(obj, path, lambda p: conversion.structure_from(p, cls)) if status == "ok" else None
            keep = status == "ok" and not (rt or "").startswith("load_error")
            if status == "ok" and not keep:
                path.unlink()  # e.g. yaml with python-specific numpy tags: written but not loadable, not a golden file
            matrix.append({"object": name, "class": cls.__name__, "format": fmt, "save": status, "roundtrip": rt,
                           "file": f"{subdir}/{name}.{fmt}" if keep else None})

    # ---- systems
    ex = example_shot()
    sim = pt.simulate(ex)
    cont = pt.simulate(example_shot(), continuous=True, dt=0.05)
    for name, system in (("example_unsimulated", ex), ("example_simulated", sim), ("example_continuized_dt0p05", cont)):
        put(name, system, System, subdir="systems")
    # System.save / load API (json, msgpack) incl. drop_continuized_history
    for ext in ("json", "msgpack"):
        c.pt_save(base / f"systems/example_continuized_dropped.{ext}",
                  lambda p: cont.save(p, drop_continuized_history=True))
    # a 3D shot with a jump
    c.seed_globals(11)
    s3 = System.example()
    s3.strike(V0=6.0, phi=94.0, theta=35.0, a=0.0, b=0.0)
    from pooltool.physics.resolve.resolver import default_resolver_3d as d3
    sim3 = pt.simulate(s3, engine=SimulationEngine(is_3d=True, resolver=d3()))
    put("example_3d_simulated", sim3, System, subdir="systems")

    # ---- multisystem
    ms = MultiSystem()
    cur = example_shot()
    for phi in (94.0, 60.0, 120.0):
        cur = cur.copy()
        cur.strike(phi=phi)
        cur = pt.simulate(cur)
        ms.append(cur)
        cur = cur.copy()
        cur.reset_history()
    put("multisystem3", ms, MultiSystem, formats=("json", "msgpack"), subdir="systems")

    # ---- single objects
    c.seed_globals(5)
    ball = sim.balls["cue"]
    put("ball_with_history", ball, type(ball))
    put("ball_params", ball.params, type(ball.params))
    put("cue", sim.cue, type(sim.cue))
    put("cue_specs", sim.cue.specs, type(sim.cue.specs))
    for name in TableName:
        put(f"table_{c.table_slug(name)}", c.table_by_name(name), type(sim.table))
    put("event_stick_ball", sim.events[1], type(sim.events[1]))
    put("event_ball_ball", next(e for e in sim.events if e.event_type.value == "ball_ball"), type(sim.events[1]))
    pocket_event = next((e for e in sim.events if e.event_type.value == "ball_pocket"), None)
    if pocket_event is not None:
        put("event_ball_pocket", pocket_event, type(sim.events[1]))
    put("pocket", next(iter(sim.table.pockets.values())), type(next(iter(sim.table.pockets.values()))))
    put("linear_cushion", next(iter(sim.table.cushion_segments.linear.values())),
        type(next(iter(sim.table.cushion_segments.linear.values()))))
    put("circular_cushion", next(iter(sim.table.cushion_segments.circular.values())),
        type(next(iter(sim.table.cushion_segments.circular.values()))))

    # ---- simulation snapshots (introspection)
    c.seed_globals(3)
    small = System.example()
    final, snaps = simulate_with_snapshots(small, max_events=3)
    put("snapshot_sequence_example", snaps, SimulationSnapshotSequence, formats=("json",), subdir="introspection")

    # ---- resolver / settings files
    cfg = base / "config"
    for name, r in (("resolver_2d_default", default_resolver()), ("resolver_3d_default", default_resolver_3d())):
        for fmt in ("yaml", "json"):
            c.pt_save(cfg / f"{name}.{fmt}", r.save)
    from gen_simulation import model_variants

    for i, (slot, label, is_3d, resolver) in enumerate(model_variants()):
        c.pt_save(cfg / f"resolver_variants/{slot}__{label}__{'3d' if is_3d else '2d'}.yaml", resolver.save)
    st = Settings.default()
    c.pt_save(cfg / "general_default.yaml", st.save)
    c.pt_save(cfg / "general_default.json", st.save)
    st2 = Settings.default()
    st2.graphics.fps = 60
    st2.graphics.shadows = True
    st2.graphics.hud = False
    st2.gameplay.game_type = GameType.SNOOKER
    st2.gameplay.table_name = TableName.SNOOKER_GENERIC
    st2.gameplay.enforce_rules = True
    st2.gameplay.three_dimensional = True
    st2.system.window_width = 1920
    c.pt_save(cfg / "general_modified.yaml", st2.save)
    c.pt_save(cfg / "general_modified.json", st2.save)
    ms_status = save_obj(st, base / "config/general_default.msgpack")
    ms_rt = roundtrip_check(st, base / "config/general_default.msgpack", lambda p: conversion.structure_from(p, Settings)) if ms_status == "ok" else None
    matrix.append({"object": "Settings", "class": "Settings", "format": "msgpack", "save": ms_status,
                   "roundtrip": ms_rt, "file": "config/general_default.msgpack" if ms_rt == "equal" else None})
    for fmt in ("yaml", "json"):
        matrix.append({"object": "Settings", "class": "Settings", "format": fmt, "save": "ok",
                       "roundtrip": roundtrip_check(st, base / f"config/general_default.{fmt}", Settings.load),
                       "file": f"config/general_default.{fmt}"})
    for fmt in ("yaml", "json"):
        matrix.append({"object": "Resolver", "class": "Resolver", "format": fmt, "save": "ok",
                       "roundtrip": roundtrip_check(default_resolver(), base / f"config/resolver_2d_default.{fmt}", Resolver.load),
                       "file": f"config/resolver_2d_default.{fmt}"})
    # metadata of every setting: this drives the settings menu
    meta = {}
    for sec in attrs.fields(Settings):
        cls = type(getattr(st, sec.name))
        fields = []
        for f in attrs.fields(cls):
            fields.append({"name": f.name, "type": str(f.type), "default": c.to_data(getattr(st, sec.name).__dict__.get(f.name, f.default)) if False else c.to_data(getattr(getattr(st, sec.name), f.name)),
                           "init": f.init, "metadata": c.to_data(dict(f.metadata)) if f.metadata else None})
        meta[sec.name] = fields
    c.write_json(base / "config/settings_metadata.json", {"sections": meta, "window_height_formula": "int(window_width / aspect_ratio)"})

    # ---- config behaviour: missing / malformed / out-of-date files (isolated temp dir inside .home)
    work = Path(tempfile.mkdtemp(prefix="cfg_", dir=oracle_home_tmp()))
    import contextlib
    import io

    quiet = contextlib.ExitStack()
    quiet.enter_context(contextlib.redirect_stdout(io.StringIO()))
    quiet.enter_context(contextlib.redirect_stderr(io.StringIO()))
    try:
        behaviours = []
        for scenario in ("missing", "malformed", "old_version", "current"):
            d = work / scenario
            d.mkdir()
            p = d / "resolver.yaml"
            if scenario == "malformed":
                p.write_text("ball_ball: [this is not a resolver\n", encoding="utf-8")
            elif scenario == "old_version":
                r = default_resolver()
                r.version = 13
                r.save(p)
            elif scenario == "current":
                r = default_resolver()
                r.ball_linear_cushion.omega_ratio = 1.5
                r.save(p)
            before = p.read_text(encoding="utf-8") if p.exists() else None
            if scenario == "malformed":
                # a yaml that is syntactically valid but structurally wrong (what _load_or_reset handles)
                p.write_text("ball_ball:\n  model: nonexistent\nversion: 14\n", encoding="utf-8")
                before = p.read_text(encoding="utf-8")
            try:
                res = Resolver._load_or_reset(p, default_resolver)
                outcome = {"result_version": res.version, "result": c.to_data(conversion[SerializeFormat.JSON].unstructure(res))}
            except Exception as e:  # noqa: BLE001
                outcome = {"error": type(e).__name__}
            behaviours.append({"scenario": scenario, "before": before, "after_file": p.read_text(encoding="utf-8") if p.exists() else None,
                               "dump_file": (d / ".resolver.yaml").read_text(encoding="utf-8") if (d / ".resolver.yaml").exists() else None,
                               **outcome})
        sprox = []
        for scenario in ("missing", "malformed", "valid_modified"):
            d = work / ("settings_" + scenario)
            d.mkdir()
            p = d / "general.yaml"
            if scenario == "malformed":
                p.write_text("graphics:\n  fps: not-a-number\n", encoding="utf-8")
            elif scenario == "valid_modified":
                st2.save(p)
            proxy = SettingsProxy(p)
            sprox.append({"scenario": scenario, "fps": proxy.graphics.fps, "game_type": proxy.gameplay.game_type.value,
                          "file_after": p.read_text(encoding="utf-8"),
                          "dump_file": (d / ".general.yaml").read_text(encoding="utf-8") if (d / ".general.yaml").exists() else None})
        c.write_json(base / "config/behaviour.json", {
            "note": "Resolver._load_or_reset(path, default_resolver) and SettingsProxy(path) on prepared files",
            "resolver": behaviours, "settings": sprox})
    finally:
        quiet.close()
        shutil.rmtree(work, ignore_errors=True)

    c.write_json(base / "support_matrix.json", {
        "note": "which (object, format) pairs pooltool can save and load back to an equal object",
        "entries": matrix})
    c.say(f"  serialization: {len(matrix)} object/format entries")


def oracle_home_tmp() -> str:
    p = Path.home() / "tmp"
    p.mkdir(exist_ok=True)
    return str(p)
