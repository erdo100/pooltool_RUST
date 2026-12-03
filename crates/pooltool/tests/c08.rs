//! Tests of work package C08: tables (`objects/table/{specs, collection,
//! components, layout, datatypes}`).
//!
//! * The fixture tables named in the package row (`unit/objects/{tables,
//!   cushion_get_normal_xy, cushion_get_normal_3d, circular_cushion_nearest_nose_point,
//!   table_set_cushion_height}.json`) and the files of `serialization/objects/` and
//!   `serialization/systems/` that hold tables, pockets and cushions.
//! * `fixtures/c08/` (written by `oracle/gen_c08.py`): tables built from other specs than
//!   the prebuilt ones, normals at degenerate points, failure paths and dictionary
//!   semantics of `Table`, `Pocket` and `CushionSegments`.
//! * `tests/objects/table/test_components.py` and `test_datatypes.py` of upstream, case by
//!   case. Not ported, because Rust has no counterpart of what they check: the frozen
//!   attributes and read-only numpy flags (`FrozenInstanceError`, `assignment destination
//!   is read-only`), object identity of `copy()` (`is`), and the length check of a
//!   `center` array (a `[f64; 3]` cannot have another length).
//! * `tests/evolution/event_based/test_jaw_arc.py`: the corner-table fixture is built here
//!   and checked; its four detection tests need `Ball`, `System`, `CollisionCache` and
//!   `get_next_ball_circular_cushion_event` (C07, C18, C20) and belong to the owner of the
//!   detector (see the handoff).
//! * Unit tests for every quirk ported (Q-O11 to Q-O15).

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use pooltool::compat::{IndexMap, IndexSet};
use pooltool::error::{Error, Result};
use pooltool::game::datatypes::GameType;
use pooltool::objects::table::collection::{
    _default_game_type_map, _default_table_type_map, TABLE_SPECS, TableName,
    default_specs_from_game_type, default_specs_from_table_type, prebuilt_specs,
};
use pooltool::objects::table::components::{
    CircularCushionSegment, CushionDirection, CushionSegments, LinearCushionSegment, Pocket,
};
use pooltool::objects::table::datatypes::Table;
use pooltool::objects::table::layout::{
    _jaw_arc, create_billiard_table_cushion_segments, create_pocket_table_cushion_segments,
    create_pocket_table_pockets,
};
use pooltool::objects::table::specs::{
    BilliardTableSpecs, PocketTableSpecs, SnookerTableSpecs, TableModelDescr, TableSpecs, TableType,
};
use pooltool::serialize::{self, SerializeFormat, Structure, Value as SValue};
use pooltool::testkit::fixtures::{self, Case, Value, f64_of, f64s, vec3};
use pooltool::testkit::tol::{
    REFERENCE_PLATFORM, Tol, check_direction, check_slice, check_value_trees, geometry_noise,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).unwrap()).unwrap()
}

fn cf(actual: f64, exp: &Value, tol: Tol, what: &str) -> std::result::Result<(), String> {
    check_slice(&[actual], &[f64_of(exp)], tol, what)
}

fn cv3(actual: &[f64; 3], exp: &Value, tol: Tol, what: &str) -> std::result::Result<(), String> {
    check_slice(actual, &f64s(exp), tol, what)
}

fn text<'a>(v: &'a Value, what: &str) -> &'a str {
    v.as_str()
        .unwrap_or_else(|| panic!("{what}: not a string: {v}"))
}

fn same_keys<'a>(
    got: impl Iterator<Item = &'a String>,
    exp: &serde_json::Map<String, Value>,
    what: &str,
) -> std::result::Result<(), String> {
    let got: Vec<&String> = got.collect();
    let want: Vec<&String> = exp.keys().collect();
    if got != want {
        return Err(format!("{what}: keys {got:?}, expected {want:?}"));
    }
    Ok(())
}

/// Compare a table with the oracle's `dump_table` (tolerance `Chain` where trigonometry
/// is involved, `Exact` otherwise), including the key order of every dictionary.
fn check_table(t: &Table, exp: &Value) -> std::result::Result<(), String> {
    if t.table_type.value() != text(&exp["table_type"], "table_type") {
        return Err(format!("table_type {}", t.table_type));
    }
    cf(t.height, &exp["height"], Tol::Exact, "height")?;
    cf(
        t.lights_height,
        &exp["lights_height"],
        Tol::Exact,
        "lights_height",
    )?;
    cf(
        t.w().map_err(|e| e.to_string())?,
        &exp["w"],
        Tol::Exact,
        "w",
    )?;
    cf(
        t.l().map_err(|e| e.to_string())?,
        &exp["l"],
        Tol::Exact,
        "l",
    )?;
    match (&t.model_descr, &exp["model_descr"]) {
        (None, Value::Null) => {}
        (Some(m), v) if m.name == text(&v["name"], "model_descr.name") => {}
        (m, v) => return Err(format!("model_descr {m:?} vs {v}")),
    }

    let lin = exp["linear"].as_object().expect("linear");
    same_keys(t.cushion_segments.linear.keys(), lin, "linear")?;
    for (id, e) in lin {
        let s = &t.cushion_segments.linear[id];
        let w = |f: &str| format!("linear {id} {f}");
        if s.id != text(&e["id"], "id") {
            return Err(w("id"));
        }
        cv3(&s.p1, &e["p1"], Tol::Chain, &w("p1"))?;
        cv3(&s.p2, &e["p2"], Tol::Chain, &w("p2"))?;
        cf(
            s.nose_radius,
            &e["nose_radius"],
            Tol::Exact,
            &w("nose_radius"),
        )?;
        if s.direction != e["direction"].as_i64().unwrap() {
            return Err(w("direction"));
        }
        cf(s.height(), &e["height"], Tol::Chain, &w("height"))?;
        cf(s.lx(), &e["lx"], Tol::Chain, &w("lx"))?;
        cf(s.ly(), &e["ly"], Tol::Chain, &w("ly"))?;
        cf(s.l0(), &e["l0"], Tol::Chain, &w("l0"))?;
        cv3(&s.unit_axis(), &e["unit_axis"], Tol::Chain, &w("unit_axis"))?;
    }

    let circ = exp["circular"].as_object().expect("circular");
    same_keys(t.cushion_segments.circular.keys(), circ, "circular")?;
    for (id, e) in circ {
        let s = &t.cushion_segments.circular[id];
        let w = |f: &str| format!("circular {id} {f}");
        if s.id != text(&e["id"], "id") {
            return Err(w("id"));
        }
        cv3(&s.center, &e["center"], Tol::Chain, &w("center"))?;
        cf(s.radius, &e["radius"], Tol::Exact, &w("radius"))?;
        cf(
            s.nose_radius,
            &e["nose_radius"],
            Tol::Exact,
            &w("nose_radius"),
        )?;
        cf(s.arc_start, &e["arc_start"], Tol::Chain, &w("arc_start"))?;
        cf(s.arc_span, &e["arc_span"], Tol::Chain, &w("arc_span"))?;
        cf(s.height(), &e["height"], Tol::Chain, &w("height"))?;
        cf(s.a(), &e["a"], Tol::Chain, &w("a"))?;
        cf(s.b(), &e["b"], Tol::Chain, &w("b"))?;
    }

    let pk = exp["pockets"].as_object().expect("pockets");
    same_keys(t.pockets.keys(), pk, "pockets")?;
    for (id, e) in pk {
        let p = &t.pockets[id];
        let w = |f: &str| format!("pocket {id} {f}");
        if p.id != text(&e["id"], "id") {
            return Err(w("id"));
        }
        cv3(&p.center, &e["center"], Tol::Exact, &w("center"))?;
        cf(p.radius, &e["radius"], Tol::Exact, &w("radius"))?;
        cf(p.depth, &e["depth"], Tol::Exact, &w("depth"))?;
        let mut contains: Vec<&str> = p.contains.iter().map(String::as_str).collect();
        contains.sort_unstable();
        let want: Vec<&str> = e["contains"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| text(v, "contains"))
            .collect();
        if contains != want {
            return Err(w("contains"));
        }
        cf(p.a(), &e["a"], Tol::Exact, &w("a"))?;
        cf(p.b(), &e["b"], Tol::Exact, &w("b"))?;
    }
    Ok(())
}

