//! Tests of work package C03: codecs (`compat::{json, msgpack, yaml}`) and
//! `serialize` (`Value`, `Structure`, `Convert`).
//!
//! Fixtures: `fixtures/c03/codecs.json` (written by `oracle/gen_c03.py`: what
//! Python's json, msgpack(+numpy) and PyYAML write and read) and every file of
//! `fixtures/serialization/` that pooltool itself wrote (parse it, write it
//! back, the bytes must be identical).

use std::path::{Path, PathBuf};

use pooltool::compat::{IndexMap, json, msgpack, yaml};
use pooltool::error::Error;
use pooltool::serialize::{
    Convert, Fields, MapBuilder, NdArray, SerializeFormat, Structure, Value, conversion,
};
use pooltool::testkit::fixtures::{load_json, path as fixture_path};
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Tree encoding of fixtures/c03/codecs.json (see oracle/gen_c03.py)
// ---------------------------------------------------------------------------

fn bits(h: &J) -> f64 {
    f64::from_bits(u64::from_str_radix(h.as_str().expect("hex bits"), 16).expect("hex"))
}

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).expect("hex"))
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn dec(t: &J) -> Value {
    match t {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Object(o) => {
            let (k, v) = o.iter().next().expect("tagged value");
            match k.as_str() {
                "s" => Value::Str(v.as_str().unwrap().to_string()),
                "i" => Value::Int(v.as_i64().expect("i64 in the fixture")),
                "f" => Value::Float(bits(v)),
                "b" => Value::Bytes(unhex(v.as_str().unwrap())),
                "a" => Value::Array(NdArray::new(
                    v["shape"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|d| d.as_u64().unwrap() as usize)
                        .collect(),
                    v["data"].as_array().unwrap().iter().map(bits).collect(),
                )),
                "l" => Value::List(v.as_array().unwrap().iter().map(dec).collect()),
                "m" => Value::Map(
                    v.as_array()
                        .unwrap()
                        .iter()
                        .map(|kv| (kv[0].as_str().unwrap().to_string(), dec(&kv[1])))
                        .collect(),
                ),
                other => panic!("unknown tree tag {other}"),
            }
        }
        other => panic!("bad tree {other}"),
    }
}

/// `tolist` applied to every array (what the JSON hook does).
fn listify(v: &Value) -> Value {
    match v {
        Value::Array(a) => a.tolist(),
        Value::List(l) => Value::List(l.iter().map(listify).collect()),
        Value::Map(m) => Value::Map(m.iter().map(|(k, x)| (k.clone(), listify(x))).collect()),
        other => other.clone(),
    }
}

/// Equality where every NaN equals every NaN: PyYAML's `.nan` has the sign bit
/// set (x86 default NaN), Rust's `NAN` has not.
fn eq_nan(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) if x.is_nan() && y.is_nan() => true,
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| eq_nan(p, q))
        }
        (Value::Map(x), Value::Map(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|((k1, v1), (k2, v2))| k1 == k2 && eq_nan(v1, v2))
        }
        _ => a == b,
    }
}

fn codecs() -> J {
    load_json("c03/codecs.json")
}

// ---------------------------------------------------------------------------
// Python's tables
// ---------------------------------------------------------------------------

#[test]
fn json_write_matches_python() {
    let doc = codecs();
    let mut n = 0;
    for case in doc["write"].as_array().unwrap() {
        let Some(want) = case.get("json").and_then(|j| j.as_str()) else {
            continue;
        };
        let name = case["name"].as_str().unwrap();
        let tree = dec(&case["tree"]);
        let got = json::dumps(&tree).unwrap();
        assert_eq!(got, want, "json write of {name}");
        // And the text reads back to the same tree (arrays as lists).
        let back = json::loads(want).unwrap();
        assert_eq!(back, listify(&tree), "json read-back of {name}");
        n += 1;
    }
    assert!(n > 300, "only {n} json write cases");
}

#[test]
fn msgpack_write_and_read_match_python() {
    let doc = codecs();
    let mut n = 0;
    for case in doc["write"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let want = unhex(case["msgpack"].as_str().unwrap());
        let tree = dec(&case["tree"]);
        let got = msgpack::packb(&tree).unwrap();
        assert_eq!(hex(&got), hex(&want), "msgpack write of {name}");
        assert_eq!(
            msgpack::unpackb(&want).unwrap(),
            tree,
            "msgpack read of {name}"
        );
        n += 1;
    }
    assert!(n > 340, "only {n} msgpack write cases");
}

