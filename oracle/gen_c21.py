"""Reference data of work package C21 (resolver: registry, YAML, transitions, dispatch) -> fixtures/c21/.

Run it on its own (``.\\oracle\\run.ps1 oracle\\gen_c21.py [--out DIR]``); ``generate(out)`` has the
signature of the other generators, so that ``gen_all.py`` can list it as ``"c21": "gen_c21"``.

What ``serialization/config/*`` (the default resolvers and one file per non-default strategy,
``behaviour.json``), ``unit/registry/*`` (models and default resolvers) and ``simulation/**`` (every
event type resolved by ``Resolver.resolve``, ``meta.engine.resolver`` as JSON) already cover is not
repeated. This generator adds:

* ``display_models.json``: what ``physics.resolve.display_models()`` prints, with the source file of
  each model replaced by ``FILE`` (the port prints its own Rust file there).
* ``load_or_reset.json``: ``Resolver._load_or_reset(path, default_resolver)`` on many prepared files
  (a missing ``model`` key, a missing or wrong ``version``, wrong types, an empty file, a top-level
  scalar, YAML that does not parse, ...): the exception class that escapes, or the resolver (as
  pooltool's JSON serializer writes it), the file after the call and the ``.resolver.yaml`` dump.
  It shows that every ``ClassValidationError`` takes the dump-and-reset path (including the missing
  ``model`` key, which the inventory listed as an escaping ``KeyError``, Q-Y15) and which errors escape.
* ``resolve_errors.json``: ``Resolver.resolve`` on ``System.example()`` with hand-made events that
  fail (unknown ids, too few agents, a transition from the wrong state) or do nothing (``none``).
* ``resolver_default_2d.msgpack``, ``resolver_default_3d.msgpack``: ``Resolver.save`` as msgpack. The
  hooks exist for YAML and JSON only, so the maps have no ``model`` and ``dim``; the file cannot be
  loaded again (``load_msgpack_error``).
"""

from __future__ import annotations

import argparse
import contextlib
import copy
import io
import tempfile
from pathlib import Path
from typing import Any

import common as c  # noqa: F401  (isolation check first)
import yaml

import pooltool.physics.resolve as resolve_pkg
from pooltool.events.datatypes import Agent, AgentType, Event, EventType
from pooltool.physics.resolve.resolver import Resolver, default_resolver, default_resolver_3d
from pooltool.serialize import SerializeFormat, conversion
from pooltool.system.datatypes import System

SUB = "c21"


def _tmpdir() -> Path:
    return Path(tempfile.mkdtemp(dir=c.oracle_env.EXPECTED_HOME))


def _json_text(resolver: Resolver) -> str:
    import json

    return json.dumps(conversion[SerializeFormat.JSON].unstructure(resolver))


def gen_display_models(out: Path) -> None:
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        resolve_pkg.display_models()
    lines = []
    for line in buf.getvalue().split("\n"):
        # "  <model> (<file>)" -> "  <model> (FILE)"
        if line.startswith("  ") and not line.startswith("    ") and line.endswith(")"):
            line = line[: line.index(" (")] + " (FILE)"
        lines.append(line)
    c.write_json(out / SUB / "display_models.json", {"text": "\n".join(lines)})
    c.say(f"  {SUB}/display_models: {len(lines)} lines")