// Applying the field overrides of the generator's specs.
macro_rules! apply_pocket_fields {
    ($s:expr, $key:expr, $x:expr) => {
        match $key {
            "l" => $s.l = $x,
            "w" => $s.w = $x,
            "cushion_width" => $s.cushion_width = $x,
            "cushion_height" => $s.cushion_height = $x,
            "cushion_nose_radius" => $s.cushion_nose_radius = $x,
            "corner_pocket_width" => $s.corner_pocket_width = $x,
            "corner_pocket_angle" => $s.corner_pocket_angle = $x,
            "corner_pocket_depth" => $s.corner_pocket_depth = $x,
            "corner_pocket_radius" => $s.corner_pocket_radius = $x,
            "corner_jaw_radius" => $s.corner_jaw_radius = $x,
            "side_pocket_width" => $s.side_pocket_width = $x,
            "side_pocket_angle" => $s.side_pocket_angle = $x,
            "side_pocket_depth" => $s.side_pocket_depth = $x,
            "side_pocket_radius" => $s.side_pocket_radius = $x,
            "side_jaw_radius" => $s.side_jaw_radius = $x,
            other => panic!("unknown specs field {other}"),
        }
    };
}

fn specs_of(kind: &str, overrides: &Value) -> TableSpecs {
    let ov = overrides.as_object().expect("specs overrides");
    match kind {
        "pocket" => {
            let mut s = PocketTableSpecs::default();
            for (k, v) in ov {
                let x = f64_of(v);
                apply_pocket_fields!(s, k.as_str(), x);
            }
            TableSpecs::Pocket(s)
        }
        "snooker" => {
            let mut s = SnookerTableSpecs::default();
            for (k, v) in ov {
                let x = f64_of(v);
                apply_pocket_fields!(s, k.as_str(), x);
            }
            TableSpecs::Snooker(s)
        }
        "billiard" => {
            let mut s = BilliardTableSpecs::default();
            for (k, v) in ov {
                let x = f64_of(v);
                match k.as_str() {
                    "l" => s.l = x,
                    "w" => s.w = x,
                    "cushion_width" => s.cushion_width = x,
                    "cushion_height" => s.cushion_height = x,
                    "cushion_nose_radius" => s.cushion_nose_radius = x,
                    other => panic!("unknown billiard specs field {other}"),
                }
            }
            TableSpecs::Billiard(s)
        }
        other => panic!("unknown kind {other}"),
    }
}

fn table_of(case: &Case) -> Result<Table> {
    Table::from_table_specs(&specs_of(
        text(&case.input["kind"], "kind"),
        &case.input["specs"],
    ))
}

// ---------------------------------------------------------------------------
// unit/objects/tables.json
// ---------------------------------------------------------------------------

fn check_specs(specs: &TableSpecs, exp: &Value) -> std::result::Result<(), String> {
    let get = |k: &str| f64_of(&exp[k]);
    let model = text(&exp["model_descr"]["name"], "model_descr.name");
    if specs.model_descr().name != model {
        return Err(format!("model_descr {}", specs.model_descr().name));
    }
    if specs.table_type().value() != text(&exp["table_type"], "table_type") {
        return Err("table_type".into());
    }
    let (height, lights) = (specs.height(), specs.lights_height());
    cf(height, &exp["height"], Tol::Exact, "height")?;
    cf(lights, &exp["lights_height"], Tol::Exact, "lights_height")?;
    match specs {
        TableSpecs::Pocket(PocketTableSpecs {
            l,
            w,
            cushion_width,
            cushion_height,
            cushion_nose_radius,
            corner_pocket_width,
            corner_pocket_angle,
            corner_pocket_depth,
            corner_pocket_radius,
            corner_jaw_radius,
            side_pocket_width,
            side_pocket_angle,
            side_pocket_depth,
            side_pocket_radius,
            side_jaw_radius,
            ..
        })
        | TableSpecs::Snooker(SnookerTableSpecs {
            l,
            w,
            cushion_width,
            cushion_height,
            cushion_nose_radius,
            corner_pocket_width,
            corner_pocket_angle,
            corner_pocket_depth,
            corner_pocket_radius,
            corner_jaw_radius,
            side_pocket_width,
            side_pocket_angle,
            side_pocket_depth,
            side_pocket_radius,
            side_jaw_radius,
            ..
        }) => {
            for (name, v) in [
                ("l", l),
                ("w", w),
                ("cushion_width", cushion_width),
                ("cushion_height", cushion_height),
                ("cushion_nose_radius", cushion_nose_radius),
                ("corner_pocket_width", corner_pocket_width),
                ("corner_pocket_angle", corner_pocket_angle),
                ("corner_pocket_depth", corner_pocket_depth),
                ("corner_pocket_radius", corner_pocket_radius),
                ("corner_jaw_radius", corner_jaw_radius),
                ("side_pocket_width", side_pocket_width),
                ("side_pocket_angle", side_pocket_angle),
                ("side_pocket_depth", side_pocket_depth),
                ("side_pocket_radius", side_pocket_radius),
                ("side_jaw_radius", side_jaw_radius),
            ] {
                check_slice(&[*v], &[get(name)], Tol::Exact, name)?;
            }
        }
        TableSpecs::Billiard(BilliardTableSpecs {
            l,
            w,
            cushion_width,
            cushion_height,
            cushion_nose_radius,
            ..
        }) => {
            for (name, v) in [
                ("l", l),
                ("w", w),
                ("cushion_width", cushion_width),
                ("cushion_height", cushion_height),
                ("cushion_nose_radius", cushion_nose_radius),
            ] {
                check_slice(&[*v], &[get(name)], Tol::Exact, name)?;
            }
        }
    }
    Ok(())
}

#[test]
fn tables_json_prebuilt_tables() {
    let doc = fixtures::load_json("unit/objects/tables.json");
    let all = doc.as_object().unwrap();
    assert_eq!(all.len(), 4);
    let names: Vec<&str> = all.keys().map(String::as_str).collect();
    let want: Vec<&str> = TableName::ALL.iter().map(|n| n.value()).collect();
    assert_eq!(names, want);
    for (name_str, entry) in all {
        let name = TableName::from_value(name_str).unwrap();
        assert_eq!(text(&entry["name"], "name"), name_str);

        // the specs
        check_specs(&prebuilt_specs(name), &entry["specs"])
            .unwrap_or_else(|e| panic!("{name_str} specs: {e}"));
        assert_eq!(TABLE_SPECS[&name], prebuilt_specs(name));

        // the table built from them: every cushion, jaw arc and pocket, and the key order
        let table = Table::prebuilt(name).unwrap();
        check_table(&table, &entry["table"]).unwrap_or_else(|e| panic!("{name_str}: {e}"));
        let table = Table::from_table_specs(&prebuilt_specs(name)).unwrap();
        check_table(&table, &entry["table"]).unwrap_or_else(|e| panic!("{name_str}: {e}"));

        // the model file of the non-PBR variant
        let path = table
            .model_descr
            .as_ref()
            .unwrap()
            .get_path(false)
            .unwrap_or_else(|e| panic!("{name_str}: {e}"));
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            text(&entry["model_path_nonpbr"], "model_path_nonpbr")
        );
        assert!(path.is_file(), "{}", path.display());

        // which table type and game types use these specs as their default (upstream
        // tests object identity: BILLIARD_WIP is the default, SUMTOTHREE_WIP is another
        // object with equal values)
        let default_types: Vec<&str> = TableType::ALL
            .iter()
            .filter(|t| _default_table_type_map(**t).ok() == Some(name))
            .map(|t| t.value())
            .collect();
        let want_types: Vec<&str> = entry["default_for_table_type"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| text(v, "type"))
            .collect();
        assert_eq!(default_types, want_types, "{name_str}");
        let default_games: Vec<&str> = GameType::ALL
            .iter()
            .filter(|g| _default_game_type_map(**g) == name)
            .map(|g| g.value())
            .collect();
        let want_games: Vec<&str> = entry["default_for_game_type"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| text(v, "game"))
            .collect();
        assert_eq!(default_games, want_games, "{name_str}");
    }
}

#[test]
fn default_specs_follow_the_maps() {
    for t in [TableType::POCKET, TableType::SNOOKER, TableType::BILLIARD] {
        let specs = default_specs_from_table_type(t).unwrap();
        assert_eq!(specs.table_type(), t);
        assert_eq!(specs, prebuilt_specs(_default_table_type_map(t).unwrap()));
    }
    for g in GameType::ALL {
        assert_eq!(
            default_specs_from_game_type(*g),
            prebuilt_specs(_default_game_type_map(*g))
        );
    }
}

#[test]
fn specs_defaults_table() {
    let doc = fixtures::load_json("c08/specs_defaults.json");
    check_specs(
        &TableSpecs::Pocket(PocketTableSpecs::default()),
        &doc["pocket"],
    )
    .unwrap();
    check_specs(
        &TableSpecs::Billiard(BilliardTableSpecs::default()),
        &doc["billiard"],
    )
    .unwrap();
    check_specs(
        &TableSpecs::Snooker(SnookerTableSpecs::default()),
        &doc["snooker"],
    )
    .unwrap();
    assert_eq!(
        TableModelDescr::null().name,
        text(&doc["model_descr_null"]["name"], "name")
    );
}

