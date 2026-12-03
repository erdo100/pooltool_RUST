//! Work package C15: cushion resolvers (without Mathavan).
//!
//! * the fixture tables `fixtures/unit/resolve/{han2005, han_get_ball_cushion_*,
//!   resolve_sphere_half_space_collision*}.json` and every
//!   `ball_{linear,circular}_cushion__<model>__<variant>.json` (`make_kiss`,
//!   `solve` and `resolve` of every case; the Mathavan tables run through the
//!   shared `make_kiss` and `resolve` of this package, their `solve` is
//!   C16's): class `Unit` for one closed-form call, `Iter` where the path
//!   runs a root find (`make_kiss`, Stronge, Mathavan), CONTRACT.md 5.6;
//! * `fixtures/c15/*.json` (`oracle/gen_c15.py`): the random stress inputs of the
//!   upstream `test_make_kiss.py` (numpy `default_rng(42)` cannot be rebuilt in
//!   Rust) and 545 edge cases (zero divisors, asserts, NaN, degenerate cushions);
//! * the upstream pytest files `tests/physics/resolve/ball_cushion/
//!   {conftest, test_ball_cushion, test_make_kiss, test_make_kiss_circular}.py`,
//!   ported case by case; the parametrisation over `ball_lcushion_models`
//!   (the registry belongs to C21) is the seven models, listed here by hand;
//! * unit tests for every quirk ported.

#![allow(non_snake_case)]

use std::collections::HashMap;

use pooltool::compat::numpy::{allclose, isclose_default, linspace};
use pooltool::constants::{AIRBORNE, MIN_DIST, ROLLING, SLIDING, STATIONARY};
use pooltool::error::{Error, Result};
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use pooltool::objects::table::datatypes::Table;
use pooltool::objects::table::specs::PocketTableSpecs;
use pooltool::physics::dimensionality::Dim;
use pooltool::physics::resolve::ball_cushion::core::*;
use pooltool::physics::resolve::ball_cushion::han_2005::model::{
    Han2005Circular, Han2005Linear, han2005,
};
use pooltool::physics::resolve::ball_cushion::han_2005::properties::{
    get_ball_cushion_friction, get_ball_cushion_restitution,
};
use pooltool::physics::resolve::ball_cushion::impulse_frictional_inelastic::model::*;
use pooltool::physics::resolve::ball_cushion::mathavan_2010::model::{
    Mathavan2010Circular, Mathavan2010Linear,
};
use pooltool::physics::resolve::ball_cushion::stronge_compliant::model::*;
use pooltool::physics::resolve::ball_cushion::unrealistic::{
    UnrealisticCircular, UnrealisticLinear,
};
use pooltool::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use pooltool::physics::resolve::sphere_half_space_collision::{
    resolve_sphere_half_space_collision, resolve_sphere_half_space_collision_z_normal,
};
use pooltool::physics::utils::get_ball_energy;
use pooltool::ptmath;
use pooltool::testkit::fixtures::{
    Case, Value, agrees_given_sensitivity, f64_of, f64s, load_json, load_table, mat3, run_table,
    table_failures, vec3,
};
use pooltool::testkit::tol::{Tol, check_slice};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

type Rvw = [[f64; 3]; 3];

fn flat(m: &Rvw) -> Vec<f64> {
    m.iter().flatten().copied().collect()
}

fn params_of(v: &Value) -> BallParams {
    let g = |k: &str| f64_of(&v[k]);
    BallParams {
        m: g("m"),
        R: g("R"),
        u_s: g("u_s"),
        u_r: g("u_r"),
        u_sp_proportionality: g("u_sp_proportionality"),
        u_b: g("u_b"),
        e_b: g("e_b"),
        e_t: g("e_t"),
        e_c: g("e_c"),
        f_c: g("f_c"),
        g: g("g"),
    }
}

/// A ball without drawing a random orientation (`Ball::new` would draw from
/// the numpy stream).
fn make_ball(id: &str, state: BallState, params: BallParams) -> Ball {
    Ball::from_fields(
        id,
        state,
        params,
        None,
        BallOrientation {
            pos: [1.0; 4],
            sphere: [1.0, 0.0, 0.0, 0.0],
        },
        BallHistory::default(),
        BallHistory::default(),
    )
}

fn ball_of(v: &Value) -> Ball {
    let st = &v["state"];
    make_ball(
        v["id"].as_str().expect("id"),
        BallState::new(
            mat3(&st["rvw"]),
            st["s"].as_i64().expect("s"),
            f64_of(&st["t"]),
        ),
        params_of(&v["params"]),
    )
}

/// `Ball("cue")` of the upstream tests: default parameters, position NaN
/// until the test sets it.
fn cue_ball() -> Ball {
    make_ball("cue", BallState::default(), BallParams::default())
}

fn check_rvw(got: &Rvw, exp: &Value, tol: Tol, what: &str) -> std::result::Result<(), String> {
    check_slice(&flat(got), &flat(&mat3(exp)), tol, what)
}

/// `exp` is `{"id", "state": {"rvw", "s", "t"}}`.
fn check_ball(got: &Ball, exp: &Value, tol: Tol) -> std::result::Result<(), String> {
    if got.id != exp["id"].as_str().expect("id") {
        return Err(format!("id {} vs {}", got.id, exp["id"]));
    }
    let st = &exp["state"];
    check_rvw(&got.state.rvw, &st["rvw"], tol, "rvw")?;
    let s = st["s"].as_i64().expect("s");
    if got.state.s != s {
        return Err(format!("s {} vs {s}", got.state.s));
    }
    check_slice(&[got.state.t], &[f64_of(&st["t"])], Tol::Exact, "t")
}

/// A sensitivity witness (CONTRACT.md 5.6): the case's input and a function that
/// recomputes the stage from a perturbed copy of it.
type Witness<'a> = (&'a Value, &'a dyn Fn(&Value) -> Option<Vec<f64>>);

/// A stage of a model table: name, cushion id returned, class, call.
type Stage<'a> = (
    &'a str,
    Option<&'a str>,
    Tol,
    &'a dyn Fn(&mut Ball) -> Result<()>,
);