#[test]
fn yaml_write_matches_python() {
    let doc = codecs();
    let mut n = 0;
    for case in doc["write"].as_array().unwrap() {
        let Some(want) = case.get("yaml").and_then(|j| j.as_str()) else {
            continue;
        };
        let name = case["name"].as_str().unwrap();
        let tree = dec(&case["tree"]);
        let got = yaml::dump(&tree).unwrap();
        assert_eq!(got, want, "yaml write of {name}");
        // The text reads back to the same tree.
        let back = yaml::safe_load(want).unwrap_or_else(|e| panic!("{name}: {e}\n{want}"));
        assert!(eq_nan(&back, &tree), "yaml read-back of {name}\n{want}");
        n += 1;
    }
    assert!(n > 300, "only {n} yaml write cases");
}

#[test]
fn yaml_read_matches_python() {
    let doc = codecs();
    let (mut ok, mut err, mut skipped) = (0, 0, 0);
    for case in doc["read_yaml"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let got = yaml::safe_load(text);
        if let Some(want) = case.get("ok") {
            let want = dec(want);
            match got {
                Ok(v) => assert!(
                    eq_nan(&v, &want),
                    "yaml read of {text:?}: {v:?} != {want:?}"
                ),
                Err(e) => panic!("yaml read of {text:?}: {e}"),
            }
            ok += 1;
        } else if case.get("error").is_some() {
            assert!(
                got.is_err(),
                "yaml read of {text:?} should fail, got {got:?}"
            );
            err += 1;
        } else {
            skipped += 1;
        }
    }
    assert!(
        ok > 60 && err > 10,
        "ok {ok}, error {err}, skipped {skipped}"
    );
}

#[test]
fn json_read_matches_python() {
    let doc = codecs();
    let (mut ok, mut err) = (0, 0);
    for case in doc["read_json"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let got = json::loads(text);
        if let Some(want) = case.get("ok") {
            let want = dec(want);
            match got {
                Ok(v) => assert_eq!(v, want, "json read of {text:?}"),
                Err(e) => panic!("json read of {text:?}: {e}"),
            }
            ok += 1;
        } else {
            let e = got.expect_err(&format!("json read of {text:?} should fail"));
            assert_eq!(e.python_name(), "ValueError", "{text:?}");
            err += 1;
        }
    }
    assert!(ok > 30 && err > 20, "ok {ok}, error {err}");
}

#[test]
fn msgpack_read_matches_python() {
    let doc = codecs();
    let (mut ok, mut err) = (0, 0);
    for case in doc["read_msgpack"].as_array().unwrap() {
        let h = case["hex"].as_str().unwrap();
        let got = msgpack::unpackb(&unhex(h));
        if let Some(want) = case.get("ok") {
            let want = dec(want);
            match got {
                Ok(v) => assert_eq!(v, want, "msgpack read of {h}"),
                Err(e) => panic!("msgpack read of {h}: {e}"),
            }
            ok += 1;
        } else {
            assert!(got.is_err(), "msgpack read of {h} should fail");
            err += 1;
        }
    }
    assert!(ok > 35 && err >= 3, "ok {ok}, error {err}");
}