// ---------------------------------------------------------------------------
// unit/objects/cushion_*.json, table_set_cushion_height.json
// ---------------------------------------------------------------------------

/// The three results of a segment at a probe point that a fixture row may
/// record (`None`: not compared).
struct Wanted<'a> {
    normal_xy: Option<&'a Value>,
    normal_3d: Option<&'a Value>,
    nearest_nose_point: Option<&'a Value>,
}

fn norm3(v: &[f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn max_abs(values: &[&[f64; 3]]) -> f64 {
    values
        .iter()
        .flat_map(|v| v.iter())
        .fold(0.0_f64, |m, x| m.max(x.abs()))
}

/// Compare the normals (and the nearest nose point of a circular segment) at
/// `xyz` with the oracle. On the reference platform every value is bitwise.
/// Elsewhere, the geometry of a segment is a few last bits off (it is built
/// from angles), which a probe point on the cushion line or on the axis of a
/// jaw arc turns into a different sign, direction or NaN: a normal that is
/// the direction of a difference known only up to the geometry's noise is
/// compared as such (`check_direction`, CONTRACT.md 5.6).
fn check_segment(
    table: &Table,
    kind: &str,
    id: &str,
    xyz: &[f64; 3],
    want: Wanted,
) -> std::result::Result<(), String> {
    match kind {
        "linear" => {
            let s = &table.cushion_segments.linear[id];
            if let Some(exp) = want.normal_xy {
                // `side >= 0` picks the sign: on the line it is rounding noise
                let side = s.lx() * xyz[0] + s.ly() * xyz[1] + s.l0();
                let size = (s.lx() * xyz[0]).abs() + (s.ly() * xyz[1]).abs() + s.l0().abs();
                let got = s.get_normal_xy(xyz);
                let plain = cv3(&got, exp, Tol::Chain, "normal_xy");
                let flipped = got.map(|v| -v);
                if plain.is_err()
                    && !REFERENCE_PLATFORM
                    && side.abs() <= geometry_noise(size)
                    && cv3(&flipped, exp, Tol::Chain, "normal_xy").is_ok()
                {
                    // the probe is on the line: either side is a valid answer
                } else {
                    plain?;
                }
            }
            if let Some(exp) = want.normal_3d {
                let r: [f64; 3] = std::array::from_fn(|i| xyz[i] - s.p1[i]);
                let axis = s.unit_axis();
                let dot: f64 = (0..3).map(|i| r[i] * axis[i]).sum();
                let v: [f64; 3] = std::array::from_fn(|i| r[i] - dot * axis[i]);
                let noise = geometry_noise(max_abs(&[xyz, &s.p1, &s.p2]));
                check_direction(
                    &s.get_normal_3d(xyz),
                    &f64s(exp),
                    norm3(&v),
                    noise,
                    "normal_3d",
                )?;
            }
            Ok(())
        }
        "circular" => {
            let s = &table.cushion_segments.circular[id];
            let radial = [xyz[0] - s.center[0], xyz[1] - s.center[1], 0.0];
            let noise = geometry_noise(max_abs(&[xyz, &s.center]));
            let length = norm3(&radial);
            if let Some(exp) = want.normal_xy {
                check_direction(
                    &s.get_normal_xy(xyz),
                    &f64s(exp),
                    length,
                    noise,
                    "normal_xy",
                )?;
            }
            if let Some(exp) = want.nearest_nose_point {
                // compare the direction of the point from the center
                let dir = |p: &[f64]| -> Vec<f64> {
                    (0..3).map(|i| (p[i] - s.center[i]) / s.radius).collect()
                };
                if REFERENCE_PLATFORM {
                    return cv3(
                        &s.nearest_nose_point(xyz),
                        exp,
                        Tol::Unit,
                        "nearest_nose_point",
                    );
                }
                check_direction(
                    &dir(&s.nearest_nose_point(xyz)),
                    &dir(&f64s(exp)),
                    length,
                    noise,
                    "nearest_nose_point",
                )?;
            }
            if let Some(exp) = want.normal_3d {
                // the nose point is uncertain by `radius * k` of its direction
                let k_xy = if length > 0.0 {
                    noise / length
                } else {
                    f64::INFINITY
                };
                let nose = s.nearest_nose_point(xyz);
                let v: [f64; 3] = std::array::from_fn(|i| xyz[i] - nose[i]);
                let unc = noise + s.radius * k_xy.min(2.0);
                check_direction(
                    &s.get_normal_3d(xyz),
                    &f64s(exp),
                    norm3(&v),
                    unc,
                    "normal_3d",
                )?;
            }
            Ok(())
        }
        other => panic!("kind {other}"),
    }
}

fn prebuilt_cache() -> IndexMap<String, Table> {
    TableName::ALL
        .iter()
        .map(|n| (n.value().to_string(), Table::prebuilt(*n).unwrap()))
        .collect()
}

#[test]
fn cushion_get_normal_xy_table() {
    let tables = prebuilt_cache();
    let table = fixtures::load_table("unit/objects/cushion_get_normal_xy.json");
    fixtures::run_table(&table, |case| {
        let t = &tables[text(&case.input["table"], "table")];
        check_segment(
            t,
            text(&case.input["kind"], "kind"),
            text(&case.input["cushion"], "cushion"),
            &vec3(&case.input["xyz"]),
            Wanted {
                normal_xy: case.out.as_ref(),
                normal_3d: None,
                nearest_nose_point: None,
            },
        )
    });
}

#[test]
fn cushion_get_normal_3d_table() {
    let tables = prebuilt_cache();
    let table = fixtures::load_table("unit/objects/cushion_get_normal_3d.json");
    fixtures::run_table(&table, |case| {
        let t = &tables[text(&case.input["table"], "table")];
        check_segment(
            t,
            text(&case.input["kind"], "kind"),
            text(&case.input["cushion"], "cushion"),
            &vec3(&case.input["xyz"]),
            Wanted {
                normal_xy: None,
                normal_3d: case.out.as_ref(),
                nearest_nose_point: None,
            },
        )
    });
}

#[test]
fn circular_cushion_nearest_nose_point_table() {
    let tables = prebuilt_cache();
    let table = fixtures::load_table("unit/objects/circular_cushion_nearest_nose_point.json");
    fixtures::run_table(&table, |case| {
        let t = &tables[text(&case.input["table"], "table")];
        check_segment(
            t,
            "circular",
            text(&case.input["cushion"], "cushion"),
            &vec3(&case.input["xyz"]),
            Wanted {
                normal_xy: None,
                normal_3d: None,
                nearest_nose_point: case.out.as_ref(),
            },
        )
    });
}

#[test]
fn table_set_cushion_height_table() {
    let table = fixtures::load_table("unit/objects/table_set_cushion_height.json");
    fixtures::run_table(&table, |case| {
        let mut t = named(text(&case.input["table"], "table"));
        t.set_cushion_height(f64_of(&case.input["height"]))
            .map_err(|e| e.to_string())?;
        check_table(&t, case.out.as_ref().unwrap())
    });
}

// ---------------------------------------------------------------------------
// fixtures/c08
// ---------------------------------------------------------------------------

#[test]
fn tables_from_specs_table() {
    let table = fixtures::load_table("c08/tables_from_specs.json");
    assert!(table.cases.len() > 80);
    fixtures::run_table(&table, |case| {
        fixtures::check_outcome(case, table_of(case), check_table)
    });
}

#[test]
fn geometry_methods_table() {
    let table = fixtures::load_table("c08/geometry_methods.json");
    assert!(table.cases.len() > 2000);
    fixtures::run_table(&table, |case| {
        let t = table_of(case).map_err(|e| e.to_string())?;
        let xyz = vec3(&case.input["xyz"]);
        let kind = text(&case.input["segment_kind"], "segment_kind");
        let out = case.out.as_ref().unwrap();
        check_segment(
            &t,
            kind,
            text(&case.input["cushion"], "cushion"),
            &xyz,
            Wanted {
                normal_xy: Some(&out["normal_xy"]),
                normal_3d: Some(&out["normal_3d"]),
                nearest_nose_point: (kind == "circular").then(|| &out["nearest_nose_point"]),
            },
        )
    });
}

fn removed(table: &str, ids: &Value) -> Table {
    let mut t = named(table);
    for id in ids.as_array().unwrap() {
        t.cushion_segments.linear.shift_remove(text(id, "id"));
    }
    t
}

fn pair(v: (f64, f64)) -> Vec<f64> {
    vec![v.0, v.1]
}

#[test]
fn table_ops_table() {
    let table = fixtures::load_table("c08/table_ops.json");
    fixtures::run_table(&table, |case| {
        let op = text(&case.input["op"], "op");
        let a = &case.input["args"];
        let s = |k: &str| text(&a[k], k);
        match op {
            "default" => fixtures::check_outcome(
                case,
                TableType::from_value(s("table_type")).and_then(Table::default),
                check_table,
            ),
            "from_game_type" => fixtures::check_outcome(
                case,
                GameType::from_value(s("game_type")).and_then(Table::from_game_type),
                check_table,
            ),
            "prebuilt" => fixtures::check_outcome(
                case,
                TableName::from_value(s("name")).and_then(Table::prebuilt),
                check_table,
            ),
            "set_cushion_height" => {
                let mut t = named(s("table"));
                let r = t.set_cushion_height(f64_of(&a["height"])).map(|_| t);
                fixtures::check_outcome(case, r, check_table)
            }
            "set_cushion_height_unchanged" => {
                let mut t = named(s("table"));
                let before = t.clone();
                let raised = t.set_cushion_height(f64_of(&a["height"])).is_err();
                let out = case.out.as_ref().unwrap();
                if out["raised"].as_bool().unwrap() != raised {
                    return Err(format!("raised {raised}"));
                }
                if out["unchanged"].as_bool().unwrap() != (t == before) {
                    return Err("unchanged".into());
                }
                Ok(())
            }
            "w" => fixtures::check_outcome(
                case,
                removed(s("table"), &a["remove_linear"]).w(),
                |v, out| check_slice(&[*v], &[f64_of(out)], Tol::Exact, "w"),
            ),
            "l" => fixtures::check_outcome(
                case,
                removed(s("table"), &a["remove_linear"]).l(),
                |v, out| check_slice(&[*v], &[f64_of(out)], Tol::Exact, "l"),
            ),
            "center" => fixtures::check_outcome(
                case,
                removed(s("table"), &a["remove_linear"]).center().map(pair),
                |v, out| check_slice(v, &f64s(out), Tol::Exact, "center"),
            ),
            "has" => {
                let mut t = removed(s("table"), &a["remove_linear"]);
                for id in a["remove_circular"].as_array().unwrap() {
                    t.cushion_segments.circular.shift_remove(text(id, "id"));
                }
                for id in a["remove_pockets"].as_array().unwrap() {
                    t.pockets.shift_remove(text(id, "id"));
                }
                let got = [
                    t.has_linear_cushions(),
                    t.has_circular_cushions(),
                    t.has_pockets(),
                ];
                let want: Vec<bool> = case
                    .out
                    .as_ref()
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_bool().unwrap())
                    .collect();
                if got.to_vec() != want {
                    return Err(format!("{got:?} vs {want:?}"));
                }
                Ok(())
            }
            "linear_new" => {
                let direction = a["direction"].as_i64();
                let seg = LinearCushionSegment::new(
                    "s",
                    vec3(&a["p1"]),
                    vec3(&a["p2"]),
                    f64_of(&a["nose_radius"]),
                    direction,
                );
                fixtures::check_outcome(case, seg, |s, out| {
                    cv3(&s.p1, &out["p1"], Tol::Exact, "p1")?;
                    cv3(&s.p2, &out["p2"], Tol::Exact, "p2")?;
                    if s.direction != out["direction"].as_i64().unwrap() {
                        return Err("direction".into());
                    }
                    cf(s.height(), &out["height"], Tol::Exact, "height")?;
                    cf(s.lx(), &out["lx"], Tol::Exact, "lx")?;
                    cf(s.ly(), &out["ly"], Tol::Exact, "ly")?;
                    cf(s.l0(), &out["l0"], Tol::Exact, "l0")?;
                    cv3(&s.unit_axis(), &out["unit_axis"], Tol::Exact, "unit_axis")
                })
            }
            "pocket_new" => {
                let pocket = Pocket::new(
                    "p",
                    vec3(&a["center"]),
                    f64_of(&a["radius"]),
                    a["depth"].as_f64(),
                    None,
                );
                fixtures::check_outcome(case, pocket, |p, out| {
                    cv3(&p.center, &out["center"], Tol::Exact, "center")?;
                    cf(p.radius, &out["radius"], Tol::Exact, "radius")?;
                    cf(p.depth, &out["depth"], Tol::Exact, "depth")?;
                    cf(p.a(), &out["a"], Tol::Exact, "a")?;
                    cf(p.b(), &out["b"], Tol::Exact, "b")?;
                    if !p.contains.is_empty() {
                        return Err("contains".into());
                    }
                    Ok(())
                })
            }
            "pocket_remove" => {
                let contains: IndexSet<String> = a["contains"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| text(v, "contains").to_string())
                    .collect();
                let mut p = Pocket::new("p", [0.0, 0.0, 0.0], 0.05, None, Some(contains)).unwrap();
                let r = p.remove(s("remove")).map(|_| {
                    let mut left: Vec<String> = p.contains.iter().cloned().collect();
                    left.sort();
                    left
                });
                fixtures::check_outcome(case, r, |left, out| {
                    let want: Vec<&str> = out
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| text(v, "contains"))
                        .collect();
                    if left.iter().map(String::as_str).collect::<Vec<_>>() != want {
                        return Err(format!("{left:?} vs {want:?}"));
                    }
                    Ok(())
                })
            }
            "segments_new" => {
                let split = |spec: &Value| -> (String, String) {
                    let spec = text(spec, "spec");
                    match spec.split_once('=') {
                        Some((k, id)) => (k.to_string(), id.to_string()),
                        None => (spec.to_string(), spec.to_string()),
                    }
                };
                let mut linear = IndexMap::new();
                for spec in a["linear_keys"].as_array().unwrap() {
                    let (key, id) = split(spec);
                    linear.insert(
                        key,
                        LinearCushionSegment::new(
                            id,
                            [0.0, 0.0, 0.0],
                            [1.0, 0.0, 0.0],
                            0.001,
                            None,
                        )
                        .unwrap(),
                    );
                }
                let mut circular = IndexMap::new();
                for spec in a["circular_keys"].as_array().unwrap() {
                    let (key, id) = split(spec);
                    circular.insert(
                        key,
                        CircularCushionSegment::new(id, [0.0, 0.0, 0.0], 1.0, 0.001, 0.0, 1.0),
                    );
                }
                fixtures::check_outcome(case, CushionSegments::new(linear, circular), |s, out| {
                    let keys = |v: &Value| -> Vec<String> {
                        v.as_array()
                            .unwrap()
                            .iter()
                            .map(|k| text(k, "key").to_string())
                            .collect()
                    };
                    let lin: Vec<String> = s.linear.keys().cloned().collect();
                    let circ: Vec<String> = s.circular.keys().cloned().collect();
                    if lin != keys(&out["linear"]) || circ != keys(&out["circular"]) {
                        return Err("keys".into());
                    }
                    Ok(())
                })
            }
            "eq_table_variants" => {
                let a_table = named(s("table"));
                let mut b = a_table.copy();
                match s("variant") {
                    "copy" => {}
                    "reordered_linear" => {
                        b.cushion_segments.linear =
                            b.cushion_segments.linear.into_iter().rev().collect();
                    }
                    "reordered_pockets" => {
                        b.pockets = b.pockets.into_iter().rev().collect();
                    }
                    "pocket_contains" => {
                        if b.pockets.is_empty() {
                            assert!(case.out.as_ref().unwrap().is_null());
                            return Ok(());
                        }
                        b.pockets.get_index_mut(0).unwrap().1.add("1");
                    }
                    "height" => b.height = a_table.height + 1e-12,
                    "model_descr_none" => b.model_descr = None,
                    "model_descr_other" => b.model_descr = Some(TableModelDescr::new("other")),
                    "table_type" => b.table_type = TableType::OTHER,
                    "cushion_height" => b.set_cushion_height(0.05).unwrap(),
                    "drop_circular" => b.cushion_segments.circular = IndexMap::new(),
                    other => panic!("variant {other}"),
                }
                let want = case.out.as_ref().unwrap().as_bool().unwrap();
                if (a_table == b) != want {
                    return Err(format!("== is {}, expected {want}", a_table == b));
                }
                Ok(())
            }
            "copy_independent" => {
                let original = named(s("table"));
                let before = original.clone();
                let mut b = original.copy();
                if let Some((_, p)) = b.pockets.get_index_mut(0) {
                    p.add("x");
                }
                b.cushion_segments.linear.clear();
                let out = case.out.as_ref().unwrap();
                if out["original_unchanged"].as_bool().unwrap() != (original == before) {
                    return Err("original_unchanged".into());
                }
                if out["copy_linear"].as_i64().unwrap() != b.cushion_segments.linear.len() as i64 {
                    return Err("copy_linear".into());
                }
                Ok(())
            }
            other => panic!("op {other}"),
        }
    });
}