/// One recorded stage (`{"out": ...}` or `{"error": ...}`) against a call that
/// returned the ball. `cid` is the cushion id that `solve` and `resolve`
/// return next to the ball (`None`: the stage returns the ball alone).
///
/// `rerun` recomputes the stage from a perturbed copy of the case's input and
/// returns the flattened `rvw` of the ball (the sensitivity witness of
/// CONTRACT.md 5.6: off the reference platform, a stage that sits on a
/// threshold may differ by the spread that one-ulp changes of its input show).
fn check_stage(
    exp: &Value,
    got: Result<Ball>,
    cid: Option<&str>,
    tol: Tol,
    witness: Witness,
) -> std::result::Result<(), String> {
    let check_ball = |ball: &Ball, out: &Value, tol: Tol| {
        check_ball(ball, out, tol).or_else(|m| {
            let want: Vec<f64> = flat(&mat3(&out["state"]["rvw"]));
            if agrees_given_sensitivity(witness.0, &flat(&ball.state.rvw), &want, witness.1) {
                Ok(())
            } else {
                Err(m)
            }
        })
    };
    match (
        got,
        exp.get("out"),
        exp.get("error").and_then(|e| e.as_str()),
    ) {
        (Ok(ball), Some(out), None) => match cid {
            None => check_ball(&ball, out, tol),
            Some(cid) => {
                check_ball(&ball, &out[0], tol)?;
                if out[1]["id"].as_str() != Some(cid) {
                    return Err(format!("cushion id {} vs {cid}", out[1]["id"]));
                }
                Ok(())
            }
        },
        (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
        (Err(e), None, Some(name)) => {
            Err(format!("raised {} ({e}), expected {name}", e.python_name()))
        }
        (Ok(_), None, Some(name)) => Err(format!("returned, expected {name}")),
        (Err(e), Some(_), _) => Err(format!(
            "raised {} ({e}), expected a result",
            e.python_name()
        )),
        _ => Err("malformed stage".into()),
    }
}

fn table_named(cache: &mut HashMap<String, Table>, name: &str) -> Table {
    cache
        .entry(name.to_owned())
        .or_insert_with(|| Table::prebuilt(TableName::from_value(name).unwrap()).unwrap())
        .clone()
}

// ---------------------------------------------------------------------------
// the models, built from their fixture description
// ---------------------------------------------------------------------------

/// Mathavan's models (C16) as they are before C21 wires them to the traits:
/// inherent `solve`, `model` and `dim`. The wrappers make them usable through
/// the `Core*` traits of this package (the orphan rule forbids implementing
/// the traits for the C16 types in a test crate), so that the shared
/// `make_kiss` and the upstream tests also run over them.
struct MathL(Mathavan2010Linear);
struct MathC(Mathavan2010Circular);

impl CoreBallLCushionCollision for MathL {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        self.0.solve(ball, cushion)
    }
}
impl BallLCushionCollisionStrategy for MathL {
    fn model(&self) -> BallLCushionModel {
        self.0.model()
    }
    fn dim(&self) -> Dim {
        self.0.dim()
    }
}
impl CoreBallCCushionCollision for MathC {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        self.0.solve(ball, cushion)
    }
}
impl BallCCushionCollisionStrategy for MathC {
    fn model(&self) -> BallCCushionModel {
        self.0.model()
    }
    fn dim(&self) -> Dim {
        self.0.dim()
    }
}

/// The parameters of a model description (`omega_ratio`, `restitution`,
/// `max_steps`, `delta_p`; the others are class defaults).
fn pf(params: &Value, key: &str) -> Option<f64> {
    params.get(key).map(f64_of)
}

fn lmodel(name: &str, params: &Value) -> Box<dyn BallLCushionCollisionStrategy> {
    let omega_ratio = pf(params, "omega_ratio").unwrap_or(DEFAULT_OMEGA_RATIO);
    let restitution = params
        .get("restitution")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    match name {
        "mathavan_2010" => {
            let d = Mathavan2010Linear::default();
            Box::new(MathL(Mathavan2010Linear::new(
                params
                    .get("max_steps")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d.max_steps),
                pf(params, "delta_p").unwrap_or(d.delta_p),
            )))
        }
        "han_2005" => Box::new(Han2005Linear),
        "impulse_frictional_inelastic_2d" => Box::new(ImpulseFrictionalInelasticLinear2D),
        "impulse_frictional_inelastic_3d" => Box::new(ImpulseFrictionalInelasticLinear3D),
        "stronge_compliant_2d" => Box::new(StrongeCompliantLinear2D { omega_ratio }),
        "stronge_compliant_3d" => Box::new(StrongeCompliantLinear3D { omega_ratio }),
        "unrealistic" => Box::new(UnrealisticLinear { restitution }),
        other => panic!("unknown ball-linear cushion model {other}"),
    }
}

fn cmodel(name: &str, params: &Value) -> Box<dyn BallCCushionCollisionStrategy> {
    let omega_ratio = pf(params, "omega_ratio").unwrap_or(DEFAULT_OMEGA_RATIO);
    let restitution = params
        .get("restitution")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    match name {
        "mathavan_2010" => {
            let d = Mathavan2010Circular::default();
            Box::new(MathC(Mathavan2010Circular::new(
                params
                    .get("max_steps")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d.max_steps),
                pf(params, "delta_p").unwrap_or(d.delta_p),
            )))
        }
        "han_2005" => Box::new(Han2005Circular),
        "impulse_frictional_inelastic_2d" => Box::new(ImpulseFrictionalInelasticCircular2D),
        "impulse_frictional_inelastic_3d" => Box::new(ImpulseFrictionalInelasticCircular3D),
        "stronge_compliant_2d" => Box::new(StrongeCompliantCircular2D { omega_ratio }),
        "stronge_compliant_3d" => Box::new(StrongeCompliantCircular3D { omega_ratio }),
        "unrealistic" => Box::new(UnrealisticCircular { restitution }),
        other => panic!("unknown ball-circular cushion model {other}"),
    }
}

/// The seven models of the registry, default parameters, in registry order
/// (Python: `ball_lcushion_models.values()` instantiated with `()`).
fn all_lmodels() -> Vec<Box<dyn BallLCushionCollisionStrategy>> {
    [
        "mathavan_2010",
        "han_2005",
        "impulse_frictional_inelastic_2d",
        "impulse_frictional_inelastic_3d",
        "stronge_compliant_2d",
        "stronge_compliant_3d",
        "unrealistic",
    ]
    .iter()
    .map(|n| lmodel(n, &Value::Null))
    .collect()
}

// ---------------------------------------------------------------------------
// fixture tables: the pure functions
// ---------------------------------------------------------------------------

#[test]
fn fixture_han2005() {
    let t = load_table("unit/resolve/han2005.json");
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let got = han2005(
            &mat3(&i["rvw"]),
            &vec3(&i["xy_normal"]),
            f64_of(&i["R"]),
            f64_of(&i["m"]),
            f64_of(&i["h"]),
            f64_of(&i["e_c"]),
            f64_of(&i["f_c"]),
        );
        match (got, &case.out, &case.error) {
            (Ok(rvw), Some(out), None) => check_rvw(&rvw, out, Tol::Chain, "rvw"),
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (got, ..) => Err(format!(
                "got {got:?}, expected {:?} {:?}",
                case.out, case.error
            )),
        }
    });
}

#[test]
fn fixture_han_get_ball_cushion_restitution_and_friction() {
    let t = load_table("unit/resolve/han_get_ball_cushion_restitution.json");
    run_table(&t, |case: &Case| {
        let got =
            get_ball_cushion_restitution(&mat3(&case.input["rvw"]), f64_of(&case.input["e_c"]));
        check_slice(
            &[got],
            &[f64_of(case.out.as_ref().unwrap())],
            Tol::Exact,
            "e",
        )
    });
    let t = load_table("unit/resolve/han_get_ball_cushion_friction.json");
    run_table(&t, |case: &Case| {
        let got = get_ball_cushion_friction(&mat3(&case.input["rvw"]), f64_of(&case.input["f_c"]));
        check_slice(
            &[got],
            &[f64_of(case.out.as_ref().unwrap())],
            Tol::Exact,
            "mu",
        )
    });
}

