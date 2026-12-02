//! Tests of work package C12: events (`events/{datatypes, factory, filter, utils}`).
//!
//! * Fixtures of the oracle: `unit/events/filters.json` (21 events of a small
//!   shot and 32 filter queries), the `events` of every file under
//!   `serialization/systems/` (JSON and msgpack, read and written back to the
//!   same tree), `unit/registry/constants.json` (the `EventType` members and
//!   flags).
//! * `tests/events/test_datatypes.py` and `tests/events/test_filter.py` of
//!   upstream, ported case by case (same names, snake_case); the example system
//!   is `fixtures/upstream_tests/events/example_system.msgpack`.
//! * Unit tests for every quirk of the package (Q-O1, Q-O2).

use pooltool::compat::IndexMap;
use pooltool::error::Error;
use pooltool::events::datatypes::{Agent, AgentType, Cushion, Event, EventType, Object};
use pooltool::events::factory::*;
use pooltool::events::filter::{
    by_ball, by_time, by_type, filter_ball, filter_events, filter_time, filter_type,
};
use pooltool::events::utils::{EVENT_TYPE_TO_BALL_INDICES, event_type_to_ball_indices};
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::datatypes::NullObject;
use pooltool::objects::table::components::{CircularCushionSegment, LinearCushionSegment, Pocket};
use pooltool::serialize::{SerializeFormat, Structure, Value, from_json, from_msgpack};
use pooltool::testkit::fixtures::{self, load_json};
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The fixture JSON as a [`Value`] tree: the strings `"NaN"`, `"Infinity"` and
/// `"-Infinity"` (README: non-finite floats) are floats.
fn to_value(v: &J) -> Value {
    match v {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().expect("f64")),
        },
        J::String(s) => match s.as_str() {
            "NaN" => Value::Float(f64::NAN),
            "Infinity" => Value::Float(f64::INFINITY),
            "-Infinity" => Value::Float(f64::NEG_INFINITY),
            other => Value::Str(other.to_string()),
        },
        J::Array(items) => Value::List(items.iter().map(to_value).collect()),
        J::Object(map) => Value::Map(map.iter().map(|(k, x)| (k.clone(), to_value(x))).collect()),
    }
}

/// Path of the first difference of two trees (for messages).
fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::List(x), Value::List(y)) => {
            if x.len() != y.len() {
                return format!("{path}: length {} vs {}", x.len(), y.len());
            }
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return first_diff(p, q, &format!("{path}[{i}]"));
                }
            }
            format!("{path}: equal")
        }
        (Value::Map(x), Value::Map(y)) => {
            let kx: Vec<&String> = x.keys().collect();
            let ky: Vec<&String> = y.keys().collect();
            if kx != ky {
                return format!("{path}: keys {kx:?} vs {ky:?}");
            }
            for (k, p) in x {
                if *p != y[k] {
                    return first_diff(p, &y[k], &format!("{path}.{k}"));
                }
            }
            format!("{path}: equal")
        }
        _ => format!("{path}: {a:?} vs {b:?}"),
    }
}

fn events_of(v: &Value, fmt: SerializeFormat) -> Vec<Event> {
    Vec::<Event>::structure(v, fmt).expect("events structure")
}

fn example_events() -> Vec<Event> {
    let path = fixtures::path("upstream_tests/events/example_system.msgpack");
    let v = from_msgpack(&path).expect("example_system.msgpack");
    events_of(v.get("events").expect("events"), SerializeFormat::MSGPACK)
}

fn first_of(events: &[Event], t: EventType) -> &Event {
    events
        .iter()
        .find(|e| e.event_type == t)
        .unwrap_or_else(|| panic!("no {t} event"))
}

fn err_of<T: std::fmt::Debug>(r: Result<T, Error>) -> Error {
    r.expect_err("expected an error")
}

fn value_error(r: Result<impl std::fmt::Debug, Error>, needle: &str) {
    let e = err_of(r);
    assert_eq!(e.python_name(), "ValueError", "{e}");
    assert!(
        e.message().contains(needle),
        "{:?} lacks {needle:?}",
        e.message()
    );
}

// ---------------------------------------------------------------------------
// Upstream tests/events/test_datatypes.py
// ---------------------------------------------------------------------------

#[test]
fn test_get_ball_success() {
    let events = example_events();
    let event = first_of(&events, EventType::BALL_BALL);

    let cue_ball = event.get_ball("cue", false).unwrap();
    assert_eq!(cue_ball.id, "cue");

    let ball_1_initial = event.get_ball("1", true).unwrap();
    assert_eq!(ball_1_initial.id, "1");
}

#[test]
fn test_get_ball_no_ball_in_event() {
    let events = example_events();
    let null_event = &events[0];
    assert_eq!(null_event.event_type, EventType::NONE);

    value_error(
        null_event.get_ball("dummy", true),
        "does not involve a Ball",
    );
}