// ---------------------------------------------------------------------------
// Files: serialization/objects and serialization/systems
// ---------------------------------------------------------------------------

fn fixture_file(rel: &str) -> PathBuf {
    fixtures::path(rel)
}

fn tmp_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pooltool_c08_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Read `<stem>.json` and `<stem>.msgpack`, structure both as `T`, require the same
/// object, unstructure again and require the same tree and (after writing) the same
/// bytes as the fixture.
fn file_round_trip<T: Structure + PartialEq + std::fmt::Debug>(stem: &str) -> T {
    let mut objects = Vec::new();
    for fmt in [SerializeFormat::JSON, SerializeFormat::MSGPACK] {
        let rel = format!("serialization/objects/{stem}.{}", fmt.ext());
        let path = fixture_file(&rel);
        let tree = match fmt {
            SerializeFormat::JSON => serialize::from_json(&path),
            _ => serialize::from_msgpack(&path),
        }
        .unwrap();
        let obj = T::structure(&tree, fmt).unwrap_or_else(|e| panic!("{rel}: {e}"));
        let back = obj.unstructure(fmt);
        assert_eq!(back, tree, "{rel}: unstructure(structure(file)) differs");
        let out = tmp_file(&format!("{stem}.{}", fmt.ext()));
        match fmt {
            SerializeFormat::JSON => serialize::to_json(&back, &out),
            _ => serialize::to_msgpack(&back, &out),
        }
        .unwrap();
        assert_eq!(
            std::fs::read(&out).unwrap(),
            std::fs::read(&path).unwrap(),
            "{rel}: written bytes differ"
        );
        objects.push(obj);
    }
    assert_eq!(objects[0], objects[1], "{stem}: json and msgpack differ");
    objects.remove(0)
}