#[test]
fn fixture_resolve_sphere_half_space_collision() {
    let t = load_table("unit/resolve/resolve_sphere_half_space_collision.json");
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let mut rvw = mat3(&i["rvw"]);
        let got = resolve_sphere_half_space_collision(
            &vec3(&i["normal"]),
            &mut rvw,
            f64_of(&i["R"]),
            f64_of(&i["mu_k"]),
            f64_of(&i["e"]),
        );
        match (got, &case.out, &case.error) {
            (Ok(()), Some(out), None) => check_rvw(&rvw, out, Tol::Unit, "rvw"),
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (got, ..) => Err(format!(
                "got {got:?}, expected {:?} {:?}",
                case.out, case.error
            )),
        }
    });
}

#[test]
fn fixture_resolve_sphere_half_space_collision_z_normal() {
    let t = load_table("unit/resolve/resolve_sphere_half_space_collision_z_normal.json");
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let got = resolve_sphere_half_space_collision_z_normal(
            vec3(&i["v_i"]),
            vec3(&i["w_i"]),
            f64_of(&i["R"]),
            f64_of(&i["mu_k"]),
            f64_of(&i["e"]),
        );
        match (got, &case.out, &case.error) {
            (Ok((v, w)), Some(out), None) => {
                check_slice(&v, &f64s(&out[0]), Tol::Unit, "v_f")?;
                check_slice(&w, &f64s(&out[1]), Tol::Unit, "w_f")
            }
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (got, ..) => Err(format!(
                "got {got:?}, expected {:?} {:?}",
                case.out, case.error
            )),
        }
    });
}

// ---------------------------------------------------------------------------
// fixture tables: the models on table cushions
// ---------------------------------------------------------------------------

/// Run every `ball_<kind>_cushion__*.json` table, Mathavan's (C16) included
/// (their `solve` is C16's; the shared `make_kiss` and `resolve` are this
/// package's). Returns the number of tables run.
fn run_cushion_tables(kind: &str) -> usize {
    let dir = pooltool::testkit::fixtures_dir().join("unit/resolve");
    let prefix = format!("ball_{kind}_cushion__");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("fixtures/unit/resolve")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(&prefix) && n.ends_with(".json"))
        .collect();
    names.sort();
    let mut ran = 0;
    let mut failures: Vec<String> = Vec::new();
    let mut tables = HashMap::new();
    for name in names {
        let rel = format!("unit/resolve/{name}");
        let t = load_table(&rel);
        let m = &t.meta["model"];
        let model_name = m["model"].as_str().expect("model name");
        let solve_tol = if model_name.starts_with("stronge") || model_name == "mathavan_2010" {
            Tol::Iter
        } else if model_name == "han_2005" {
            // trigonometric chain of the Han model (CONTRACT.md 5.6)
            Tol::Chain
        } else {
            Tol::Unit
        };
        enum M {
            L(Box<dyn BallLCushionCollisionStrategy>),
            C(Box<dyn BallCCushionCollisionStrategy>),
        }
        let model = if kind == "linear" {
            M::L(lmodel(model_name, m))
        } else {
            M::C(cmodel(model_name, m))
        };
        assert_eq!(t.meta["slot"], format!("ball_{kind}_cushion"));
        if let Some(msg) = table_failures(&t, |case: &Case| {
            let i = &case.input;
            let table = table_named(&mut tables, i["table"].as_str().unwrap());
            let cid = i["cushion"].as_str().unwrap();
            let raw = ball_of(&i["ball"]);
            // the recorded stages are the case's own keys, next to "in"
            let row: &Value = &case_row(&rel, case.index);
            let stage = |f: &dyn Fn(&mut Ball) -> Result<()>| -> Result<Ball> {
                let mut b = raw.copy(false);
                f(&mut b)?;
                Ok(b)
            };
            // the stage recomputed from a perturbed input (sensitivity witness)
            let rerun = |f: &dyn Fn(&mut Ball) -> Result<()>, iv: &Value| -> Option<Vec<f64>> {
                let mut b = ball_of(&iv["ball"]);
                f(&mut b).ok()?;
                Some(flat(&b.state.rvw))
            };
            let stages = |make_kiss: &dyn Fn(&mut Ball) -> Result<()>,
                          solve: &dyn Fn(&mut Ball) -> Result<()>,
                          resolve: &dyn Fn(&mut Ball) -> Result<()>| {
                let list: [Stage; 3] = [
                    ("make_kiss", None, Tol::Iter, make_kiss),
                    ("solve", Some(cid), solve_tol, solve),
                    ("resolve", Some(cid), Tol::Iter, resolve),
                ];
                for (name, id, tol, f) in list {
                    let again = |iv: &Value| rerun(f, iv);
                    check_stage(&row[name], stage(f), id, tol, (i, &again))
                        .map_err(|e| format!("{name}: {e}"))?;
                }
                Ok(())
            };
            match &model {
                M::L(m) => {
                    let seg = table
                        .cushion_segments
                        .linear
                        .get(cid)
                        .expect("cushion")
                        .clone();
                    stages(&|b| m.make_kiss(b, &seg), &|b| m.solve(b, &seg), &|b| {
                        m.resolve(b, &seg)
                    })
                }
                M::C(m) => {
                    let seg = table
                        .cushion_segments
                        .circular
                        .get(cid)
                        .expect("cushion")
                        .clone();
                    stages(&|b| m.make_kiss(b, &seg), &|b| m.solve(b, &seg), &|b| {
                        m.resolve(b, &seg)
                    })
                }
            }
        }) {
            failures.push(msg);
        }
        ran += 1;
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
    ran
}

/// The raw row `index` of a model table (`Case` only keeps `in`, `out` and
/// `error`; these tables hold `make_kiss`, `solve` and `resolve`).
fn case_row(rel: &str, index: usize) -> Value {
    use std::cell::RefCell;
    thread_local! {
        static CACHE: RefCell<HashMap<String, Value>> = RefCell::new(HashMap::new());
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let doc = c.entry(rel.to_owned()).or_insert_with(|| load_json(rel));
        doc["cases"][index].clone()
    })
}

#[test]
fn fixture_ball_linear_cushion_models() {
    // mathavan (2), han (1), impulse (2), stronge (5), unrealistic (2)
    assert_eq!(run_cushion_tables("linear"), 12);
}

#[test]
fn fixture_ball_circular_cushion_models() {
    assert_eq!(run_cushion_tables("circular"), 12);
}

// ---------------------------------------------------------------------------
// fixtures/c15: stress inputs and edge cases
// ---------------------------------------------------------------------------

fn pocket_specs() -> PocketTableSpecs {
    PocketTableSpecs::default()
}

/// The `cushion` fixture of conftest.py.
fn cushion() -> LinearCushionSegment {
    let specs = pocket_specs();
    LinearCushionSegment::new(
        "cushion",
        [0.0, -1.0, specs.cushion_height],
        [0.0, 1.0, specs.cushion_height],
        specs.cushion_nose_radius,
        None,
    )
    .unwrap()
}

/// The `cushion_circular` fixture of conftest.py.
fn cushion_circular() -> CircularCushionSegment {
    let specs = pocket_specs();
    CircularCushionSegment::new(
        "pocket_cushion",
        [0.0, 0.0, specs.cushion_height],
        0.01,
        specs.cushion_nose_radius,
        0.0,
        2.0 * std::f64::consts::PI,
    )
}