def gen_load_or_reset(out: Path) -> None:
    d = _tmpdir()
    default_resolver().save(d / "base.yaml")
    good = yaml.safe_load((d / "base.yaml").read_text())
    NL = chr(10)

    scenarios: list[tuple[str, str]] = []  # (name, file text)

    def mutated(name: str, mutate) -> None:
        g = copy.deepcopy(good)
        mutate(g)
        scenarios.append((name, yaml.dump(g, sort_keys=False)))

    def raw(name: str, text: str) -> None:
        scenarios.append((name, text))

    mutated("current_modified", lambda g: g["ball_linear_cushion"].__setitem__("omega_ratio", 1.5))
    mutated("no_model_pocket", lambda g: g["ball_pocket"].pop("model"))
    mutated("no_model_nested_friction", lambda g: g["ball_ball"]["friction"].pop("model"))
    mutated("no_version", lambda g: g.pop("version"))
    mutated("null_version", lambda g: g.__setitem__("version", None))
    mutated("version_as_string", lambda g: g.__setitem__("version", "14"))
    mutated("version_as_float", lambda g: g.__setitem__("version", 14.0))
    mutated("version_bool", lambda g: g.__setitem__("version", True))
    mutated("version_bad_string", lambda g: g.__setitem__("version", "x"))
    mutated("version_15", lambda g: g.__setitem__("version", 15))
    mutated("missing_slot", lambda g: g.pop("transition"))
    mutated("slot_not_a_dict", lambda g: g.__setitem__("ball_pocket", 5))
    mutated("slot_null", lambda g: g.__setitem__("ball_pocket", None))
    mutated("friction_int", lambda g: g["ball_ball"].__setitem__("friction", 5))
    mutated("friction_null", lambda g: g["ball_ball"].__setitem__("friction", None))
    mutated("float_not_a_number", lambda g: g["ball_linear_cushion"].__setitem__("omega_ratio", "abc"))
    mutated("float_as_string", lambda g: g["ball_linear_cushion"].__setitem__("omega_ratio", "1.5"))
    mutated("float_as_int", lambda g: g["ball_linear_cushion"].__setitem__("omega_ratio", 2))
    mutated("dim_in_file_is_ignored", lambda g: g["ball_ball"].__setitem__("dim", "three"))
    mutated("extra_key_in_slot", lambda g: g["ball_ball"].__setitem__("extra", 1))
    mutated("extra_key_at_top", lambda g: g.__setitem__("extra", 1))
    mutated("model_is_int", lambda g: g["ball_pocket"].__setitem__("model", 5))
    mutated("model_is_list", lambda g: g["ball_pocket"].__setitem__("model", [1]))
    mutated("model_of_another_slot", lambda g: g["ball_ball"].__setitem__("model", "han_2005"))
    mutated("model_of_a_foreign_slot_cushion", lambda g: g["ball_ball"].__setitem__("model", "unrealistic"))
    mutated(
        "bool_as_string",
        lambda g: g.__setitem__("ball_linear_cushion", {"restitution": "no", "model": "unrealistic"}),
    )
    mutated(
        "bool_as_int",
        lambda g: g.__setitem__("ball_linear_cushion", {"restitution": 1, "model": "unrealistic"}),
    )
    mutated(
        "int_field_as_float",
        lambda g: g.__setitem__(
            "ball_linear_cushion", {"max_steps": 10.7, "delta_p": 1, "model": "mathavan_2010"}
        ),
    )
    mutated(
        "int_field_as_string",
        lambda g: g.__setitem__("ball_linear_cushion", {"max_steps": "12", "model": "mathavan_2010"}),
    )
    raw("empty_file", "")
    raw("top_level_list", "- 1" + NL + "- 2" + NL)
    raw("top_level_string", "abc" + NL)
    raw("top_level_int", "5" + NL)
    raw("top_level_bool", "true" + NL)
    raw("top_level_float", "1.5" + NL)
    raw("top_level_empty_map", "{}" + NL)
    raw("yaml_syntax_error", "a: [1, 2" + NL)
    raw("yaml_python_tag", "a: !!python/object:foo.Bar {}" + NL)
    raw(
        "only_models_with_defaults",
        NL.join(
            [
                "ball_ball:",
                "  model: frictionless_elastic",
                "ball_linear_cushion:",
                "  model: han_2005",
                "ball_circular_cushion:",
                "  model: han_2005",
                "ball_pocket:",
                "  model: canonical",
                "stick_ball:",
                "  model: instantaneous_point_3d",
                "ball_table:",
                "  model: frictionless_inelastic",
                "ball_off_table:",
                "  model: freeze",
                "transition:",
                "  model: canonical",
                "version: 14",
                "",
            ]
        ),
    )

    cases = []
    for name, text in scenarios:
        p = d / f"{name}.yaml"
        p.write_text(text, newline="")
        stderr = io.StringIO()
        entry: dict[str, Any] = {"name": name, "before": text}
        try:
            with contextlib.redirect_stderr(stderr), contextlib.redirect_stdout(stderr):
                r = Resolver._load_or_reset(p, default_resolver)
            entry["result"] = _json_text(r)
            entry["result_version"] = r.version
        except BaseException as e:  # noqa: BLE001
            entry["error"] = type(e).__name__
        entry["after_file"] = p.read_text()
        dump = d / f".{name}.yaml"
        entry["dump_file"] = dump.read_text() if dump.exists() else None
        cases.append(entry)
    n_err = sum(1 for e in cases if "error" in e)
    c.write_table(
        out / SUB / "load_or_reset.json",
        {
            "function": "Resolver._load_or_reset(path, default_resolver)",
            "note": "result = conversion[JSON].unstructure(resolver) as JSON text; error = escaping exception class",
            "n_cases": len(cases),
            "n_errors": n_err,
        },
        cases,
    )
    c.say(f"  {SUB}/load_or_reset: {len(cases)} cases")