#[test]
fn table_files_round_trip_and_match_the_prebuilt_tables() {
    for (stem, name) in [
        ("table_seven_foot_showood", TableName::SEVEN_FOOT_SHOWOOD),
        ("table_snooker_generic", TableName::SNOOKER_GENERIC),
        ("table_billiard_wip", TableName::BILLIARD_WIP),
        ("table_sumtothree_wip", TableName::SUMTOTHREE_WIP),
    ] {
        let t: Table = file_round_trip(stem);
        let built = Table::prebuilt(name).unwrap();
        if REFERENCE_PLATFORM {
            assert_eq!(t, built, "{stem}");
        } else {
            // the geometry is built from angles: node by node, floats within
            // `Chain` (CONTRACT.md 5.6)
            check_value_trees(
                &t.unstructure(SerializeFormat::JSON),
                &built.unstructure(SerializeFormat::JSON),
                Tol::Chain,
                stem,
            )
            .unwrap();
        }
    }
}

#[test]
fn pocket_and_cushion_files_round_trip() {
    let t = Table::prebuilt(TableName::SEVEN_FOOT_SHOWOOD).unwrap();
    let p: Pocket = file_round_trip("pocket");
    assert_eq!(p, t.pockets["lb"]);
    let s: LinearCushionSegment = file_round_trip("linear_cushion");
    assert_eq!(s, t.cushion_segments.linear["3"]);
    let s: CircularCushionSegment = file_round_trip("circular_cushion");
    assert_eq!(s, t.cushion_segments.circular["1t"]);
}

fn files_below(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            files_below(&p, ext, out);
        } else if p.extension().is_some_and(|e| e == ext) {
            out.push(p);
        }
    }
}

/// The `table` of every saved system (all games, 2D and 3D, simulated and not) reads as a
/// `Table` and writes back to the same tree.
#[test]
fn tables_inside_system_files_round_trip() {
    let mut checked = 0;
    for (ext, fmt) in [
        ("json", SerializeFormat::JSON),
        ("msgpack", SerializeFormat::MSGPACK),
    ] {
        let mut files = Vec::new();
        files_below(&fixture_file("serialization/systems"), ext, &mut files);
        files.sort();
        for p in files {
            let tree = match fmt {
                SerializeFormat::JSON => serialize::from_json(&p),
                _ => serialize::from_msgpack(&p),
            }
            .unwrap();
            let Some(tree_table) = tree.get("table") else {
                // a MultiSystem: its systems are in the list under "multisystem"
                let systems = tree.get("multisystem").and_then(SValue::as_list).unwrap();
                for sys in systems {
                    let tt = sys.get("table").unwrap();
                    let t = Table::structure(tt, fmt).unwrap();
                    assert_eq!(&t.unstructure(fmt), tt, "{}", p.display());
                    checked += 1;
                }
                continue;
            };
            let t = Table::structure(tree_table, fmt)
                .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert_eq!(&t.unstructure(fmt), tree_table, "{}", p.display());
            checked += 1;
        }
    }
    assert!(checked >= 20, "only {checked} tables checked");
}

#[test]
fn structure_errors_are_class_validation_errors() {
    let fmt = SerializeFormat::JSON;
    let t = Table::prebuilt(TableName::SEVEN_FOOT_SHOWOOD).unwrap();

    // a missing required key
    let mut tree = t.pockets["lb"].unstructure(fmt);
    if let SValue::Map(m) = &mut tree {
        m.shift_remove("radius");
    }
    let err = Pocket::structure(&tree, fmt).unwrap_err();
    assert_eq!(err.python_name(), "ClassValidationError");

    // `__attrs_post_init__` of Pocket: center[2] must be 0
    let mut tree = t.pockets["lb"].unstructure(fmt);
    if let SValue::Map(m) = &mut tree {
        m.insert(
            "center".into(),
            SValue::List(vec![
                SValue::Float(0.0),
                SValue::Float(0.0),
                SValue::Float(1.0),
            ]),
        );
    }
    let err = Pocket::structure(&tree, fmt).unwrap_err();
    assert_eq!(err.python_name(), "ClassValidationError");
    assert!(err.message().contains("AssertionError"), "{err}");

    // the validator of CushionSegments: keys match ids
    let mut tree = t.cushion_segments.unstructure(fmt);
    if let SValue::Map(m) = &mut tree
        && let Some(SValue::Map(lin)) = m.get_mut("linear")
    {
        let seg = lin.shift_remove("3").unwrap();
        lin.insert("wrong".into(), seg);
    }
    let err = CushionSegments::structure(&tree, fmt).unwrap_err();
    assert_eq!(err.python_name(), "ClassValidationError");
    assert!(
        err.message().contains("Key 'wrong' mismatch with ID '3'"),
        "{err}"
    );

    // defaults of absent keys: direction, depth, contains, model_descr, heights
    let mut tree = t.cushion_segments.linear["3"].unstructure(fmt);
    if let SValue::Map(m) = &mut tree {
        m.shift_remove("direction");
    }
    let s = LinearCushionSegment::structure(&tree, fmt).unwrap();
    assert_eq!(s.direction, CushionDirection::BOTH);
    let mut tree = t.pockets["lb"].unstructure(fmt);
    if let SValue::Map(m) = &mut tree {
        m.shift_remove("depth");
        m.shift_remove("contains");
    }
    let p = Pocket::structure(&tree, fmt).unwrap();
    assert_eq!((p.depth, p.contains.len()), (0.08, 0));
    let mut tree = t.unstructure(fmt);
    if let SValue::Map(m) = &mut tree {
        for k in ["model_descr", "height", "lights_height"] {
            m.shift_remove(k);
        }
    }
    let t2 = Table::structure(&tree, fmt).unwrap();
    assert_eq!(
        (t2.model_descr, t2.height, t2.lights_height),
        (None, 0.708, 1.99)
    );
}

#[test]
fn pocket_contains_is_a_list_in_insertion_order() {
    let mut p = Pocket::new("p", [0.0, 0.0, 0.0], 0.05, None, None).unwrap();
    p.add("9");
    p.add("2");
    p.add("9");
    for fmt in [SerializeFormat::JSON, SerializeFormat::MSGPACK] {
        let tree = p.unstructure(fmt);
        let contains: Vec<&str> = tree
            .get("contains")
            .and_then(SValue::as_list)
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(contains, ["9", "2"]);
        assert_eq!(Pocket::structure(&tree, fmt).unwrap(), p);
    }
}