// ---------------------------------------------------------------------------
// The files pooltool wrote
// ---------------------------------------------------------------------------

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files_below(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn serialization_files(ext: &str) -> Vec<PathBuf> {
    let mut all = Vec::new();
    files_below(&fixture_path("serialization"), &mut all);
    // The three generator-written summaries are not pooltool files.
    let not_pooltool = [
        "behaviour.json",
        "settings_metadata.json",
        "support_matrix.json",
    ];
    all.into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .filter(|p| {
            !not_pooltool
                .iter()
                .any(|n| p.file_name().is_some_and(|f| f == *n))
        })
        .collect()
}

#[test]
fn pooltool_json_files_round_trip_bytes() {
    let files = serialization_files("json");
    assert!(files.len() >= 50, "{} json files", files.len());
    for p in &files {
        let text = std::fs::read_to_string(p).unwrap();
        let v = json::loads(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_eq!(json::dumps(&v).unwrap(), text, "{}", p.display());
        // Through the files API too.
        let v2 = pooltool::serialize::from_json(p).unwrap();
        assert_eq!(v2, v);
    }
}

#[test]
fn pooltool_msgpack_files_round_trip_bytes() {
    let files = serialization_files("msgpack");
    assert!(files.len() >= 200, "{} msgpack files", files.len());
    for p in &files {
        let raw = std::fs::read(p).unwrap();
        let v = msgpack::unpackb(&raw).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_eq!(
            hex(&msgpack::packb(&v).unwrap()),
            hex(&raw),
            "{}",
            p.display()
        );
    }
}

#[test]
fn pooltool_yaml_files_round_trip_bytes() {
    let files = serialization_files("yaml");
    assert!(files.len() >= 25, "{} yaml files", files.len());
    for p in &files {
        let text = std::fs::read_to_string(p).unwrap();
        let v = yaml::safe_load(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_eq!(yaml::dump(&v).unwrap(), text, "{}", p.display());
    }
}

/// `general.yaml` and `resolver.yaml` are the same data as their JSON twins
/// (the oracle wrote both from one object).
#[test]
fn yaml_and_json_twins_agree() {
    let pairs = [
        "config/general_default",
        "config/general_modified",
        "config/resolver_2d_default",
        "config/resolver_3d_default",
    ];
    for stem in pairs {
        let y = pooltool::serialize::from_yaml(fixture_path(&format!("serialization/{stem}.yaml")))
            .unwrap();
        let j = pooltool::serialize::from_json(fixture_path(&format!("serialization/{stem}.json")))
            .unwrap();
        // JSON of the resolver carries no `version` key order difference; both
        // are dict-equal as trees only when the key orders agree.
        assert_eq!(y, j, "{stem}");
    }
}

/// JSON and msgpack twins of one object carry the same numbers: the msgpack
/// arrays are the JSON lists.
#[test]
fn json_and_msgpack_twins_agree_on_flat_objects() {
    for stem in [
        "ball_params",
        "cue",
        "cue_specs",
        "pocket",
        "linear_cushion",
        "circular_cushion",
    ] {
        let j = pooltool::serialize::from_json(fixture_path(&format!(
            "serialization/objects/{stem}.json"
        )))
        .unwrap();
        let m = pooltool::serialize::from_msgpack(fixture_path(&format!(
            "serialization/objects/{stem}.msgpack"
        )))
        .unwrap();
        assert_eq!(listify(&m), j, "{stem}");
    }
}

// ---------------------------------------------------------------------------
// serialize: Value, Structure, Convert
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct Probe {
    id: String,
    t: f64,
    s: i64,
    rvw: [[f64; 3]; 3],
    p1: [f64; 3],
    note: Option<String>,
    extra: Vec<f64>,
    by_name: IndexMap<String, i64>,
}

impl Structure for Probe {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("t", &self.t)
            .field("s", &self.s)
            .field("rvw", &self.rvw)
            .field("p1", &self.p1)
            .field("note", &self.note)
            .field("extra", &self.extra)
            .field("by_name", &self.by_name)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> pooltool::error::Result<Self> {
        let f = Fields::new("Probe", v, fmt)?;
        Ok(Probe {
            id: f.req("id")?,
            t: f.req("t")?,
            s: f.opt("s", || 0)?,
            rvw: f.req("rvw")?,
            p1: f.req("p1")?,
            note: f.opt("note", || None)?,
            extra: f.opt("extra", Vec::new)?,
            by_name: f.opt("by_name", IndexMap::new)?,
        })
    }
}

fn probe() -> Probe {
    let mut by_name = IndexMap::new();
    by_name.insert("b".to_string(), 2);
    by_name.insert("a".to_string(), 1);
    Probe {
        id: "cue".into(),
        t: 0.25,
        s: 3,
        rvw: [
            [0.1, 0.2, 0.028575],
            [0.0, -0.0, 1e-5],
            [f64::NAN, f64::INFINITY, 3.0],
        ],
        p1: [1.0, 2.0, 3.0],
        note: Some("é".into()),
        extra: vec![1.0, 2.5],
        by_name,
    }
}

fn eq_bits(a: &Probe, b: &Probe) -> bool {
    a.id == b.id
        && a.t.to_bits() == b.t.to_bits()
        && a.s == b.s
        && a.rvw
            .iter()
            .flatten()
            .zip(b.rvw.iter().flatten())
            .all(|(x, y)| x.to_bits() == y.to_bits())
        && a.p1 == b.p1
        && a.note == b.note
        && a.extra == b.extra
        && a.by_name == b.by_name
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pooltool_rust_c03_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn convert_round_trips_in_every_format() {
    let p = probe();
    for ext in ["json", "msgpack"] {
        let path = tmp(&format!("probe.{ext}"));
        conversion().unstructure_to(&p, &path, None).unwrap();
        let back: Probe = conversion().structure_from(&path, None).unwrap();
        assert!(eq_bits(&back, &p), "{ext}: {back:?}");
    }
    // JSON text layout: arrays are lists, floats are reprs, NaN is bare.
    let text = std::fs::read_to_string(tmp("probe.json")).unwrap();
    assert!(text.contains("\"rvw\": [\n    [\n      0.1,"), "{text}");
    assert!(text.contains("NaN,\n      Infinity,"), "{text}");
    assert!(text.contains("-0.0,\n      1e-05"), "{text}");
    assert!(text.contains("\"note\": \"\\u00e9\""), "{text}");
    // msgpack keeps arrays as msgpack_numpy maps.
    let raw = std::fs::read(tmp("probe.msgpack")).unwrap();
    assert!(raw.windows(5).any(|w| w == [0xc4, 2, b'n', b'd', 0xc3]));
}

#[test]
fn convert_format_argument_and_extension_rules() {
    let p = probe();
    let path = tmp("probe.dat");
    conversion()
        .unstructure_to(&p, &path, Some("json"))
        .unwrap();
    let back: Probe = conversion().structure_from(&path, Some("json")).unwrap();
    assert!(eq_bits(&back, &p));

    let e = Convert
        .unstructure_to(&p, tmp("probe.txt"), None)
        .unwrap_err();
    assert_eq!(e.python_name(), "ValueError");
    assert_eq!(
        e.message(),
        "Converter object doesn't support extension: 'txt'"
    );
    let e = Convert.unstructure_to(&p, tmp("probe"), None).unwrap_err();
    assert_eq!(
        e.message(),
        "Converter object doesn't support extension: ''"
    );
    let e = Convert.unstructure_to(&p, tmp(".json"), None).unwrap_err();
    assert_eq!(
        e.message(),
        "Converter object doesn't support extension: ''"
    );
    let e = Convert
        .unstructure_to(&p, tmp("x.json"), Some("xml"))
        .unwrap_err();
    assert_eq!(e.python_name(), "ValueError");
    let e = Convert
        .structure_from::<Probe>(tmp("does_not_exist.json"), None)
        .unwrap_err();
    assert_eq!(e.python_name(), "AssertionError");
    assert_eq!(
        Convert._infer_ext("a/b.tar.msgpack").unwrap(),
        SerializeFormat::MSGPACK
    );
    assert_eq!(Convert._infer_ext("x.yaml").unwrap(), SerializeFormat::YAML);
}

#[test]
fn structure_errors_are_class_validation_errors() {
    let mut bad = probe().unstructure(SerializeFormat::JSON);
    let Value::Map(m) = &mut bad else { panic!() };
    m.insert("t".into(), Value::Str("abc".into()));
    let e = Probe::structure(&bad, SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "ClassValidationError");
    assert!(e.message().contains("Probe"), "{e}");

    let mut missing = probe().unstructure(SerializeFormat::JSON);
    let Value::Map(m) = &mut missing else {
        panic!()
    };
    m.shift_remove("id");
    let e = Probe::structure(&missing, SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "ClassValidationError");

    let mut ragged = probe().unstructure(SerializeFormat::JSON);
    let Value::Map(m) = &mut ragged else { panic!() };
    m.insert(
        "p1".into(),
        Value::List(vec![Value::Float(1.0), Value::Float(2.0)]),
    );
    assert!(Probe::structure(&ragged, SerializeFormat::JSON).is_err());

    let e = Probe::structure(&Value::List(vec![]), SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "ClassValidationError");

    // Defaults fill missing keys.
    let mut minimal = IndexMap::new();
    minimal.insert("id".to_string(), Value::Str("x".into()));
    minimal.insert("t".to_string(), Value::Int(2));
    minimal.insert(
        "rvw".to_string(),
        NdArray::from_rvw(&[[0.0; 3]; 3]).tolist(),
    );
    minimal.insert("p1".to_string(), NdArray::from_1d(&[0.0; 3]).tolist());
    let p = Probe::structure(&Value::Map(minimal), SerializeFormat::JSON).unwrap();
    assert_eq!((p.s, p.t, p.note, p.extra.len()), (0, 2.0, None, 0));
}

#[test]
fn cattrs_primitive_conversions() {
    let j = SerializeFormat::JSON;
    assert_eq!(f64::structure(&Value::Int(3), j).unwrap(), 3.0);
    assert_eq!(
        f64::structure(&Value::Str("1_0.5".into()), j).unwrap(),
        10.5
    );
    assert!(f64::structure(&Value::Str("x".into()), j).is_err());
    assert!(f64::structure(&Value::Null, j).is_err());
    assert_eq!(i64::structure(&Value::Float(2.9), j).unwrap(), 2);
    assert_eq!(i64::structure(&Value::Float(-2.9), j).unwrap(), -2);
    assert!(i64::structure(&Value::Float(f64::NAN), j).is_err());
    assert_eq!(i64::structure(&Value::Bool(true), j).unwrap(), 1);
    assert!(bool::structure(&Value::Str("false".into()), j).unwrap());
    assert!(!bool::structure(&Value::Int(0), j).unwrap());
    assert!(String::structure(&Value::Int(1), j).is_err());
    assert_eq!(Option::<i64>::structure(&Value::Null, j).unwrap(), None);
    assert_eq!(
        Vec::<i64>::structure(&Value::List(vec![Value::Int(1)]), j).unwrap(),
        vec![1]
    );
    // numpy hooks: JSON lists and msgpack arrays both structure to arrays.
    let a = NdArray::new(vec![2, 2], vec![1.0, 2.0, 3.0, 4.0]);
    assert_eq!(NdArray::structure(&a.tolist(), j).unwrap(), a);
    assert_eq!(
        NdArray::structure(&Value::Array(a.clone()), SerializeFormat::MSGPACK).unwrap(),
        a
    );
    assert_eq!(a.unstructure(j), a.tolist());
    assert_eq!(
        a.unstructure(SerializeFormat::MSGPACK),
        Value::Array(a.clone())
    );
    let ragged = Value::List(vec![
        Value::List(vec![Value::Int(1)]),
        Value::List(vec![Value::Int(1), Value::Int(2)]),
    ]);
    assert_eq!(
        NdArray::structure(&ragged, j).unwrap_err().python_name(),
        "ValueError"
    );
    assert_eq!(
        NdArray::structure(&Value::List(vec![]), j).unwrap(),
        NdArray::new(vec![0], vec![])
    );
}

#[test]
fn yaml_cannot_hold_arrays() {
    let a = Value::Array(NdArray::from_1d(&[1.0]));
    assert_eq!(yaml::dump(&a).unwrap_err().python_name(), "TypeError");
    assert_eq!(
        json::dumps(&Value::Bytes(vec![1]))
            .unwrap_err()
            .python_name(),
        "TypeError"
    );
    let path = tmp("arr.yaml");
    let e = pooltool::serialize::to_yaml(&a, &path).unwrap_err();
    assert!(matches!(e, Error::Type(_)));
}

#[test]
fn files_api_reports_missing_files_like_python() {
    let e = pooltool::serialize::from_json(tmp("nope.json")).unwrap_err();
    assert_eq!(e.python_name(), "OSError");
    assert!(
        e.message()
            .starts_with("[Errno 2] No such file or directory: '")
    );
}

// ---------------------------------------------------------------------------
// The YAML texts fixed by CONTRACT.md 4.4 and port/settings.md D.1
// ---------------------------------------------------------------------------

fn m(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn s(x: &str) -> Value {
    Value::Str(x.into())
}

/// The first ```yaml block after the line that starts with `heading`.
fn yaml_block(file: &str, heading: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(file);
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    let after = text
        .split_once(heading)
        .unwrap_or_else(|| panic!("{heading} not found in {file}"))
        .1;
    let body = after.split_once("```yaml\n").expect("yaml fence").1;
    let (block, _) = body.split_once("```").expect("closing fence");
    block.to_string()
}

#[test]
fn resolver_yaml_text_of_contract_4_4_is_written_byte_for_byte() {
    let friction = m(vec![
        ("a", Value::Float(0.009951)),
        ("b", Value::Float(0.108)),
        ("c", Value::Float(1.088)),
        ("model", s("alciatore")),
    ]);
    let tree = m(vec![
        (
            "ball_ball",
            m(vec![
                ("friction", friction),
                ("model", s("frictional_inelastic_2d")),
                ("dim", s("two")),
            ]),
        ),
        (
            "ball_linear_cushion",
            m(vec![
                ("omega_ratio", Value::Float(1.8)),
                ("model", s("stronge_compliant_2d")),
                ("dim", s("two")),
            ]),
        ),
        (
            "ball_circular_cushion",
            m(vec![
                ("omega_ratio", Value::Float(1.8)),
                ("model", s("stronge_compliant_2d")),
                ("dim", s("two")),
            ]),
        ),
        (
            "ball_pocket",
            m(vec![("model", s("canonical")), ("dim", s("both"))]),
        ),
        (
            "stick_ball",
            m(vec![
                ("english_throttle", Value::Float(1.0)),
                ("squirt_throttle", Value::Float(1.0)),
                ("model", s("instantaneous_point_2d")),
                ("dim", s("both")),
            ]),
        ),
        (
            "ball_table",
            m(vec![
                ("min_bounce_height", Value::Float(0.005)),
                ("model", s("frictional_inelastic")),
            ]),
        ),
        ("ball_off_table", m(vec![("model", s("freeze"))])),
        (
            "transition",
            m(vec![("model", s("canonical")), ("dim", s("both"))]),
        ),
        ("version", Value::Int(14)),
    ]);
    let want = yaml_block("CONTRACT.md", "### 4.4 Resolver YAML (exact text)");
    assert_eq!(yaml::dump(&tree).unwrap(), want);
    // And the fixture of the 2D default is the same text.
    let fixture = std::fs::read_to_string(fixture_path(
        "serialization/config/resolver_2d_default.yaml",
    ))
    .unwrap();
    assert_eq!(fixture, want);
    assert_eq!(yaml::safe_load(&want).unwrap(), tree);
}

#[test]
fn general_yaml_text_of_settings_md_d1_is_written_byte_for_byte() {
    let b = Value::Bool;
    let tree = m(vec![
        (
            "graphics",
            m(vec![
                ("room", b(true)),
                ("floor", b(true)),
                ("table", b(true)),
                ("shadows", b(false)),
                ("shader", b(true)),
                ("lights", b(true)),
                ("max_lights", Value::Int(13)),
                ("physical_based_rendering", b(false)),
                ("debug", b(false)),
                ("fps", Value::Int(45)),
                ("fps_inactive", Value::Int(5)),
                ("hud", b(true)),
                ("table_style", s("Tournament")),
                ("cloth", s("Blue")),
            ]),
        ),
        (
            "gameplay",
            m(vec![
                ("game_type", s("Nine Ball")),
                ("table_name", s("7 Ft Showood")),
                ("enforce_rules", b(false)),
                ("three_dimensional", b(false)),
                ("cue_collision", b(true)),
            ]),
        ),
        (
            "system",
            m(vec![
                ("show_frame_rate", b(true)),
                ("window_width", Value::Int(1400)),
                ("sync_video", b(false)),
                ("gl_check_errors", b(false)),
                ("gl_version_major", Value::Int(3)),
                ("gl_version_minor", Value::Int(2)),
            ]),
        ),
    ]);
    let want = yaml_block(
        "port/settings.md",
        "Default `general.yaml` of the Rust port",
    );
    assert_eq!(yaml::dump(&tree).unwrap(), want);
    assert_eq!(yaml::safe_load(&want).unwrap(), tree);

    // The other carom dropdown values (settings.md D.4) need no quotes.
    for value in [
        "Black ash, fluted legs",
        "Anthracite curved apron",
        "Black frame, V legs",
        "Green",
        "Grey",
        "Snooker",
        "Generic Snooker",
        "Billiard (work in progress)",
        "Sum to Three (work in progress)",
        "Eight Ball",
        "Three Cushion",
    ] {
        let text = yaml::dump(&m(vec![("k", s(value))])).unwrap();
        assert_eq!(text, format!("k: {value}\n"), "{value}");
        assert_eq!(yaml::safe_load(&text).unwrap().get("k"), Some(&s(value)));
    }
}

/// The Python file is the same without the two carom keys: reading ignores
/// nothing here (that is `Settings`' job), but both texts parse.
#[test]
fn python_general_yaml_parses_and_is_rewritten_identically() {
    let text =
        std::fs::read_to_string(fixture_path("serialization/config/general_default.yaml")).unwrap();
    let v = yaml::safe_load(&text).unwrap();
    assert_eq!(yaml::dump(&v).unwrap(), text);
    let g = v.get("graphics").unwrap().as_map().unwrap();
    assert_eq!(g.len(), 12);
}