def gen_resolve_errors(out: Path) -> None:
    probe = System.example()
    ball_ids = list(probe.balls)
    lin_ids = list(probe.table.cushion_segments.linear)
    cue_ball = probe.cue.cue_ball_id
    other_ball = next(b for b in ball_ids if b != cue_ball)

    def ag(id_: str, t: AgentType) -> Agent:
        return Agent(id=id_, agent_type=t)

    specs: list[tuple[str, EventType, list[Agent], float]] = [
        ("none_event_with_ball", EventType.NONE, [ag(cue_ball, AgentType.BALL)], 0.0),
        ("none_event_dummy", EventType.NONE, [ag("dummy", AgentType.NULL)], 0.0),
        ("ball_ball_unknown_second", EventType.BALL_BALL, [ag(cue_ball, AgentType.BALL), ag("zzz", AgentType.BALL)], 0.1),
        ("ball_ball_one_agent", EventType.BALL_BALL, [ag(cue_ball, AgentType.BALL)], 0.1),
        ("ball_ball_no_agents", EventType.BALL_BALL, [], 0.1),
        ("linear_cushion_unknown_cushion", EventType.BALL_LINEAR_CUSHION, [ag(cue_ball, AgentType.BALL), ag("zzz", AgentType.LINEAR_CUSHION_SEGMENT)], 0.1),
        ("circular_cushion_unknown_cushion", EventType.BALL_CIRCULAR_CUSHION, [ag(cue_ball, AgentType.BALL), ag("zzz", AgentType.CIRCULAR_CUSHION_SEGMENT)], 0.1),
        ("linear_cushion_one_agent", EventType.BALL_LINEAR_CUSHION, [ag(cue_ball, AgentType.BALL)], 0.1),
        ("ball_pocket_resolves_and_snapshots_the_pocket", EventType.BALL_POCKET, [ag(cue_ball, AgentType.BALL), ag("lb", AgentType.POCKET)], 0.1),
        ("stick_ball_one_agent", EventType.STICK_BALL, [ag("cue_stick", AgentType.CUE)], 0.0),
        ("stick_ball_unknown_ball", EventType.STICK_BALL, [ag("cue_stick", AgentType.CUE), ag("zzz", AgentType.BALL)], 0.0),
        ("transition_no_agents", EventType.SLIDING_ROLLING, [], 0.1),
        ("transition_unknown_ball", EventType.SLIDING_ROLLING, [ag("zzz", AgentType.BALL)], 0.1),
        ("transition_from_the_wrong_state", EventType.SLIDING_ROLLING, [ag(cue_ball, AgentType.BALL)], 0.1),
        ("transition_rolling_stationary_wrong_state", EventType.ROLLING_STATIONARY, [ag(other_ball, AgentType.BALL)], 0.1),
        ("ball_table_unknown_ball", EventType.BALL_TABLE, [ag("zzz", AgentType.BALL)], 0.1),
        ("ball_off_table_no_agents", EventType.BALL_OFF_TABLE, [], 0.1),
        ("linear_cushion_agent_of_a_ball_id_that_is_a_cushion", EventType.BALL_LINEAR_CUSHION, [ag(lin_ids[0], AgentType.BALL), ag(lin_ids[0], AgentType.LINEAR_CUSHION_SEGMENT)], 0.1),
    ]
    cases = []
    for name, et, agents, t in specs:
        shot = System.example()
        event = Event(event_type=et, agents=agents, time=t)
        entry: dict[str, Any] = {
            "name": name,
            "in": {
                "event_type": et.value,
                "time": t,
                "agents": [{"id": a.id, "agent_type": a.agent_type.value} for a in agents],
            },
        }
        try:
            default_resolver().resolve(shot, event)
            entry["out"] = {
                "initial_set": [a.initial is not None for a in event.agents],
                "final_set": [a.final is not None for a in event.agents],
            }
        except BaseException as e:  # noqa: BLE001
            entry["error"] = type(e).__name__
        cases.append(entry)
    c.write_table(
        out / SUB / "resolve_errors.json",
        {
            "function": "default_resolver().resolve(System.example(), event)",
            "note": "out = which agents have initial/final set after the call; the example system's ball ids are in `system`",
            "system": {"balls": ball_ids, "cue_ball": cue_ball, "linear": lin_ids},
            "n_cases": len(cases),
            "n_errors": sum(1 for e in cases if "error" in e),
        },
        cases,
    )
    c.say(f"  {SUB}/resolve_errors: {len(cases)} cases")