/// The `cushion_ring` fixture of conftest.py: a nose circle wide enough that
/// a ball on the table fits inside it.
fn cushion_ring() -> CircularCushionSegment {
    let specs = pocket_specs();
    CircularCushionSegment::new(
        "ring_cushion",
        [0.0, 0.0, specs.cushion_height],
        0.05,
        specs.cushion_nose_radius,
        0.0,
        2.0 * std::f64::consts::PI,
    )
}

fn default_R() -> f64 {
    BallParams::default().R
}

/// `np.radians`.
fn radians(deg: f64) -> f64 {
    deg * (std::f64::consts::PI / 180.0)
}

fn touch_radius_linear(c: &LinearCushionSegment) -> f64 {
    default_R() + c.nose_radius
}

fn expected_post_kiss_dist_linear(c: &LinearCushionSegment) -> f64 {
    touch_radius_linear(c) + MIN_DIST
}

/// Upstream `ball_at` (test_make_kiss.py): a ball in polar coordinates around
/// the cushion line (xz-plane), on the -x side.
fn ball_at_linear(
    cushion: &LinearCushionSegment,
    theta_deg: f64,
    penetrance: f64,
    vel: [f64; 3],
    s: i64,
) -> Ball {
    let h_cushion = cushion.p1[2];
    let r = touch_radius_linear(cushion) - penetrance;
    let theta_rad = radians(theta_deg);
    let xb = -r * theta_rad.cos();
    let zb = h_cushion + r * theta_rad.sin();

    let mut ball = cue_ball();
    ball.state.rvw[0] = [xb, 0.0, zb];
    ball.state.rvw[1] = vel;
    ball.state.s = s;

    assert!(
        (dist_to_cushion_axis(&ball, cushion) - r).abs() <= 1e-12,
        "ball_at: distance"
    );
    ball
}

/// Upstream `ball_on_table`: a ball resting on the table (z = R) at a given
/// distance from the cushion axis.
fn ball_on_table_linear(
    cushion: &LinearCushionSegment,
    penetrance: f64,
    vel: [f64; 3],
    s: i64,
) -> Ball {
    let R = default_R();
    let h_cushion = cushion.p1[2];
    let r = touch_radius_linear(cushion) - penetrance;
    let xy_dist = (r.powf(2.0) - (R - h_cushion).powf(2.0)).sqrt();

    let mut ball = cue_ball();
    ball.state.rvw[0] = [-xy_dist, 0.0, R];
    ball.state.rvw[1] = vel;
    ball.state.s = s;

    assert_eq!(ball.state.rvw[0][2], R);
    assert!(
        (dist_to_cushion_axis(&ball, cushion) - r).abs() <= 1e-12,
        "ball_on_table: distance"
    );
    ball
}

/// Distance from ball center to the cushion axis (line through p1, p2).
fn dist_to_cushion_axis(ball: &Ball, cushion: &LinearCushionSegment) -> f64 {
    let pos = ball.state.rvw[0];
    let c = ptmath::point_on_line_closest_to_point(&cushion.p1, &cushion.p2, &pos).unwrap();
    let d: [f64; 3] = std::array::from_fn(|i| pos[i] - c[i]);
    ptmath::norm3d(&d)
}

/// Run `make_kiss` (arbitrarily uses the Mathavan model, like upstream; the
/// shared core is the same for every model).
fn make_kiss_linear_test(ball: &mut Ball, cushion: &LinearCushionSegment) {
    MathL(Mathavan2010Linear::default())
        .make_kiss(ball, cushion)
        .unwrap();
}

fn make_kiss_circular_test(ball: &mut Ball, cushion: &CircularCushionSegment) {
    MathC(Mathavan2010Circular::default())
        .make_kiss(ball, cushion)
        .unwrap();
}

fn approx(actual: f64, expected: f64, abs: f64) -> bool {
    (actual - expected).abs() <= abs
}

#[test]
fn fixture_stress_airborne() {
    let c = cushion();
    let t = load_table("c15/stress_airborne.json");
    assert_eq!(t.cases.len(), 50);
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let mut ball = ball_at_linear(
            &c,
            f64_of(&i["theta_deg"]),
            f64_of(&i["penetrance"]),
            vec3(&i["vel"]),
            AIRBORNE,
        );
        check_slice(
            &ball.state.rvw[0],
            &f64s(&i["pos_before"]),
            Tol::Unit,
            "pos_before",
        )?;
        make_kiss_linear_test(&mut ball, &c);
        check_slice(
            &ball.state.rvw[0],
            &f64s(case.out.as_ref().unwrap()),
            Tol::Iter,
            "make_kiss",
        )?;
        let dist = dist_to_cushion_axis(&ball, &c);
        if !approx(dist, expected_post_kiss_dist_linear(&c), 1e-12) {
            return Err(format!("airborne case failed: distance {dist}"));
        }
        Ok(())
    });
}

#[test]
fn fixture_stress_nonairborne() {
    let c = cushion();
    let t = load_table("c15/stress_nonairborne.json");
    assert_eq!(t.cases.len(), 50);
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let mut ball = ball_on_table_linear(
            &c,
            f64_of(&i["penetrance"]),
            vec3(&i["vel"]),
            i["s"].as_i64().unwrap(),
        );
        check_slice(
            &ball.state.rvw[0],
            &f64s(&i["pos_before"]),
            Tol::Unit,
            "pos_before",
        )?;
        make_kiss_linear_test(&mut ball, &c);
        check_slice(
            &ball.state.rvw[0],
            &f64s(case.out.as_ref().unwrap()),
            Tol::Iter,
            "make_kiss",
        )?;
        let dist = dist_to_cushion_axis(&ball, &c);
        if !approx(dist, expected_post_kiss_dist_linear(&c), 1e-12) {
            return Err(format!("non-airborne case failed: distance {dist}"));
        }
        Ok(())
    });
}

fn linear_of(v: &Value) -> LinearCushionSegment {
    // `LinearCushionSegment` asserts `p1[2] == p2[2]`; the edge cases keep it
    LinearCushionSegment::new(
        v["id"].as_str().unwrap(),
        vec3(&v["p1"]),
        vec3(&v["p2"]),
        f64_of(&v["nose_radius"]),
        None,
    )
    .unwrap()
}

fn circular_of(v: &Value) -> CircularCushionSegment {
    CircularCushionSegment::new(
        v["id"].as_str().unwrap(),
        vec3(&v["center"]),
        f64_of(&v["radius"]),
        f64_of(&v["nose_radius"]),
        f64_of(&v["arc_start"]),
        f64_of(&v["arc_span"]),
    )
}