#[test]
fn test_get_ball_wrong_id() {
    let events = example_events();
    let event = first_of(&events, EventType::STICK_BALL);

    value_error(event.get_ball("1", true), "No agent of type ball");
}

#[test]
fn test_get_cushion_success() {
    let events = example_events();
    let linear_event = first_of(&events, EventType::BALL_LINEAR_CUSHION);
    match linear_event.get_cushion("6").unwrap() {
        Some(Cushion::Linear(c)) => assert_eq!(c.id, "6"),
        other => panic!("expected a linear cushion, got {other:?}"),
    }

    let circular_event = first_of(&events, EventType::BALL_CIRCULAR_CUSHION);
    match circular_event.get_cushion("8t").unwrap() {
        Some(Cushion::Circular(c)) => assert_eq!(c.id, "8t"),
        other => panic!("expected a circular cushion, got {other:?}"),
    }
}

#[test]
fn test_get_cushion_not_in_event() {
    let events = example_events();
    let event = first_of(&events, EventType::BALL_BALL);
    value_error(event.get_cushion("8t"), "does not involve a cushion");
}

#[test]
fn test_get_pocket_success() {
    let events = example_events();
    let pocket_event = first_of(&events, EventType::BALL_POCKET);
    let pocket = pocket_event.get_pocket("rt", false).unwrap();
    assert_eq!(pocket.id, "rt");
}

#[test]
fn test_get_pocket_not_in_event() {
    let events = example_events();
    let event = first_of(&events, EventType::BALL_BALL);
    value_error(
        event.get_pocket("rt", true),
        "Event of type ball_ball does not involve a Pocket",
    );
}

#[test]
fn test_get_pocket_missing_id() {
    let events = example_events();
    let pocket_event = first_of(&events, EventType::BALL_POCKET);
    value_error(
        pocket_event.get_pocket("non_existent_pocket_id", true),
        "No agent of type pocket with ID 'non_existent_pocket_id'",
    );
}

// ---------------------------------------------------------------------------
// Upstream tests/events/test_filter.py
// ---------------------------------------------------------------------------

struct Setup {
    ball1: Ball,
    ball2: Ball,
    ball3: Ball,
    cue: Cue,
    cushion: LinearCushionSegment,
    events: Vec<Event>,
}

fn setup() -> Setup {
    let ball1 = Ball::dummy("1");
    let ball2 = Ball::dummy("2");
    let ball3 = Ball::dummy("3");
    // Cue ID is "1"
    let cue = Cue {
        id: "1".to_string(),
        ..Cue::default()
    };
    let cushion = LinearCushionSegment::dummy();
    let events = vec![
        null_event(0.0, false),
        stick_ball_collision(&cue, &ball2, 1.0, false),
        sliding_rolling_transition(&ball1, 2.0, false),
        ball_ball_collision(&ball1, &ball2, 3.0, false),
        sliding_rolling_transition(&ball1, 4.0, false),
        sliding_rolling_transition(&ball2, 5.0, false),
        rolling_stationary_transition(&ball2, 6.0, false),
        ball_ball_collision(&ball1, &ball3, 7.0, false),
        sliding_rolling_transition(&ball1, 8.0, false),
        sliding_rolling_transition(&ball3, 9.0, false),
        rolling_stationary_transition(&ball1, 10.0, false),
        ball_linear_cushion_collision(&ball3, &cushion, 12.0, false),
        null_event(f64::INFINITY, false),
    ];
    Setup {
        ball1,
        ball2,
        ball3,
        cue,
        cushion,
        events,
    }
}