def gen_transition(out: Path) -> None:
    """``CanonicalTransition().resolve(ball, event_type, inplace=True)`` on a grid of balls."""
    import numpy as np

    import pooltool.constants as const
    from pooltool.objects import Ball
    from pooltool.physics.resolve.transition import CanonicalTransition

    nan = float("nan")
    # the velocity (v) and angular velocity (w) rows: zero, inside the 1e-12 tolerance, exactly on it,
    # outside, NaN, a negative one inside, and large
    v_rows = [
        [0.0, 0.0, 0.0],
        [5e-13, -9e-13, 1e-13],
        [1e-12, 0.0, 0.0],
        [0.0, 0.0, 1e-11],
        [nan, 0.0, 0.0],
        [0.3, -0.2, 0.0],
    ]
    w_rows = [
        [0.0, 0.0, 0.0],
        [1e-13, -1e-13, 40.0],
        [1e-12, 0.0, 0.0],
        [0.0, 2e-12, 0.0],
        [0.0, 0.0, 1e-13],
        [0.0, 0.0, nan],
        [-3.0, 4.0, 5.0],
    ]
    states = [const.stationary, const.spinning, const.sliding, const.rolling, const.pocketed, const.airborne, const.off_table]
    transitions = [et for et in EventType if et.is_transition()]
    others = [et for et in EventType if not et.is_transition()]
    cases = []

    def run(et: EventType, s: int, v: list[float], w: list[float]) -> None:
        ball = Ball("cue")
        ball.state.rvw = np.array([[0.4, 0.8, 0.028575], v, w], dtype=np.float64)
        ball.state.s = s
        ball.state.t = 0.25
        entry: dict[str, Any] = {
            "in": {"event_type": et.value, **c.dump_ball(ball)["state"]},
        }
        try:
            CanonicalTransition().resolve(ball, et, inplace=True)
            entry["out"] = c.dump_ball(ball)["state"]
        except BaseException as e:  # noqa: BLE001
            entry["error"] = type(e).__name__
            entry["after"] = c.dump_ball(ball)["state"]
        cases.append(entry)

    for et in transitions:
        for s in states:
            for v in v_rows:
                for w in w_rows:
                    run(et, s, v, w)
    for et in others:
        run(et, const.rolling, v_rows[0], w_rows[0])
    c.write_table(
        out / SUB / "transition.json",
        {
            "function": "CanonicalTransition().resolve(ball, event_type, inplace=True)",
            "note": "in = event_type + the ball's state; out = the state after; error rows carry `after`, "
            "the state at the moment of the failed assert (s is already the end state)",
            "n_cases": len(cases),
            "n_errors": sum(1 for e in cases if "error" in e),
        },
        cases,
    )
    c.say(f"  {SUB}/transition: {len(cases)} cases")


def gen_msgpack(out: Path) -> None:
    sub = out / SUB
    sub.mkdir(parents=True, exist_ok=True)
    info: dict[str, Any] = {}
    for name, factory in (("2d", default_resolver), ("3d", default_resolver_3d)):
        path = sub / f"resolver_default_{name}.msgpack"
        factory().save(path)
        try:
            Resolver.load(path)
            info[name] = "loaded"
        except BaseException as e:  # noqa: BLE001
            info[name] = type(e).__name__
            info[name + "_bases"] = [b.__name__ for b in type(e).__mro__]
    c.write_json(sub / "msgpack_load.json", {"load_msgpack_error": info})
    c.say(f"  {SUB}/resolver_default_*.msgpack: {info}")


def generate(out: Path) -> None:
    gen_display_models(out)
    gen_load_or_reset(out)
    gen_resolve_errors(out)
    gen_transition(out)
    gen_msgpack(out)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