fn model_call(case_in: &Value) -> Result<Ball> {
    let mdl = &case_in["model"];
    let name = mdl["name"].as_str().unwrap();
    let mut ball = ball_of(&case_in["ball"]);
    let call = case_in["call"].as_str().unwrap();
    match case_in["slot"].as_str().unwrap() {
        "linear" => {
            let m = lmodel(name, &mdl["params"]);
            let seg = linear_of(&case_in["cushion"]);
            match call {
                "make_kiss" => m.make_kiss(&mut ball, &seg)?,
                "solve" => m.solve(&mut ball, &seg)?,
                _ => m.resolve(&mut ball, &seg)?,
            }
        }
        _ => {
            let m = cmodel(name, &mdl["params"]);
            let seg = circular_of(&case_in["cushion"]);
            match call {
                "make_kiss" => m.make_kiss(&mut ball, &seg)?,
                "solve" => m.solve(&mut ball, &seg)?,
                _ => m.resolve(&mut ball, &seg)?,
            }
        }
    }
    Ok(ball)
}

#[test]
fn fixture_edge_cases() {
    let t = load_table("c15/edge_cases.json");
    assert!(t.cases.len() >= 500);
    let mut by_op: HashMap<String, usize> = HashMap::new();
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let op = i["op"].as_str().unwrap();
        *by_op.entry(op.to_owned()).or_default() += 1;
        let args = &i["args"];
        let wrong = |got: String| {
            Err(format!(
                "{op}: got {got}, expected {:?} {:?}",
                case.out, case.error
            ))
        };
        match op {
            "han2005" => {
                let got = han2005(
                    &mat3(&args["rvw"]),
                    &vec3(&args["xy_normal"]),
                    f64_of(&args["R"]),
                    f64_of(&args["m"]),
                    f64_of(&args["h"]),
                    f64_of(&args["e_c"]),
                    f64_of(&args["f_c"]),
                );
                match (got, &case.out, &case.error) {
                    (Ok(rvw), Some(out), None) => check_rvw(&rvw, out, Tol::Chain, "rvw"),
                    (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
                    (got, ..) => wrong(format!("{got:?}")),
                }
            }
            "han_get_ball_cushion_friction" => {
                let got = get_ball_cushion_friction(&mat3(&args["rvw"]), f64_of(&args["f_c"]));
                check_slice(
                    &[got],
                    &[f64_of(case.out.as_ref().unwrap())],
                    Tol::Exact,
                    "mu",
                )
            }
            "z_normal" => {
                let got = resolve_sphere_half_space_collision_z_normal(
                    vec3(&args["v_i"]),
                    vec3(&args["w_i"]),
                    f64_of(&args["R"]),
                    f64_of(&args["mu_k"]),
                    f64_of(&args["e"]),
                );
                match (got, &case.out, &case.error) {
                    (Ok((v, w)), Some(out), None) => {
                        check_slice(&v, &f64s(&out[0]), Tol::Unit, "v_f")?;
                        check_slice(&w, &f64s(&out[1]), Tol::Unit, "w_f")
                    }
                    (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
                    (got, ..) => wrong(format!("{got:?}")),
                }
            }
            "sphere" => {
                let mut rvw = mat3(&args["rvw"]);
                let got = resolve_sphere_half_space_collision(
                    &vec3(&args["normal"]),
                    &mut rvw,
                    f64_of(&args["R"]),
                    f64_of(&args["mu_k"]),
                    f64_of(&args["e"]),
                );
                match (got, &case.out, &case.error) {
                    (Ok(()), Some(out), None) => check_rvw(&rvw, out, Tol::Unit, "rvw"),
                    (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
                    (got, ..) => wrong(format!("{got:?}")),
                }
            }
            "model" => {
                let tol = if i["model"]["name"].as_str().unwrap().starts_with("stronge")
                    || i["call"] != "solve"
                {
                    Tol::Iter
                } else if i["model"]["name"].as_str() == Some("han_2005") {
                    Tol::Chain
                } else {
                    Tol::Unit
                };
                let got = model_call(i);
                let exp = serde_json::json!({"out": case.out.clone(), "error": case.error.clone()});
                let exp = match (&case.out, &case.error) {
                    (Some(o), None) => serde_json::json!({ "out": o }),
                    (None, Some(e)) => serde_json::json!({ "error": e }),
                    _ => exp,
                };
                check_stage(&exp, got, None, tol, (&Value::Null, &|_| None))
            }
            other => panic!("unknown op {other}"),
        }
    });
    // every op is exercised
    for op in [
        "han2005",
        "han_get_ball_cushion_friction",
        "z_normal",
        "sphere",
        "model",
    ] {
        assert!(by_op.get(op).copied().unwrap_or(0) > 0, "no case for {op}");
    }
}

// ---------------------------------------------------------------------------
// upstream: tests/physics/resolve/ball_cushion/test_ball_cushion.py
// ---------------------------------------------------------------------------

#[test]
fn test_ball_cushion_energy() {
    let cushion = cushion();
    let thetas = linspace(1.0, 89.0, 10, true).unwrap();
    for model in all_lmodels() {
        for &theta in &thetas {
            let R = BallParams::default().R;
            let rads = radians(theta);

            // Ball hitting left-side of cushion
            let mut ball = cue_ball();
            ball.state.rvw[0] = [-R, 0.0, R];
            ball.state.rvw[1] = [rads.cos(), rads.sin(), 0.0];
            ball.state.s = SLIDING;

            let initial_energy =
                get_ball_energy(&ball.state.rvw, ball.params.R, ball.params.m, ball.params.g);

            // Resolve physics (inplace=False)
            let mut after = ball.copy(false);
            model.resolve(&mut after, &cushion).unwrap();

            let final_energy = get_ball_energy(
                &after.state.rvw,
                after.params.R,
                after.params.m,
                after.params.g,
            );

            assert!(
                isclose_default(initial_energy, final_energy) || final_energy <= initial_energy,
                "energy must not increase during collisions: {:?} theta {theta}",
                model.model()
            );
        }
    }
}

#[test]
fn test_ball_cushion_symmetry() {
    let cushion = cushion();
    let thetas = linspace(-89.0, 89.0, 20, true).unwrap();
    for model in all_lmodels() {
        for &theta in &thetas {
            let R = BallParams::default().R;
            let rads = radians(theta);

            // Ball hitting left-side of cushion
            let mut ball = cue_ball();
            ball.state.rvw[0] = [-R, 0.0, R];
            ball.state.rvw[1] = [rads.cos(), rads.sin(), 0.0];
            ball.state.s = SLIDING;

            // Ball hitting left-side of cushion with opposite y-vel
            let mut other = ball.copy(false);
            other.state.rvw[1][1] = -ball.state.rvw[1][1];

            // Positions are same, x-velocities are the same, y-velocities are reflected
            assert_eq!(ball.state.rvw[0], other.state.rvw[0]);
            assert_eq!(ball.state.rvw[1][0], other.state.rvw[1][0]);
            assert_eq!(ball.state.rvw[1][1], -other.state.rvw[1][1]);

            // Resolve physics (inplace=False)
            let mut ball_after = ball.copy(false);
            model.resolve(&mut ball_after, &cushion).unwrap();
            let mut other_after = other.copy(false);
            model.resolve(&mut other_after, &cushion).unwrap();

            let tag = format!("{:?} theta {theta}", model.model());
            // The velocities have been updated
            assert_ne!(ball.state.rvw[1], ball_after.state.rvw[1], "{tag}");
            assert_ne!(other.state.rvw[1], other_after.state.rvw[1], "{tag}");

            // X-velocities are negative and the same
            assert!(ball_after.state.rvw[1][0] < 0.0, "{tag}");
            assert!(other_after.state.rvw[1][0] < 0.0, "{tag}");
            assert!(
                isclose_default(ball_after.state.rvw[1][0], other_after.state.rvw[1][0]),
                "{tag}"
            );

            // Y-velocities are reflected
            assert!(
                isclose_default(ball_after.state.rvw[1][1], -other_after.state.rvw[1][1]),
                "{tag}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// upstream: tests/physics/resolve/ball_cushion/test_make_kiss.py
// ---------------------------------------------------------------------------

fn ball_at(
    cushion: &LinearCushionSegment,
    theta_deg: f64,
    penetrance: f64,
    vel: [f64; 3],
    s: i64,
) -> Ball {
    ball_at_linear(cushion, theta_deg, penetrance, vel, s)
}

fn ball_on_table(cushion: &LinearCushionSegment, penetrance: f64, vel: [f64; 3], s: i64) -> Ball {
    ball_on_table_linear(cushion, penetrance, vel, s)
}

fn assert_displaced_along_velocity(before: &Ball, ball: &Ball) {
    let displacement: [f64; 3] =
        std::array::from_fn(|i| ball.state.rvw[0][i] - before.state.rvw[0][i]);
    let vel = before.state.rvw[1];
    let cross = ptmath::cross(&displacement, &vel);
    assert!(
        allclose(&cross, &[0.0], 1e-5, 1e-10, false).unwrap(),
        "Expected displacement parallel to velocity, got displacement={displacement:?}, vel={vel:?}"
    );
}

fn assert_kissed(ball: &Ball, cushion: &LinearCushionSegment) {
    let dist = dist_to_cushion_axis(ball, cushion);
    assert!(
        approx(dist, expected_post_kiss_dist_linear(cushion), 1e-12),
        "distance {dist}"
    );
}

#[test]
fn test_ball_on_table() {
    let c = cushion();
    let mut ball = ball_on_table(&c, 1e-7, [1.0, 0.0, 0.0], SLIDING);
    let before = ball.copy(false);

    make_kiss_linear_test(&mut ball, &c);

    assert_kissed(&ball, &c);
    assert_displaced_along_velocity(&before, &ball);
}

#[test]
fn test_ball_above_cushion() {
    let c = cushion();
    let mut ball = ball_at(&c, 15.0, 1e-7, [1.0, 0.0, 0.0], AIRBORNE);
    let before = ball.copy(false);

    make_kiss_linear_test(&mut ball, &c);

    assert_kissed(&ball, &c);
    assert_displaced_along_velocity(&before, &ball);
}

#[test]
fn test_ball_above_cushion_diagonal_velocity() {
    let c = cushion();
    // `np.array([1, 0, -0.5]) / np.linalg.norm([1, 0, -0.5])`
    let n = ptmath::norm3d(&[1.0, 0.0, -0.5]);
    let vel = [1.0 / n, 0.0 / n, -0.5 / n];
    let mut ball = ball_at(&c, 15.0, 1e-7, vel, AIRBORNE);
    let before = ball.copy(false);

    make_kiss_linear_test(&mut ball, &c);

    assert_kissed(&ball, &c);
    assert_displaced_along_velocity(&before, &ball);
}

#[test]
fn test_nonairborne_ball_on_table_stays_on_table() {
    let R = default_R();
    let c = cushion();
    type Factory = Box<dyn Fn(&LinearCushionSegment) -> Ball>;
    let cases: Vec<(&str, Factory)> = vec![
        (
            "stationary_fallback_lift",
            Box::new(|c| ball_on_table(c, -0.005, [0.0, 0.0, 0.0], STATIONARY)),
        ),
        (
            "sliding_horizontal_velocity",
            Box::new(|c| ball_on_table(c, 1e-7, [1.0, 0.0, 0.0], SLIDING)),
        ),
        (
            "sliding_grazing_fallback_lift",
            Box::new(|c| ball_on_table(c, -0.005, [0.01, 1.0, 0.0], SLIDING)),
        ),
    ];
    for (id, factory) in cases {
        let mut ball = factory(&c);
        make_kiss_linear_test(&mut ball, &c);
        assert!(
            approx(ball.state.rvw[0][2], R, 1e-12),
            "{id}: Non-airborne ball not on table: z={}, R={R}",
            ball.state.rvw[0][2]
        );
        assert_kissed(&ball, &c);
    }
}

#[test]
fn test_airborne_overlapping_ball_on_table_lands_on_table() {
    let R = default_R();
    let c = cushion();
    let mut ball = ball_on_table(&c, 1e-7, [1.0, 0.0, 0.5], AIRBORNE);

    make_kiss_linear_test(&mut ball, &c);

    assert!(
        approx(ball.state.rvw[0][2], R, 1e-12),
        "z={}",
        ball.state.rvw[0][2]
    );
    assert_kissed(&ball, &c);
}

#[test]
fn test_velocity_parallel_to_cushion_axis_falls_back() {
    let R = default_R();
    let c = cushion();
    let mut ball = ball_on_table(&c, 1e-7, [0.0, 1.0, 0.0], SLIDING);

    make_kiss_linear_test(&mut ball, &c);

    assert!(
        ball.state.rvw[0].iter().all(|x| x.is_finite()),
        "{:?}",
        ball.state.rvw[0]
    );
    assert!(approx(ball.state.rvw[0][2], R, 1e-12));
    assert_kissed(&ball, &c);
}

#[test]
fn test_ball_directly_above_cushion_axis() {
    let R = default_R();
    let c = cushion();
    let mut ball = cue_ball();
    ball.state.rvw[0] = [0.0, 0.0, c.height() + touch_radius_linear(&c) + 0.005];
    ball.state.s = STATIONARY;

    assert_eq!(ball.state.rvw[0][0], 0.0);

    make_kiss_linear_test(&mut ball, &c);

    assert!(approx(ball.state.rvw[0][2], R, 1e-12));
    assert_kissed(&ball, &c);
}

// test_airborne_stress and test_nonairborne_stress: `fixture_stress_airborne`
// and `fixture_stress_nonairborne` above (the draws come from the oracle).

// ---------------------------------------------------------------------------
// upstream: tests/physics/resolve/ball_cushion/test_make_kiss_circular.py
// ---------------------------------------------------------------------------

fn touch_distance(c: &CircularCushionSegment) -> f64 {
    default_R() + c.nose_radius
}

fn expected_post_kiss_dist_circular(c: &CircularCushionSegment) -> f64 {
    touch_distance(c) + MIN_DIST
}

fn dist_to_nose_circle(ball: &Ball, c: &CircularCushionSegment) -> f64 {
    let pos = ball.state.rvw[0];
    let nose = c.nearest_nose_point(&pos);
    let d: [f64; 3] = std::array::from_fn(|i| pos[i] - nose[i]);
    ptmath::norm3d(&d)
}

/// Upstream `ball_at` of test_make_kiss_circular.py: a ball in the vertical
/// plane through the axis and the +x direction, `polar_deg` around the nose
/// point from the outward horizontal.
fn ball_at_circular(
    c: &CircularCushionSegment,
    polar_deg: f64,
    penetrance: f64,
    vel: [f64; 3],
    s: i64,
) -> Ball {
    let d = touch_distance(c) - penetrance;
    let polar = radians(polar_deg);
    let nose_point: [f64; 3] = [c.center[0] + c.radius, c.center[1] + 0.0, c.center[2] + 0.0];
    let normal = [polar.cos(), 0.0, polar.sin()];

    let mut ball = cue_ball();
    ball.state.rvw[0] = std::array::from_fn(|i| nose_point[i] + d * normal[i]);
    ball.state.rvw[1] = vel;
    ball.state.s = s;

    assert!(approx(dist_to_nose_circle(&ball, c), d, 1e-12));
    ball
}

/// Upstream `ball_on_table` of test_make_kiss_circular.py: a ball resting on
/// the table (z = R) on the +x side of the cushion.
fn ball_on_table_circular(
    c: &CircularCushionSegment,
    penetrance: f64,
    vel: [f64; 3],
    s: i64,
) -> Ball {
    let R = default_R();
    let d = touch_distance(c) - penetrance;
    let horizontal = c.radius + (d.powf(2.0) - (R - c.height()).powf(2.0)).sqrt();

    let mut ball = cue_ball();
    ball.state.rvw[0] = [c.center[0] + horizontal, c.center[1], R];
    ball.state.rvw[1] = vel;
    ball.state.s = s;

    assert!(approx(dist_to_nose_circle(&ball, c), d, 1e-12));
    ball
}

fn assert_displaced_along(before: &Ball, ball: &Ball, direction: &[f64; 3]) {
    let displacement: [f64; 3] =
        std::array::from_fn(|i| ball.state.rvw[0][i] - before.state.rvw[0][i]);
    let cross = ptmath::cross(&displacement, direction);
    assert!(
        allclose(&cross, &[0.0], 1e-5, 1e-10, false).unwrap(),
        "Expected displacement parallel to {direction:?}, got {displacement:?}"
    );
}

fn assert_kissed_circular(ball: &Ball, c: &CircularCushionSegment) {
    let dist = dist_to_nose_circle(ball, c);
    assert!(
        approx(dist, expected_post_kiss_dist_circular(c), 1e-12),
        "distance {dist}"
    );
}

#[test]
fn test_circular_ball_on_table() {
    let c = cushion_circular();
    let mut ball = ball_on_table_circular(&c, 1e-7, [-1.0, 0.0, 0.0], SLIDING);
    let before = ball.copy(false);

    make_kiss_circular_test(&mut ball, &c);

    assert_kissed_circular(&ball, &c);
    assert_eq!(ball.state.rvw[0][2], default_R());
    assert_displaced_along(&before, &ball, &before.state.rvw[1]);
}

#[test]
fn test_airborne_ball_on_outer_face() {
    let c = cushion_circular();
    let mut ball = ball_at_circular(&c, 60.0, 1e-7, [-0.5, 0.0, -1.0], AIRBORNE);
    let before = ball.copy(false);

    make_kiss_circular_test(&mut ball, &c);

    assert_kissed_circular(&ball, &c);
    assert_displaced_along(&before, &ball, &before.state.rvw[1]);
}

#[test]
fn test_airborne_ball_on_inner_face() {
    // Dropping onto the lip from inside the ring: the normal points toward the axis.
    let c = cushion_circular();
    let mut ball = ball_at_circular(&c, 100.0, 1e-7, [0.2, 0.0, -1.0], AIRBORNE);
    let before = ball.copy(false);
    assert!(ball.state.rvw[0][0].hypot(ball.state.rvw[0][1]) < c.radius);

    make_kiss_circular_test(&mut ball, &c);

    assert_kissed_circular(&ball, &c);
    assert_displaced_along(&before, &ball, &before.state.rvw[1]);
}

#[test]
fn test_stationary_ball_on_table_falls_back() {
    let c = cushion_circular();
    let mut ball = ball_on_table_circular(&c, 1e-7, [0.0, 0.0, 0.0], STATIONARY);

    make_kiss_circular_test(&mut ball, &c);

    assert_kissed_circular(&ball, &c);
    assert_eq!(ball.state.rvw[0][2], default_R());
}

#[test]
fn test_airborne_tangential_velocity_falls_back_along_normal() {
    // Velocity tangent to the surface cannot be traced back; place along the normal.
    let c = cushion_circular();
    let mut ball = ball_at_circular(&c, 60.0, 1e-7, [0.0, 2.0, 0.0], AIRBORNE);
    let before = ball.copy(false);
    let normal = c.get_normal_3d(&before.state.rvw[0]);

    make_kiss_circular_test(&mut ball, &c);

    assert_kissed_circular(&ball, &c);
    assert_displaced_along(&before, &ball, &normal);
}

#[test]
fn test_airborne_ball_rewound_below_table_is_placed_on_table() {
    // Rising into the underside of the nose from table height lands on the table.
    let R = default_R();
    let c = cushion_circular();
    let polar_deg =
        ((R + 1e-7 - c.height()) / touch_distance(&c)).asin() * (180.0 / std::f64::consts::PI);
    let mut ball = ball_at_circular(&c, polar_deg, 1e-7, [0.0, 0.0, 1.0], AIRBORNE);
    assert!(ball.state.rvw[0][2] > R);

    make_kiss_circular_test(&mut ball, &c);

    assert_eq!(ball.state.rvw[0][2], R);
    assert_kissed_circular(&ball, &c);
}

#[test]
fn test_airborne_ball_on_inner_face_rewound_below_table_stays_inside() {
    // The table constraint rotates the ball in the meridian plane, which must keep
    // it on the side of the nose circle it started on.
    let R = default_R();
    let c = cushion_ring();
    let touch = touch_distance(&c);
    let polar_deg =
        180.0 - ((R + 1e-7 - c.height()) / touch).asin() * (180.0 / std::f64::consts::PI);
    let mut ball = ball_at_circular(&c, polar_deg, 1e-7, [0.0, 0.0, 1.0], AIRBORNE);
    let before = ball.copy(false);
    assert!(ball.state.rvw[0][2] > R);
    assert!(ball.state.rvw[0][0].hypot(ball.state.rvw[0][1]) < c.radius);

    make_kiss_circular_test(&mut ball, &c);

    let target = expected_post_kiss_dist_circular(&c);
    let inner_horizontal = c.radius - (target.powf(2.0) - (R - c.height()).powf(2.0)).sqrt();
    assert_eq!(ball.state.rvw[0][2], R);
    assert!(approx(dist_to_nose_circle(&ball, &c), target, 1e-12));
    assert!(approx(
        ball.state.rvw[0][0].hypot(ball.state.rvw[0][1]),
        inner_horizontal,
        1e-12
    ));
    let moved: [f64; 3] = std::array::from_fn(|i| ball.state.rvw[0][i] - before.state.rvw[0][i]);
    assert!(ptmath::norm3d(&moved) < 1e-3);
}

// ---------------------------------------------------------------------------
// quirks and units of this package
// ---------------------------------------------------------------------------

/// The registry facts of every model class of this package
/// (`fixtures/unit/registry/models.json`): `model`, `dim` and the init fields
/// with their defaults.
#[test]
fn models_match_the_registry_fixture() {
    let doc = load_json("unit/registry/models.json");
    let mut seen = 0;
    for (slot, circular) in [
        ("ball_linear_cushion", false),
        ("ball_circular_cushion", true),
    ] {
        let models = doc[slot]["models"].as_object().expect("models");
        for (name, entry) in models {
            let field = |n: &str| {
                entry["fields"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|f| f["name"] == n)
                    .unwrap_or_else(|| panic!("{name}: field {n}"))
                    .clone()
            };
            let (model, dim) = if circular {
                let m = cmodel(name, &Value::Null);
                (m.model().value(), m.dim())
            } else {
                let m = lmodel(name, &Value::Null);
                (m.model().value(), m.dim())
            };
            assert_eq!(field("model")["default"], model, "{slot} {name}");
            assert_eq!(field("model")["init"], false);
            assert_eq!(field("dim")["default"], dim.value(), "{slot} {name}");
            assert_eq!(field("dim")["init"], false);
            if name.starts_with("stronge") {
                assert_eq!(
                    field("omega_ratio")["default"],
                    f64_of(&serde_json::json!(DEFAULT_OMEGA_RATIO))
                );
                assert_eq!(field("omega_ratio")["init"], true);
            }
            if name == "mathavan_2010" {
                // C16's defaults
                assert_eq!(field("max_steps")["default"], 1000);
                assert_eq!(field("delta_p")["default"], 0.001);
                assert_eq!(Mathavan2010Linear::default().max_steps, 1000);
                assert_eq!(Mathavan2010Circular::default().delta_p, 0.001);
            }
            if name == "unrealistic" {
                assert_eq!(field("restitution")["default"], false);
                assert_eq!(field("restitution")["init"], true);
                let (l, c) = (UnrealisticLinear::default(), UnrealisticCircular::default());
                assert!(!l.restitution && !c.restitution);
            }
            seen += 1;
        }
    }
    // seven models in each of the two slots
    assert_eq!(seen, 14);
    assert_eq!(
        StrongeCompliantLinear2D::default().omega_ratio,
        1.7,
        "class default (the default resolver passes 1.8)"
    );
    assert_eq!(Dim::BOTH.value(), "both");
}

/// Quirk: `han_2005._solve` builds `BallState(rvw, s)` and so resets the
/// ball's `t` to the default 0.0 (the other models keep it).
#[test]
fn han_2005_resets_the_ball_time() {
    let c = cushion();
    let mut ball = cue_ball();
    ball.state = BallState::new(
        [
            [-0.0289, 0.0, default_R()],
            [1.0, 0.3, 0.0],
            [5.0, -4.0, 3.0],
        ],
        SLIDING,
        1.25,
    );
    for solve in [
        &(|b: &mut Ball| Han2005Linear.solve(b, &c)) as &dyn Fn(&mut Ball) -> Result<()>,
        &|b: &mut Ball| Han2005Circular.solve(b, &cushion_circular()),
    ] {
        let mut b = ball.copy(false);
        solve(&mut b).unwrap();
        assert_eq!(b.state.t, 0.0);
    }
    for solve in [
        &(|b: &mut Ball| UnrealisticLinear::default().solve(b, &c))
            as &dyn Fn(&mut Ball) -> Result<()>,
        &|b: &mut Ball| StrongeCompliantLinear2D::default().solve(b, &c),
        &|b: &mut Ball| ImpulseFrictionalInelasticLinear3D.solve(b, &c),
    ] {
        let mut b = ball.copy(false);
        solve(&mut b).unwrap();
        assert_eq!(b.state.t, 1.25);
    }
}

/// `get_ball_cushion_restitution` and `get_ball_cushion_friction` return the
/// ball's coefficients whatever the state (the formulas behind the `return`
/// are dead code upstream).
#[test]
fn han_properties_ignore_the_ball_state() {
    for rvw in [
        [[0.0; 3], [1.0, 2.0, 0.0], [0.0; 3]],
        [[0.0; 3], [-1.0, -2.0, 0.0], [1.0; 3]],
        [[0.0; 3], [f64::NAN, 0.0, 0.0], [0.0; 3]],
    ] {
        assert_eq!(get_ball_cushion_restitution(&rvw, 0.77), 0.77);
        assert_eq!(get_ball_cushion_friction(&rvw, 0.33), 0.33);
    }
}

/// Unrealistic: the motion state becomes sliding whatever it was, and the
/// normal velocity is reversed (damped by `e_c` only with `restitution`).
#[test]
fn unrealistic_reflects_the_normal_velocity() {
    let c = cushion();
    for restitution in [false, true] {
        let mut ball = cue_ball();
        ball.state = BallState::new(
            [[-0.0289, 0.0, default_R()], [1.0, 0.0, 0.0], [0.0; 3]],
            ROLLING,
            2.0,
        );
        UnrealisticLinear { restitution }
            .solve(&mut ball, &c)
            .unwrap();
        let expected = if restitution { -ball.params.e_c } else { -1.0 };
        assert!(
            approx(ball.state.rvw[1][0], expected, 1e-15),
            "{:?}",
            ball.state.rvw[1]
        );
        assert_eq!(ball.state.s, SLIDING);
        assert_eq!(ball.state.t, 2.0);
    }
}

/// `resolve_sphere_half_space_collision` leaves `rvw` untouched when it fails
/// (Python assigns `rvw[1:3]` after the z-normal call).
#[test]
fn sphere_half_space_failure_leaves_rvw_alone() {
    let original = [[0.5, 0.5, 0.0], [1.0, -2.0, 1.0], [3.0, 4.0, 5.0]];
    let mut rvw = original;
    let err = resolve_sphere_half_space_collision(&[0.0, 0.0, 1.0], &mut rvw, 0.028575, 0.2, 0.85);
    assert!(matches!(err, Err(Error::Assertion(_))), "{err:?}");
    assert_eq!(rvw, original);
    let err = resolve_sphere_half_space_collision(&[0.0, 0.0, 0.0], &mut rvw, 0.028575, 0.2, 0.85);
    assert!(matches!(err, Err(Error::ZeroDivision(_))), "{err:?}");
    assert_eq!(rvw, original);
}

/// The default `make_kiss` of the Core traits is the free function, and
/// `resolve` is `make_kiss` then `solve`.
#[test]
fn resolve_is_make_kiss_then_solve() {
    let c = cushion();
    let model = StrongeCompliantLinear3D::default();
    let mut start = ball_on_table(&c, 1e-7, [1.0, 0.3, 0.0], SLIDING);
    start.state.rvw[2] = [5.0, -4.0, 3.0];

    let mut resolved = start.copy(false);
    model.resolve(&mut resolved, &c).unwrap();

    let mut stepwise = start.copy(false);
    model.make_kiss(&mut stepwise, &c).unwrap();
    let mut free = start.copy(false);
    make_kiss_linear(&mut free, &c).unwrap();
    assert_eq!(free, stepwise);
    assert_ne!(
        stepwise.state.rvw[0], start.state.rvw[0],
        "make_kiss moved the ball"
    );
    model.solve(&mut stepwise, &c).unwrap();
    assert_eq!(resolved, stepwise);
}