#[test]
fn test_by_ball_single() {
    let s = setup();
    let (b1, b2, b3) = (&s.ball1, &s.ball2, &s.ball3);

    // Only events with
    let result = filter_ball(&s.events, "1", false);
    assert_eq!(
        result,
        vec![
            sliding_rolling_transition(b1, 2.0, false),
            ball_ball_collision(b1, b2, 3.0, false),
            sliding_rolling_transition(b1, 4.0, false),
            ball_ball_collision(b1, b3, 7.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            rolling_stationary_transition(b1, 10.0, false),
        ]
    );

    // Null events included
    let result_with_nonevents = filter_ball(&s.events, "1", true);
    assert_eq!(
        result_with_nonevents,
        vec![
            null_event(0.0, false),
            sliding_rolling_transition(b1, 2.0, false),
            ball_ball_collision(b1, b2, 3.0, false),
            sliding_rolling_transition(b1, 4.0, false),
            ball_ball_collision(b1, b3, 7.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            rolling_stationary_transition(b1, 10.0, false),
            null_event(f64::INFINITY, false),
        ]
    );

    // Cue stick is not in events, even though it has ID "1"
    assert!(!result.contains(&stick_ball_collision(&s.cue, b2, 1.0, false)));

    // Null cases
    assert_eq!(filter_ball(&s.events, "", false), vec![]);
    assert_eq!(filter_ball(&s.events, "fake", false), vec![]);
    assert_eq!(
        filter_ball(&s.events, "fake", true),
        vec![null_event(0.0, false), null_event(f64::INFINITY, false)]
    );
}

#[test]
fn test_by_ball_multi() {
    let s = setup();
    let (b1, b2, b3) = (&s.ball1, &s.ball2, &s.ball3);

    // Single element list works fine
    assert_eq!(
        filter_ball(&s.events, vec!["1"], false),
        vec![
            sliding_rolling_transition(b1, 2.0, false),
            ball_ball_collision(b1, b2, 3.0, false),
            sliding_rolling_transition(b1, 4.0, false),
            ball_ball_collision(b1, b3, 7.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            rolling_stationary_transition(b1, 10.0, false),
        ]
    );

    // Multi element cases (with nonevents)
    assert_eq!(
        filter_ball(&s.events, vec!["1", "2"], true),
        vec![
            null_event(0.0, false),
            stick_ball_collision(&s.cue, b2, 1.0, false),
            sliding_rolling_transition(b1, 2.0, false),
            ball_ball_collision(b1, b2, 3.0, false),
            sliding_rolling_transition(b1, 4.0, false),
            sliding_rolling_transition(b2, 5.0, false),
            rolling_stationary_transition(b2, 6.0, false),
            ball_ball_collision(b1, b3, 7.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            rolling_stationary_transition(b1, 10.0, false),
            null_event(f64::INFINITY, false),
        ]
    );

    // Null cases
    assert_eq!(filter_ball(&s.events, Vec::<&str>::new(), false), vec![]);
    assert_eq!(filter_ball(&s.events, vec!["fake", "fake2"], false), vec![]);
    assert_eq!(
        filter_ball(&s.events, vec!["fake", "fake2"], true),
        vec![null_event(0.0, false), null_event(f64::INFINITY, false)]
    );
}

#[test]
fn test_by_type_single() {
    let s = setup();
    let (b1, b2, b3) = (&s.ball1, &s.ball2, &s.ball3);

    assert_eq!(
        filter_type(&s.events, EventType::STICK_BALL),
        vec![stick_ball_collision(&s.cue, b2, 1.0, false)]
    );

    assert_eq!(
        filter_type(&s.events, EventType::SLIDING_ROLLING),
        vec![
            sliding_rolling_transition(b1, 2.0, false),
            sliding_rolling_transition(b1, 4.0, false),
            sliding_rolling_transition(b2, 5.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            sliding_rolling_transition(b3, 9.0, false),
        ]
    );
}

#[test]
fn test_by_type_multi() {
    let s = setup();
    let (b1, b2, b3) = (&s.ball1, &s.ball2, &s.ball3);

    assert_eq!(
        filter_type(
            &s.events,
            vec![EventType::STICK_BALL, EventType::SLIDING_ROLLING]
        ),
        vec![
            stick_ball_collision(&s.cue, b2, 1.0, false),
            sliding_rolling_transition(b1, 2.0, false),
            sliding_rolling_transition(b1, 4.0, false),
            sliding_rolling_transition(b2, 5.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            sliding_rolling_transition(b3, 9.0, false),
        ]
    );
}

#[test]
fn test_by_time() {
    let s = setup();
    let (b1, b2, b3) = (&s.ball1, &s.ball2, &s.ball3);

    // After t (non-inclusive)
    assert_eq!(
        filter_time(&s.events, 4.0, true).unwrap(),
        vec![
            sliding_rolling_transition(b2, 5.0, false),
            rolling_stationary_transition(b2, 6.0, false),
            ball_ball_collision(b1, b3, 7.0, false),
            sliding_rolling_transition(b1, 8.0, false),
            sliding_rolling_transition(b3, 9.0, false),
            rolling_stationary_transition(b1, 10.0, false),
            ball_linear_cushion_collision(b3, &s.cushion, 12.0, false),
            null_event(f64::INFINITY, false),
        ]
    );

    // Before t (non-inclusive)
    assert_eq!(
        filter_time(&s.events, 4.0, false).unwrap(),
        vec![
            null_event(0.0, false),
            stick_ball_collision(&s.cue, b2, 1.0, false),
            sliding_rolling_transition(b1, 2.0, false),
            ball_ball_collision(b1, b2, 3.0, false),
        ]
    );

    // Fails if not sorted
    let reversed: Vec<Event> = s.events.iter().rev().cloned().collect();
    value_error(filter_time(&reversed, 4.0, true), "chronological");
}

#[test]
fn test_chaining() {
    let s = setup();
    let (b1, b3) = (&s.ball1, &s.ball3);
    let b2 = &s.ball2;

    let filter_result = filter_events(
        &s.events,
        vec![
            by_ball(vec!["2", "3"], false),
            by_time(3.0, true),
            by_type(vec![
                EventType::BALL_LINEAR_CUSHION,
                EventType::SLIDING_ROLLING,
                EventType::BALL_BALL,
            ]),
        ],
    )
    .unwrap();

    assert_eq!(
        filter_result,
        vec![
            sliding_rolling_transition(b2, 5.0, false),
            ball_ball_collision(b1, b3, 7.0, false),
            sliding_rolling_transition(b3, 9.0, false),
            ball_linear_cushion_collision(b3, &s.cushion, 12.0, false),
        ]
    );
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

#[test]
fn event_type_members_and_flags_match_the_registry() {
    let c = load_json("unit/registry/constants.json");
    let members = c["event_types"].as_object().expect("event_types");
    assert_eq!(members.len(), EventType::ALL.len());
    for ((name, value), t) in members.iter().zip(EventType::ALL) {
        assert_eq!(t.name(), name);
        assert_eq!(t.value(), value.as_str().unwrap());
        assert_eq!(EventType::from_value(t.value()).unwrap(), *t);
    }
    let flags = c["event_type_flags"].as_object().expect("flags");
    assert_eq!(flags.len(), EventType::ALL.len());
    for t in EventType::ALL {
        let f = &flags[t.value()];
        let get = |k: &str| f[k].as_bool().unwrap_or_else(|| panic!("{t} {k}"));
        assert_eq!(t.is_collision(), get("is_collision"), "{t} is_collision");
        assert_eq!(t.is_transition(), get("is_transition"), "{t} is_transition");
        assert_eq!(t.has_ball(), get("has_ball"), "{t} has_ball");
        assert_eq!(t.has_cushion(), get("has_cushion"), "{t} has_cushion");
        assert_eq!(t.has_pocket(), get("has_pocket"), "{t} has_pocket");
        assert_eq!(t.has_stick(), get("has_stick"), "{t} has_stick");
    }
}

#[test]
fn agent_type_members() {
    let names: Vec<&str> = AgentType::ALL.iter().map(|t| t.value()).collect();
    assert_eq!(
        names,
        [
            "null",
            "cue",
            "ball",
            "pocket",
            "linear_cushion_segment",
            "circular_cushion_segment"
        ]
    );
    let e = AgentType::from_value("table").unwrap_err();
    assert_eq!(e.python_name(), "ValueError");
    assert_eq!(e.message(), "'table' is not a valid AgentType");
}

#[test]
fn event_type_to_ball_indices_table() {
    assert_eq!(EVENT_TYPE_TO_BALL_INDICES.len(), 11);
    assert!(event_type_to_ball_indices(EventType::NONE).is_none());
    assert_eq!(
        event_type_to_ball_indices(EventType::BALL_BALL),
        Some(&[0usize, 1][..])
    );
    assert_eq!(
        event_type_to_ball_indices(EventType::STICK_BALL),
        Some(&[1usize][..])
    );
    for t in EventType::ALL {
        let expected_has = *t != EventType::NONE;
        assert_eq!(
            event_type_to_ball_indices(*t).is_some(),
            expected_has,
            "{t}"
        );
        // The listed agent index is a ball (or the event has two balls) for every
        // event type that has a ball.
        if let Some(idx) = event_type_to_ball_indices(*t) {
            assert!(!idx.is_empty() && idx.windows(2).all(|w| w[0] < w[1]));
        }
    }
}

/// The 21 events of the oracle's shot: round trip through the file layout, and
/// every filter query (indices of the event list).
#[test]
fn filters_json_queries() {
    let d = load_json("unit/events/filters.json");
    let value = to_value(&d["events"]);
    let events = events_of(&value, SerializeFormat::JSON);
    assert_eq!(events.len(), 21);
    // The oracle dumps the keys in its own order; reading what we write gives
    // the same events.
    let written = Value::List(
        events
            .iter()
            .map(|e| e.unstructure(SerializeFormat::JSON))
            .collect(),
    );
    assert_eq!(events_of(&written, SerializeFormat::JSON), events);

    let ball_ids: Vec<String> = d["ball_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_str().unwrap().to_string())
        .collect();
    assert_eq!(ball_ids, ["cue", "1"]);

    fn build(q: &J) -> pooltool::events::filter::FilterFunc {
        if let Some(chain) = q.get("chain") {
            // `filter_events(events, *funcs)`: the chain is applied in order.
            let funcs: Vec<_> = chain.as_array().unwrap().iter().map(build).collect();
            return Box::new(move |events: &[Event]| {
                let mut r = events.to_vec();
                for f in &funcs {
                    r = f(&r)?;
                }
                Ok(r)
            });
        }
        if let Some(types) = q.get("by_type") {
            let types: Vec<EventType> = types
                .as_array()
                .unwrap()
                .iter()
                .map(|t| EventType::from_value(t.as_str().unwrap()).unwrap())
                .collect();
            return by_type(types);
        }
        if let Some(ids) = q.get("by_ball") {
            let ids: Vec<String> = ids
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b.as_str().unwrap().to_string())
                .collect();
            return by_ball(ids, q["keep_nonevent"].as_bool().unwrap());
        }
        if let Some(t) = q.get("by_time") {
            return by_time(fixtures::f64_of(t), q["after"].as_bool().unwrap());
        }
        panic!("unknown query {q}");
    }

    let queries = d["queries"].as_array().unwrap();
    assert_eq!(queries.len(), 32);
    for q in queries {
        let f = build(&q["query"]);
        let got = f(&events).unwrap();
        let expected: Vec<Event> = q["indices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| events[i.as_u64().unwrap() as usize].clone())
            .collect();
        assert_eq!(got, expected, "query {}", q["query"]);
        // The filter functions are also the module-level functions.
        if let Some(types) = q["query"].get("by_type") {
            let types: Vec<EventType> = types
                .as_array()
                .unwrap()
                .iter()
                .map(|t| EventType::from_value(t.as_str().unwrap()).unwrap())
                .collect();
            assert_eq!(filter_type(&events, types), expected);
        }
    }
}

/// Every system file of the oracle: the `events` read from the file and written
/// back give the same tree (so the same bytes).
#[test]
fn serialization_events_round_trip() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&fixtures::path("serialization/systems"), &mut files);
    assert!(files.len() > 200, "{} files", files.len());

    let (mut n_files, mut n_events, mut n_int) = (0, 0, 0);
    for path in &files {
        let (fmt, v) = match path.extension().and_then(|e| e.to_str()) {
            Some("json") => (SerializeFormat::JSON, from_json(path).unwrap()),
            Some("msgpack") => (SerializeFormat::MSGPACK, from_msgpack(path).unwrap()),
            _ => continue,
        };
        let systems: Vec<&Value> = match v.get("multisystem") {
            Some(Value::List(items)) => items.iter().collect(),
            _ => vec![&v],
        };
        for system in systems {
            let events = system
                .get("events")
                .unwrap_or_else(|| panic!("{}", path.display()));
            let mut parsed = events_of(events, fmt);
            // Q-E1: `simulate` starts with `null_event(time=0)`, an int, which
            // the file keeps as `0`; reading gives `0.0` (the flag is not read).
            let int_times: Vec<usize> = match events {
                Value::List(items) => items
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| matches!(e.get("time"), Some(Value::Int(_))))
                    .map(|(i, _)| i)
                    .collect(),
                _ => panic!("events is no list"),
            };
            for &i in &int_times {
                assert!(!parsed[i].time_is_int);
                assert_eq!(parsed[i].time, 0.0);
                parsed[i].time_is_int = true;
            }
            n_int += int_times.len();
            let written = Value::List(parsed.iter().map(|e| e.unstructure(fmt)).collect());
            assert!(
                written == *events,
                "{} events differ at {}",
                path.display(),
                first_diff(&written, events, "events")
            );
            n_events += parsed.len();
        }
        n_files += 1;
    }
    assert!(
        n_files > 200 && n_events > 500,
        "{n_files} files, {n_events} events"
    );
    assert!(n_int > 0, "no file has an int time (Q-E1)");
}

// ---------------------------------------------------------------------------
// Quirks and unit tests
// ---------------------------------------------------------------------------

/// Q-O1: `Event.get_stick` checks `has_pocket()` and looks for a pocket agent.
#[test]
fn get_stick_looks_for_a_pocket_quirk_q_o1() {
    let events = example_events();

    // A stick-ball event has a stick agent, and get_stick still refuses it.
    let stick_event = first_of(&events, EventType::STICK_BALL);
    assert!(stick_event.event_type.has_stick());
    value_error(
        stick_event.get_stick("cue_stick"),
        "Event of type stick_ball does not involve a Pocket.",
    );

    // A ball-pocket event answers with the initial state of the pocket.
    let pocket_event = first_of(&events, EventType::BALL_POCKET);
    let pocket = pocket_event
        .get_stick("rt")
        .unwrap()
        .expect("initial pocket");
    assert_eq!(pocket.id, "rt");
    value_error(
        pocket_event.get_stick("cue_stick"),
        "No agent of type pocket",
    );
}

/// Q-O2: only ball and pocket agents keep their `final` state when read.
#[test]
fn final_is_dropped_for_other_agents_on_reading_quirk_q_o2() {
    let events = example_events();
    let stick_event = first_of(&events, EventType::STICK_BALL);
    let fmt = SerializeFormat::JSON;

    // The stick agent of a real file has no final state; give it one.
    let mut with_final = stick_event.clone();
    let cue = with_final.agents[0].initial.clone().expect("cue initial");
    with_final.agents[0].final_ = Some(cue);
    let read = Event::structure(&with_final.unstructure(fmt), fmt).unwrap();
    assert!(read.agents[0].final_.is_none());
    assert!(read.agents[1].final_.is_some()); // the ball keeps it
    assert_ne!(read, with_final);
}

fn agent_value(
    id: &str,
    agent_type: &str,
    initial: Option<Value>,
    fin: Option<Option<Value>>,
) -> Value {
    let mut m: IndexMap<String, Value> = IndexMap::new();
    m.insert("id".into(), Value::Str(id.into()));
    m.insert("agent_type".into(), Value::Str(agent_type.into()));
    if let Some(i) = initial {
        m.insert("initial".into(), i);
    }
    if let Some(f) = fin {
        m.insert("final".into(), f.unwrap_or(Value::Null));
    }
    Value::Map(m)
}

#[test]
fn agent_structuring_requires_and_ignores_keys_like_the_upstream_hook() {
    let fmt = SerializeFormat::JSON;
    let dummy = NullObject::default().unstructure(fmt);

    // A null agent needs neither `initial` nor `final`, and ignores both.
    let a = Agent::structure(&agent_value("dummy", "null", None, None), fmt).unwrap();
    assert_eq!(a, Agent::new("dummy", AgentType::NULL));
    let a = Agent::structure(
        &agent_value(
            "dummy",
            "null",
            Some(dummy.clone()),
            Some(Some(dummy.clone())),
        ),
        fmt,
    )
    .unwrap();
    assert!(a.initial.is_none() && a.final_.is_none());

    // A ball agent needs `initial` and `final` keys (null is fine).
    let e = err_of(Agent::structure(
        &agent_value("1", "ball", None, Some(None)),
        fmt,
    ));
    assert_eq!(e.python_name(), "KeyError");
    let e = err_of(Agent::structure(
        &agent_value("1", "ball", Some(Value::Null), None),
        fmt,
    ));
    assert_eq!(e.python_name(), "KeyError");
    let a = Agent::structure(
        &agent_value("1", "ball", Some(Value::Null), Some(None)),
        fmt,
    )
    .unwrap();
    assert!(a.initial.is_none() && a.final_.is_none());

    // A cue agent needs `initial` but not `final`.
    let cue = Cue::default().unstructure(fmt);
    let a = Agent::structure(&agent_value("cue_stick", "cue", Some(cue), None), fmt).unwrap();
    assert!(matches!(a.initial, Some(Object::Cue(_))) && a.final_.is_none());

    // An unknown agent type is a ValueError; an agent that is no dict a TypeError.
    let e = err_of(Agent::structure(
        &agent_value("x", "table", None, None),
        fmt,
    ));
    assert_eq!(e.python_name(), "ValueError");
    let e = err_of(Agent::structure(&Value::Int(3), fmt));
    assert_eq!(e.python_name(), "TypeError");

    // Inside an event the failure is the cattrs class validation error.
    let mut m: IndexMap<String, Value> = IndexMap::new();
    m.insert("event_type".into(), Value::Str("none".into()));
    m.insert(
        "agents".into(),
        Value::List(vec![agent_value("1", "ball", None, None)]),
    );
    m.insert("time".into(), Value::Float(0.0));
    let e = err_of(Event::structure(&Value::Map(m), fmt));
    assert_eq!(e.python_name(), "ClassValidationError");
}

#[test]
fn agent_set_initial_and_final_copy_the_object_and_drop_ball_history() {
    let mut ball = Ball::dummy("1");
    ball.history.add(&BallState::default()).unwrap();
    assert!(!ball.history.empty());

    let agent = Agent::from_object(&ball, true);
    assert_eq!(agent.id, "1");
    assert_eq!(agent.agent_type, AgentType::BALL);
    let initial = agent.initial.as_ref().and_then(Object::as_ball).unwrap();
    assert!(initial.history.empty());
    assert!(agent.final_.is_none());
    assert!(!ball.history.empty()); // the original is untouched

    // set_final on a moved ball
    let mut agent = agent;
    let mut moved = ball.copy(false);
    moved.state.rvw[1] = [1.0, 2.0, 3.0];
    agent.set_final(&moved).unwrap();
    let fin = agent.final_.as_ref().and_then(Object::as_ball).unwrap();
    assert_eq!(fin.state.rvw[1], [1.0, 2.0, 3.0]);
    assert!(fin.history.empty());

    // Without set_initial nothing is stored
    let agent = Agent::from_object(&ball, false);
    assert!(agent.initial.is_none() && agent.final_.is_none());

    // Other objects are copied whole
    let mut pocket = Pocket::dummy();
    pocket.add("1");
    let agent = Agent::from_object(&pocket, true);
    assert_eq!(agent.agent_type, AgentType::POCKET);
    pocket.add("2");
    assert_eq!(
        agent
            .initial
            .as_ref()
            .and_then(Object::as_pocket)
            .unwrap()
            .contains
            .len(),
        1
    );

    // A null agent stores nothing, even when asked
    let mut agent = Agent::from_object(&NullObject::default(), true);
    assert_eq!(
        (agent.id.as_str(), agent.agent_type),
        ("dummy", AgentType::NULL)
    );
    assert!(agent.initial.is_none());
    agent.set_final(&NullObject::default()).unwrap();
    assert!(agent.final_.is_none());

    // `assert isinstance(obj, Ball)` for a ball agent
    let mut agent = Agent::new("1", AgentType::BALL);
    let e = err_of(agent.set_initial(&Pocket::dummy()));
    assert_eq!(e.python_name(), "AssertionError");
    assert!(agent.initial.is_none());

    // The object type decides the agent type
    assert_eq!(
        Agent::from_object(&Cue::default(), false).agent_type,
        AgentType::CUE
    );
    assert_eq!(
        Agent::from_object(&LinearCushionSegment::dummy(), false).agent_type,
        AgentType::LINEAR_CUSHION_SEGMENT
    );
    assert_eq!(
        Agent::from_object(&CircularCushionSegment::dummy(), false).agent_type,
        AgentType::CIRCULAR_CUSHION_SEGMENT
    );
}

#[test]
fn missing_state_message() {
    let ball = Ball::dummy("1");
    let event = ball_ball_collision(&ball, &Ball::dummy("2"), 1.0, false);
    let e = err_of(event.get_ball("1", true));
    assert_eq!(e.python_name(), "ValueError");
    assert_eq!(e.message(), "Agent '1' has no initial state in this event.");
    let e = err_of(event.get_ball("2", false));
    assert_eq!(e.message(), "Agent '2' has no final state in this event.");
    let e = err_of(event.get_ball("3", true));
    assert_eq!(
        e.message(),
        "No agent of type ball with ID '3' found in this event."
    );
}

#[test]
fn get_cushion_of_an_unresolved_event_is_none_and_ids_are_searched() {
    let ball = Ball::dummy("1");
    let lin = LinearCushionSegment::dummy();
    let circ = CircularCushionSegment::dummy();

    let event = ball_linear_cushion_collision(&ball, &lin, 1.0, false);
    assert_eq!(event.get_cushion("dummy").unwrap(), None);
    let event = ball_linear_cushion_collision(&ball, &lin, 1.0, true);
    assert_eq!(
        event.get_cushion("dummy").unwrap(),
        Some(Cushion::Linear(&lin))
    );
    let event = ball_circular_cushion_collision(&ball, &circ, 1.0, true);
    assert_eq!(
        event.get_cushion("dummy").unwrap(),
        Some(Cushion::Circular(&circ))
    );
    value_error(
        event.get_cushion("nope"),
        "No agent of linear/circular cushion with ID 'nope' found in this event.",
    );
}

#[test]
fn factories_build_the_events_of_their_names() {
    let ball = Ball::dummy("1");
    let other = Ball::dummy("2");
    let cue = Cue::default();
    let pocket = Pocket::dummy();
    let lin = LinearCushionSegment::dummy();
    let circ = CircularCushionSegment::dummy();

    #[allow(clippy::type_complexity)]
    let cases: Vec<(Event, EventType, Vec<(&str, AgentType)>)> = vec![
        (
            null_event(1.5, false),
            EventType::NONE,
            vec![("dummy", AgentType::NULL)],
        ),
        (
            ball_ball_collision(&ball, &other, 1.5, false),
            EventType::BALL_BALL,
            vec![("1", AgentType::BALL), ("2", AgentType::BALL)],
        ),
        (
            ball_linear_cushion_collision(&ball, &lin, 1.5, false),
            EventType::BALL_LINEAR_CUSHION,
            vec![
                ("1", AgentType::BALL),
                ("dummy", AgentType::LINEAR_CUSHION_SEGMENT),
            ],
        ),
        (
            ball_circular_cushion_collision(&ball, &circ, 1.5, false),
            EventType::BALL_CIRCULAR_CUSHION,
            vec![
                ("1", AgentType::BALL),
                ("dummy", AgentType::CIRCULAR_CUSHION_SEGMENT),
            ],
        ),
        (
            ball_pocket_collision(&ball, &pocket, 1.5, false),
            EventType::BALL_POCKET,
            vec![("1", AgentType::BALL), ("dummy", AgentType::POCKET)],
        ),
        (
            stick_ball_collision(&cue, &ball, 1.5, false),
            EventType::STICK_BALL,
            vec![("cue_stick", AgentType::CUE), ("1", AgentType::BALL)],
        ),
        (
            ball_off_table_collision(&ball, 1.5, false),
            EventType::BALL_OFF_TABLE,
            vec![("1", AgentType::BALL)],
        ),
        (
            ball_table_collision(&ball, 1.5, false),
            EventType::BALL_TABLE,
            vec![("1", AgentType::BALL)],
        ),
        (
            spinning_stationary_transition(&ball, 1.5, false),
            EventType::SPINNING_STATIONARY,
            vec![("1", AgentType::BALL)],
        ),
        (
            rolling_stationary_transition(&ball, 1.5, false),
            EventType::ROLLING_STATIONARY,
            vec![("1", AgentType::BALL)],
        ),
        (
            rolling_spinning_transition(&ball, 1.5, false),
            EventType::ROLLING_SPINNING,
            vec![("1", AgentType::BALL)],
        ),
        (
            sliding_rolling_transition(&ball, 1.5, false),
            EventType::SLIDING_ROLLING,
            vec![("1", AgentType::BALL)],
        ),
    ];
    assert_eq!(cases.len(), EventType::ALL.len());
    for (event, t, agents) in cases {
        assert_eq!(event.event_type, t);
        assert_eq!(event.time, 1.5);
        let got: Vec<(&str, AgentType)> = event
            .agents
            .iter()
            .map(|a| (a.id.as_str(), a.agent_type))
            .collect();
        assert_eq!(got, agents, "{t}");
        assert!(
            event
                .agents
                .iter()
                .all(|a| a.initial.is_none() && a.final_.is_none())
        );
        assert_eq!(
            event.ids(),
            agents
                .iter()
                .map(|(i, _)| i.to_string())
                .collect::<Vec<_>>()
        );
    }

    // set_initial=True fills `initial` of every agent but the null agent's.
    let event = ball_pocket_collision(&ball, &pocket, 1.5, true);
    assert!(
        event
            .agents
            .iter()
            .all(|a| a.initial.is_some() && a.final_.is_none())
    );
    assert!(null_event(0.0, true).agents[0].initial.is_none());
    assert_eq!(event.get_ball("1", true).unwrap().id, "1");
}

#[test]
fn by_time_non_chronological_and_event_repr() {
    let ball = Ball::dummy("1");
    let events = vec![
        sliding_rolling_transition(&ball, 2.0, false),
        sliding_rolling_transition(&ball, 1.0, false),
    ];
    value_error(
        by_time(0.0, true)(&events),
        "Event lists must be chronological",
    );
    // Equal times keep the list chronological.
    let events = vec![
        sliding_rolling_transition(&ball, 1.0, false),
        sliding_rolling_transition(&ball, 1.0, false),
    ];
    assert_eq!(by_time(0.0, true)(&events).unwrap().len(), 2);
    assert_eq!(by_time(1.0, true)(&events).unwrap().len(), 0);
    assert_eq!(by_time(1.0, false)(&events).unwrap().len(), 0);
    // No filter functions is the identity.
    assert_eq!(filter_events(&events, Vec::new()).unwrap(), events);

    let r = ball_ball_collision(&ball, &Ball::dummy("2"), 0.25, false).repr();
    let lines: Vec<&str> = r.lines().collect();
    assert!(lines[0].starts_with("<Event object at 0x"));
    assert_eq!(lines[1], " ├── type   : ball_ball");
    assert_eq!(lines[2], " ├── time   : 0.25");
    assert_eq!(lines[3], " └── agents : ('1', '2')");
    assert!(r.ends_with('\n'));
    let r = null_event(1.0, false).repr();
    assert!(r.contains(" └── agents : ('dummy',)"));
}

#[test]
fn copy_is_independent() {
    let ball = Ball::dummy("1");
    let event = ball_ball_collision(&ball, &Ball::dummy("2"), 1.0, true);
    let mut copy = event.copy();
    assert_eq!(copy, event);
    copy.time = 2.0;
    copy.agents[0].initial = None;
    assert_eq!(event.time, 1.0);
    assert!(event.agents[0].initial.is_some());
    let agent_copy = event.agents[1].copy();
    assert_eq!(agent_copy, event.agents[1]);
}

/// Q-E1: the integer time of `null_event(time=0)` is written as `0`, and is
/// equal to `0.0`.
#[test]
fn int_time_is_written_as_an_integer_quirk_q_e1() {
    let fmt = SerializeFormat::JSON;
    let event = null_event(0.0, false);
    assert_eq!(event.unstructure(fmt).get("time"), Some(&Value::Float(0.0)));
    let int_event = event.clone().with_int_time();
    assert_eq!(int_event.unstructure(fmt).get("time"), Some(&Value::Int(0)));
    assert_eq!(int_event, event); // 0 == 0.0
    // Reading gives a float again.
    let read = Event::structure(&int_event.unstructure(fmt), fmt).unwrap();
    assert!(!read.time_is_int);
    assert_eq!(read.unstructure(fmt).get("time"), Some(&Value::Float(0.0)));
}