// ---------------------------------------------------------------------------
// tests/objects/table/test_components.py
// ---------------------------------------------------------------------------

fn lin_seg() -> LinearCushionSegment {
    LinearCushionSegment::new("lt", [0.0, 0.0, 0.0], [1.0, 1.0, 0.0], 0.005, None).unwrap()
}

fn circ_seg() -> CircularCushionSegment {
    CircularCushionSegment::new("circ", [0.0, 0.0, 0.0], 1.0, 0.05, 0.0, 2.0 * PI)
}

fn pocket() -> Pocket {
    Pocket::new("pocket", [0.0, 0.0, 0.0], 1.0, None, None).unwrap()
}

/// `pytest.approx`: relative 1e-6, absolute 1e-12.
fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= (1e-6 * b.abs()).max(1e-12)
}

fn dot(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn linear_segment_creation() {
    // Cannot create linear segment with different endpoint heights
    let err =
        LinearCushionSegment::new("lt", [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.005, None).unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
}

#[test]
fn linear_segment_copy() {
    let seg = lin_seg();
    let copy = seg.copy();
    // lin_seg and copy equate
    assert_eq!(seg, copy);
}

#[test]
fn linear_segment_get_normal_xy_points_toward_xyz() {
    for (p1, p2) in [
        ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        ([1.0, 1.0, 0.0], [0.0, 0.0, 0.0]),
        ([2.0, -1.0, 0.0], [-3.0, 4.0, 0.0]),
    ] {
        for side in [1.0_f64, -1.0] {
            let seg = LinearCushionSegment::new("lt", p1, p2, 0.005, None).unwrap();
            let axis: [f64; 3] = std::array::from_fn(|i| seg.p2[i] - seg.p1[i]);
            let perpendicular = [-axis[1], axis[0], 0.0];
            let extra = [0.0, 0.0, 0.5];
            let xyz: [f64; 3] = std::array::from_fn(|i| {
                (seg.p1[i] + seg.p2[i]) / 2.0 + side * 0.3 * perpendicular[i] + extra[i]
            });

            let normal = seg.get_normal_xy(&xyz);

            assert_eq!(normal[2], 0.0);
            assert!(approx(dot(&normal, &normal).sqrt(), 1.0));
            assert!(approx(dot(&normal, &axis), 0.0));
            let toward: [f64; 3] = perpendicular.map(|v| side * v);
            assert!(dot(&normal, &toward) > 0.0, "{p1:?} {p2:?} {side}");
        }
    }
}

#[test]
fn circular_segment_copy() {
    let seg = circ_seg();
    assert_eq!(seg, seg.copy());
}

#[test]
fn pocket_creation() {
    // Third component must be 0 (z=0)
    let err = Pocket::new("pocket", [0.0, 0.0, 3.0], 1.0, None, None).unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");

    // That's better
    Pocket::new("pocket", [0.0, 0.0, 0.0], 1.0, None, None).unwrap();
}

#[test]
fn pocket_modifiability() {
    // One can add and remove from `contains`
    let mut p = pocket();
    p.add("dummy");
    assert!(p.contains.contains("dummy"));
    p.remove("dummy").unwrap();
    assert!(p.contains.is_empty());
}

#[test]
fn pocket_copy() {
    let mut p = pocket();
    let mut copy = p.copy();

    // pocket and copy equate
    assert_eq!(p, copy);
    assert_eq!(p.center, copy.center);

    // contains is mutable, so separate objects is necessary
    assert_eq!(p.contains, copy.contains);
    copy.add("x");
    assert!(p.contains.is_empty());
    p.add("y");
    assert!(!copy.contains.contains("y"));
}

#[test]
fn cushion_segments_copy() {
    let (lin, circ) = (lin_seg(), circ_seg());
    let segments = CushionSegments::new(
        IndexMap::from([(lin.id.clone(), lin.clone())]),
        IndexMap::from([(circ.id.clone(), circ.clone())]),
    )
    .unwrap();
    let mut copy = segments.copy();

    // segments and copy equate
    assert_eq!(segments, copy);

    // But you can add new elements to `copy` without changing `segments`
    copy.linear.insert("new".into(), lin);
    assert!(!segments.linear.contains_key("new"));
    assert_ne!(segments, copy);
}

#[test]
fn cushion_segments_id_clash() {
    let (lin, circ) = (lin_seg(), circ_seg());
    let lin_map = |key: &str| IndexMap::from([(key.to_string(), lin.clone())]);
    let circ_map = |key: &str| IndexMap::from([(key.to_string(), circ.clone())]);

    // No problem
    CushionSegments::new(lin_map(&lin.id), circ_map(&circ.id)).unwrap();

    // Keys don't match value IDs
    for (l, c) in [
        ("wrong", circ.id.as_str()),
        (lin.id.as_str(), "wrong"),
        (":(", "wrong"),
    ] {
        let err = CushionSegments::new(lin_map(l), circ_map(c)).unwrap_err();
        assert_eq!(err.python_name(), "AssertionError");
    }
}

#[test]
fn circular_segment_nearest_nose_point() {
    let seg = circ_seg();
    let p = seg.nearest_nose_point(&[3.0, 4.0, 2.0]);
    for (got, want) in p.iter().zip([0.6, 0.8, 0.0]) {
        assert!(approx(*got, want), "{p:?}");
    }
}

#[test]
fn circular_segment_normal_points_from_nearest_nose_point() {
    let seg = circ_seg();
    let n = seg.get_normal_3d(&[3.0, 4.0, 2.0]);
    let norm = (2.4_f64 * 2.4 + 3.2 * 3.2 + 2.0 * 2.0).sqrt();
    for (got, want) in n.iter().zip([2.4 / norm, 3.2 / norm, 2.0 / norm]) {
        assert!(approx(*got, want), "{n:?}");
    }
}

#[test]
fn circular_segment_normal_tilts_down_for_center_below_nose_circle() {
    let seg = circ_seg();
    let n = seg.get_normal_3d(&[1.5, 0.0, -0.3]);
    let h = 0.5_f64.hypot(0.3);
    for (got, want) in n.iter().zip([0.5 / h, 0.0, -0.3 / h]) {
        assert!(approx(*got, want), "{n:?}");
    }
}

#[test]
fn circular_segment_normal_on_axis_is_vertical() {
    let seg = circ_seg();
    assert_eq!(seg.get_normal_3d(&[0.0, 0.0, 0.5]), [0.0, 0.0, 1.0]);
    assert_eq!(seg.get_normal_3d(&[0.0, 0.0, -0.5]), [0.0, 0.0, -1.0]);
    // a point level with the nose circle counts as above (`>=`)
    assert_eq!(seg.get_normal_3d(&[0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
}

// ---------------------------------------------------------------------------
// tests/objects/table/test_datatypes.py
// ---------------------------------------------------------------------------

#[test]
fn table_copy() {
    let table = Table::default(TableType::POCKET).unwrap();
    let new = table.copy();

    // new and table equate
    assert_eq!(new, table);
    assert_eq!(new.model_descr, table.model_descr);
}

#[test]
fn set_cushion_height() {
    let mut table = Table::default(TableType::POCKET).unwrap();
    // Store initial values for verification
    let initial = table.clone();

    let new_height = 0.85;
    table.set_cushion_height(new_height).unwrap();

    for (id, segment) in &table.cushion_segments.linear {
        // Height property updated
        assert_eq!(segment.height(), new_height);

        // p1 and p2 z-coordinates updated
        assert_eq!(segment.p1[2], new_height);
        assert_eq!(segment.p2[2], new_height);

        // x,y coordinates unchanged
        let before = &initial.cushion_segments.linear[id];
        assert_eq!(segment.p1[..2], before.p1[..2]);
        assert_eq!(segment.p2[..2], before.p2[..2]);
        // the rest is kept
        assert_eq!(
            (segment.nose_radius, segment.direction),
            (before.nose_radius, before.direction)
        );
    }

    for (id, segment) in &table.cushion_segments.circular {
        // Height property updated
        assert_eq!(segment.height(), new_height);

        // center z-coordinate updated
        assert_eq!(segment.center[2], new_height);

        // x,y coordinates unchanged
        let before = &initial.cushion_segments.circular[id];
        assert_eq!(segment.center[..2], before.center[..2]);
        assert_eq!(segment.arc_span, before.arc_span);
    }
}

#[test]
fn jaw_arcs_run_between_the_rail_ends() {
    let table = Table::default(TableType::POCKET).unwrap();
    let ends: Vec<[f64; 2]> = table
        .cushion_segments
        .linear
        .values()
        .flat_map(|s| [[s.p1[0], s.p1[1]], [s.p2[0], s.p2[1]]])
        .collect();
    for jaw in table.cushion_segments.circular.values() {
        assert!(0.0 < jaw.arc_span && jaw.arc_span < PI);
        for azimuth in [jaw.arc_start, jaw.arc_start + jaw.arc_span] {
            let point = [
                jaw.center[0] + jaw.radius * azimuth.cos(),
                jaw.center[1] + jaw.radius * azimuth.sin(),
            ];
            let nearest = ends
                .iter()
                .map(|e| ((e[0] - point[0]).powi(2) + (e[1] - point[1]).powi(2)).sqrt())
                .fold(f64::INFINITY, f64::min);
            assert!(nearest < 1e-9, "{}: {nearest}", jaw.id);
        }
    }
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_jaw_arc.py (the fixture)
// ---------------------------------------------------------------------------

const RING_RADIUS: f64 = 0.05;

/// The rounded corner of `test_jaw_arc.py`: two perpendicular linear segments joined by a
/// nose circle tangent to both, with `arc_span` radians of nose circle from azimuth 0.
fn corner_table(arc_span: f64) -> Table {
    let specs = PocketTableSpecs::default();
    let h = specs.cushion_height;
    let nose = specs.cushion_nose_radius;
    let center = [-RING_RADIUS, -RING_RADIUS, specs.cushion_height];
    let linear = IndexMap::from([
        (
            "top".to_string(),
            LinearCushionSegment::new(
                "top",
                [-1.0, 0.0, h],
                [-RING_RADIUS, 0.0, h],
                nose,
                Some(CushionDirection::BOTH),
            )
            .unwrap(),
        ),
        (
            "right".to_string(),
            LinearCushionSegment::new(
                "right",
                [0.0, -1.0, h],
                [0.0, -RING_RADIUS, h],
                nose,
                Some(CushionDirection::BOTH),
            )
            .unwrap(),
        ),
    ]);
    let jaw = CircularCushionSegment::new("jaw", center, RING_RADIUS, nose, 0.0, arc_span);
    Table::new(
        CushionSegments::new(linear, IndexMap::from([("jaw".to_string(), jaw)])).unwrap(),
        IndexMap::new(),
        TableType::OTHER,
        None,
        None,
        None,
    )
}

#[test]
fn jaw_arc_corner_table_is_built() {
    for span in [PI / 2.0, 2.0 * PI] {
        let t = corner_table(span);
        assert_eq!(t.table_type, TableType::OTHER);
        assert_eq!(t.model_descr, None);
        assert_eq!((t.height, t.lights_height), (0.708, 1.99));
        assert!(t.has_linear_cushions() && t.has_circular_cushions() && !t.has_pockets());
        let jaw = &t.cushion_segments.circular["jaw"];
        assert_eq!(jaw.arc_span, span);
        assert_eq!(jaw.height(), PocketTableSpecs::default().cushion_height);
        // the two rail ends that meet the ring (what `_jaw_arc` looks for)
        assert_eq!(
            _jaw_arc(&jaw.center, jaw.radius, &t.cushion_segments.linear).unwrap(),
            (0.0, PI / 2.0)
        );
        // a table without w/l ids: the geometry properties assert
        assert_eq!(t.w().unwrap_err().python_name(), "AssertionError");
        assert_eq!(t.l().unwrap_err().python_name(), "AssertionError");
    }
}

// ---------------------------------------------------------------------------
// Quirks and behavior without a table in the fixtures
// ---------------------------------------------------------------------------

/// Q-O11: `Pocket.depth` stays 0.08 whatever the specs say; the spec depth only offsets
/// the center.
#[test]
fn quirk_pocket_depth_is_never_taken_from_the_specs() {
    let specs = PocketTableSpecs {
        corner_pocket_depth: 0.2,
        side_pocket_depth: 0.3,
        ..PocketTableSpecs::default()
    };
    let pockets = create_pocket_table_pockets(&specs);
    assert!(pockets.values().all(|p| p.depth == 0.08));
    let c_d = 0.2 / 2.0_f64.sqrt();
    assert_eq!(pockets["lb"].center, [-c_d, -c_d, 0.0]);
    assert_eq!(pockets["lc"].center, [-0.3, specs.l / 2.0, 0.0]);
    assert_eq!(
        pockets.keys().map(String::as_str).collect::<Vec<_>>(),
        ["lb", "lc", "lt", "rb", "rc", "rt"]
    );
}

/// Q-O12: the named snooker specs differ from `SnookerTableSpecs()`, `BILLIARD_WIP` and
/// `SUMTOTHREE_WIP` are identical, and `_default_table_type_map` lacks `OTHER`.
#[test]
fn quirk_collection_of_named_specs() {
    let named_snooker = prebuilt_specs(TableName::SNOOKER_GENERIC);
    assert_ne!(
        named_snooker,
        TableSpecs::Snooker(SnookerTableSpecs::default())
    );
    match named_snooker {
        TableSpecs::Snooker(s) => {
            assert_eq!((s.l, s.w), (3.569, 1.778));
            assert_eq!(s.cushion_nose_radius, 0.001);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        prebuilt_specs(TableName::BILLIARD_WIP),
        prebuilt_specs(TableName::SUMTOTHREE_WIP)
    );
    let err = _default_table_type_map(TableType::OTHER).unwrap_err();
    assert_eq!(err.python_name(), "KeyError");
    assert_eq!(err.message(), "<TableType.OTHER: 'other'>");
    assert_eq!(
        Table::default(TableType::OTHER).unwrap_err().python_name(),
        "KeyError"
    );
    assert_eq!(
        default_specs_from_table_type(TableType::OTHER)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    // the specs of the 7 ft table equal `PocketTableSpecs()` except the model name
    let showood = prebuilt_specs(TableName::SEVEN_FOOT_SHOWOOD);
    assert_eq!(
        showood,
        TableSpecs::Pocket(PocketTableSpecs {
            model_descr: TableModelDescr::new("seven_foot_showood"),
            ..PocketTableSpecs::default()
        })
    );
}

/// Q-O13 (the part that exists in Rust): `Pocket` equality compares `contains` as a list
/// in iteration order (upstream `attrs.astuple` turns the set into a list); the port
/// iterates in insertion order (CONTRACT.md D7). The read-only flag upstream flips on the
/// caller's array has no counterpart.
#[test]
fn quirk_pocket_contains_compares_in_insertion_order() {
    let make = |ids: &[&str]| {
        let mut p = pocket();
        for id in ids {
            p.add(id);
        }
        p
    };
    assert_eq!(make(&["a", "b"]), make(&["a", "b"]));
    assert_ne!(make(&["a", "b"]), make(&["b", "a"]));
    assert_ne!(make(&["a"]), make(&["a", "b"]));
    // dictionary equality ignores order (Python dicts)
    let t = Table::default(TableType::POCKET).unwrap();
    let mut shuffled = t.copy();
    shuffled.pockets = shuffled.pockets.into_iter().rev().collect();
    assert_eq!(t, shuffled);
}

/// Q-O14: `lx`, `ly` and `l0` use the exact-zero test `p2x - p1x == 0` for vertical
/// cushions; a segment that is vertical to within rounding is an ordinary one.
#[test]
fn quirk_vertical_cushion_needs_an_exact_zero() {
    let vertical =
        LinearCushionSegment::new("v", [0.0, 0.0, 0.1], [0.0, 1.0, 0.1], 0.001, None).unwrap();
    assert_eq!((vertical.lx(), vertical.ly()), (1.0, 0.0));
    assert!(vertical.l0().is_sign_negative() && vertical.l0() == 0.0); // `-p1x` of 0.0
    let shifted =
        LinearCushionSegment::new("v", [0.25, 0.0, 0.1], [0.25, 1.0, 0.1], 0.001, None).unwrap();
    assert_eq!(
        (shifted.lx(), shifted.ly(), shifted.l0()),
        (1.0, 0.0, -0.25)
    );

    let nearly =
        LinearCushionSegment::new("n", [0.0, 0.0, 0.1], [1e-300, 1.0, 0.1], 0.001, None).unwrap();
    assert_eq!(nearly.ly(), 1.0);
    assert_eq!(nearly.lx(), -1.0 / 1e-300);
    assert_eq!(nearly.l0(), 0.0); // 1e300 * 0 - 0

    let horizontal =
        LinearCushionSegment::new("h", [0.0, 2.0, 0.1], [1.0, 2.0, 0.1], 0.001, None).unwrap();
    // -(0) / 1 is -0.0; l0 = 0 / 1 * 0 - 2
    assert!(horizontal.lx().is_sign_negative() && horizontal.lx() == 0.0);
    assert_eq!((horizontal.ly(), horizontal.l0()), (1.0, -2.0));
    // a point on the line takes the `>= 0` branch and keeps the normal's sign
    let n = horizontal.get_normal_xy(&[0.5, 2.0, 0.3]);
    assert_eq!(n[1], 1.0);
}

/// Q-O15: `Table.w`, `l` and `center` need the cushion ids 3/12 and 9/18 and assert
/// otherwise; `set_cushion_height` rebuilds every segment.
#[test]
fn quirk_w_and_l_come_from_segment_ids() {
    let mut t = named("7 Ft Showood");
    assert_eq!(t.w().unwrap(), 0.9906);
    assert_eq!(t.l().unwrap(), 1.9812);
    assert_eq!(t.center().unwrap(), (0.9906 / 2.0, 1.9812 / 2.0));
    t.cushion_segments.linear.shift_remove("12");
    assert_eq!(t.w().unwrap_err().python_name(), "AssertionError");
    assert!(t.l().is_ok());
    assert_eq!(t.center().unwrap_err().python_name(), "AssertionError");
    t.cushion_segments.linear.shift_remove("18");
    assert_eq!(t.l().unwrap_err().python_name(), "AssertionError");
}

/// `set_cushion_height(NaN)` fails while rebuilding the linear segments
/// (`p1[2] == p2[2]` is false for NaN) and leaves the table unchanged; with no linear
/// segments nothing fails.
#[test]
fn set_cushion_height_with_nan() {
    let mut t = named("7 Ft Showood");
    let before = t.clone();
    let err = t.set_cushion_height(f64::NAN).unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
    assert_eq!(t, before);
    t.cushion_segments.linear.clear();
    t.set_cushion_height(f64::NAN).unwrap();
    assert!(
        t.cushion_segments
            .circular
            .values()
            .all(|c| c.center[2].is_nan())
    );
}

#[test]
fn zero_vectors_give_nan_not_errors() {
    // numba divides arrays without raising
    let c = circ_seg();
    let n = c.get_normal_xy(&[0.0, 0.0, 5.0]);
    assert!(n.iter().all(|x| x.is_nan()));
    assert_eq!(c.nearest_nose_point(&[0.0, 0.0, 5.0]), [1.0, 0.0, 0.0]);
    // xyz == p1: r == 0, 0/0
    let l = lin_seg();
    assert!(l.get_normal_3d(&[0.0, 0.0, 0.0]).iter().all(|x| x.is_nan()));
}

#[test]
fn jaw_arc_needs_exactly_two_rail_ends() {
    let t = named("7 Ft Showood");
    let jaw = &t.cushion_segments.circular["1t"];
    // radius that no rail end lies on
    let err = _jaw_arc(&jaw.center, 0.5, &t.cushion_segments.linear).unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
    assert_eq!(err.message(), "0 rail ends on the nose circle");
    // the real one
    assert!(_jaw_arc(&jaw.center, jaw.radius, &t.cushion_segments.linear).is_ok());
}

#[test]
fn layout_functions_accept_either_specs_class() {
    let pocket = PocketTableSpecs::default();
    let snooker = SnookerTableSpecs::default();
    let a = create_pocket_table_cushion_segments(&pocket).unwrap();
    let b = create_pocket_table_cushion_segments(&snooker).unwrap();
    assert_eq!(a.linear.len(), 18);
    assert_eq!(a.circular.len(), 12);
    assert_ne!(a, b);
    let billiard = create_billiard_table_cushion_segments(&BilliardTableSpecs::default()).unwrap();
    assert_eq!(
        billiard
            .linear
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["3", "12", "9", "18"]
    );
    assert!(billiard.circular.is_empty());
    assert_eq!(
        a.linear.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "3", "6", "15", "12", "18", "9", "5", "4", "13", "14", "1", "2", "8", "7", "11", "10",
            "16", "17"
        ]
    );
    assert_eq!(
        a.circular.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "1t", "2t", "4t", "5t", "7t", "8t", "10t", "11t", "13t", "14t", "16t", "17t"
        ]
    );
}

// ---------------------------------------------------------------------------
// Enums, specs and the model path
// ---------------------------------------------------------------------------

#[test]
fn enums_have_the_file_values() {
    assert_eq!(
        TableType::ALL.iter().map(|t| t.value()).collect::<Vec<_>>(),
        ["pocket", "billiard", "snooker", "other"]
    );
    assert_eq!(
        TableName::ALL.iter().map(|t| t.value()).collect::<Vec<_>>(),
        [
            "7 Ft Showood",
            "Generic Snooker",
            "Billiard (work in progress)",
            "Sum to Three (work in progress)"
        ]
    );
    assert_eq!(
        TableName::from_value("nope").unwrap_err().message(),
        "'nope' is not a valid TableName"
    );
    assert_eq!(
        TableType::from_value("Pocket").unwrap_err().python_name(),
        "ValueError"
    );
    assert_eq!(CushionDirection::SIDE1, 0);
    assert_eq!(CushionDirection::SIDE2, 1);
    assert_eq!(CushionDirection::BOTH, 2);
    let from_constants: serde_json::Value = fixtures::load_json("unit/registry/constants.json");
    for (name, value) in from_constants["table_names"].as_object().unwrap() {
        let member = TableName::from_value(text(value, "value")).unwrap();
        assert_eq!(member.name(), name);
    }
    for (name, value) in from_constants["table_types"].as_object().unwrap() {
        let member = TableType::from_value(text(value, "value")).unwrap();
        assert_eq!(member.name(), name);
    }
}

#[test]
fn model_path_prefers_pbr_when_asked_and_present() {
    let dir = std::env::temp_dir().join(format!("pooltool_c08_models_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (name, files) in [
        ("both", vec!["both.glb", "both_pbr.glb"]),
        ("base", vec!["base.glb"]),
        ("pbr_only", vec!["pbr_only_pbr.glb"]),
    ] {
        let d = dir.join("table").join(name);
        std::fs::create_dir_all(&d).unwrap();
        for f in files {
            std::fs::write(d.join(f), b"glb").unwrap();
        }
    }
    let path = |name: &str, pbr: bool| {
        TableModelDescr::new(name)
            .get_path_in(&dir, pbr)
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_string())
    };
    assert_eq!(path("both", false).unwrap(), "both.glb");
    assert_eq!(path("both", true).unwrap(), "both_pbr.glb");
    assert_eq!(path("base", false).unwrap(), "base.glb");
    assert_eq!(path("base", true).unwrap(), "base.glb");
    // a PBR file without the base file serves the PBR request only (`use_pbr and
    // pbr_path.exists()` is checked first), the plain request fails
    assert_eq!(path("pbr_only", true).unwrap(), "pbr_only_pbr.glb");
    let err: Error = path("pbr_only", false).unwrap_err();
    assert_eq!(err.python_name(), "ConfigError");
    assert_eq!(
        err.message(),
        "Couldn't find table model with name: pbr_only"
    );
    assert_eq!(
        path("missing", true).unwrap_err().python_name(),
        "ConfigError"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn model_files_of_the_shipped_tables() {
    let file = |name: &str, pbr: bool| {
        TableModelDescr::new(name)
            .get_path(pbr)
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(file("seven_foot_showood", false), "seven_foot_showood.glb");
    assert_eq!(
        file("seven_foot_showood", true),
        "seven_foot_showood_pbr.glb"
    );
    assert_eq!(file("snooker_generic", true), "snooker_generic.glb");
    assert_eq!(file("null", true), "null_pbr.glb");
    assert_eq!(TableModelDescr::null().name, "null");
    assert_eq!(
        TableModelDescr::new("nope")
            .get_path(false)
            .unwrap_err()
            .python_name(),
        "ConfigError"
    );
}

#[test]
fn from_table_specs_copies_the_visual_fields() {
    let specs = TableSpecs::Pocket(PocketTableSpecs {
        height: 0.5,
        lights_height: 2.5,
        model_descr: TableModelDescr::new("custom"),
        ..PocketTableSpecs::default()
    });
    let t = Table::from_table_specs(&specs).unwrap();
    assert_eq!(t.table_type, TableType::POCKET);
    assert_eq!((t.height, t.lights_height), (0.5, 2.5));
    assert_eq!(t.model_descr, Some(TableModelDescr::new("custom")));
    assert_eq!(t.pockets.len(), 6);
    let b = Table::from_table_specs(&TableSpecs::Billiard(BilliardTableSpecs::default())).unwrap();
    assert!(b.pockets.is_empty());
    assert_eq!(b.table_type, TableType::BILLIARD);
}
