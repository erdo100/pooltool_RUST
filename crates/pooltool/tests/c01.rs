//! Tests of work package C01: `error`, `compat::python`, `utils`, `assets`, `constants`.
//!
//! Reference data: `fixtures/c01/*.json` (written by `oracle/gen_c01.py`) and
//! `fixtures/unit/registry/constants.json`. Upstream has no pytest files for these
//! modules; the unit tests of the quirks are at the end.

use pooltool::compat::python::{self, Counter, TextWrapper};
use pooltool::constants;
use pooltool::error::Error;
use pooltool::testkit::fixtures::{self, Case, Value};
use pooltool::utils::{self, Run, TableValue, TimeCode, TimeDelta, Timer};

fn table(name: &str) -> fixtures::Table {
    fixtures::load_table(&format!("c01/{name}.json"))
}

/// Bit equality, NaN equal to NaN (the sign of zero counts: `%` and `//` set it on purpose).
fn same_f64(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}

fn check_f64(got: f64, expected: &Value) -> Result<(), String> {
    let e = fixtures::f64_of(expected);
    if same_f64(got, e) {
        Ok(())
    } else {
        Err(format!(
            "got {got:e} ({:#x}), expected {e:e} ({:#x})",
            got.to_bits(),
            e.to_bits()
        ))
    }
}

fn check_str(got: &str, expected: &Value) -> Result<(), String> {
    let e = fixtures::str_of(expected);
    if got == e {
        Ok(())
    } else {
        Err(format!("got {got:?}, expected {e:?}"))
    }
}

fn check_i64(got: i64, expected: &Value) -> Result<(), String> {
    let e = fixtures::i64_of(expected);
    if got == e {
        Ok(())
    } else {
        Err(format!("got {got}, expected {e}"))
    }
}

fn x_of(case: &Case) -> f64 {
    fixtures::f64_of(&case.input["x"])
}

fn run_floats(name: &str, f: impl Fn(f64, f64) -> pooltool::error::Result<f64>) {
    let t = table(name);
    fixtures::run_table(&t, |c| {
        let (a, b) = (
            fixtures::f64_of(&c.input["a"]),
            fixtures::f64_of(&c.input["b"]),
        );
        fixtures::check_outcome(c, f(a, b), |v, out| check_f64(*v, out))
    });
}

// ---- constants ----------------------------------------------------------------------

#[test]
fn constants_match_the_registry() {
    let v = fixtures::load_json("unit/registry/constants.json");
    assert_eq!(
        constants::EPS.to_bits(),
        fixtures::f64_of(&v["EPS"]).to_bits()
    );
    assert_eq!(
        constants::MIN_DIST.to_bits(),
        fixtures::f64_of(&v["MIN_DIST"]).to_bits()
    );
    let states = v["states"].as_object().unwrap();
    assert_eq!(states.len(), constants::STATE_DICT.len());
    for ((s, name), (ks, kn)) in constants::STATE_DICT.iter().zip(states) {
        assert_eq!(s.to_string(), *ks);
        assert_eq!(*name, kn.as_str().unwrap());
        assert_eq!(constants::state_name(*s), Some(*name));
    }
    let set = |key: &str| -> Vec<i64> {
        v[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect()
    };
    assert_eq!(set("on_table"), constants::ON_TABLE);
    assert_eq!(set("nontranslating"), constants::NONTRANSLATING);
    assert_eq!(set("out_of_play"), constants::OUT_OF_PLAY);
    assert_eq!(set("energetic"), constants::ENERGETIC);
    for s in -1..8 {
        assert_eq!(constants::is_on_table(s), set("on_table").contains(&s));
        assert_eq!(
            constants::is_nontranslating(s),
            set("nontranslating").contains(&s)
        );
        assert_eq!(
            constants::is_out_of_play(s),
            set("out_of_play").contains(&s)
        );
        assert_eq!(constants::is_energetic(s), set("energetic").contains(&s));
    }
}

// ---- float repr and format ------------------------------------------------------------

#[test]
fn float_repr_matches_cpython() {
    let t = table("float_repr");
    fixtures::run_table(&t, |c| {
        check_str(&python::float_repr(x_of(c)), c.out.as_ref().unwrap())
    });
}

#[test]
fn float_repr_examples() {
    for (x, s) in [
        (1e16, "1e+16"),
        (1e15, "1000000000000000.0"),
        (1e-5, "1e-05"),
        (1e-4, "0.0001"),
        (-0.0, "-0.0"),
        (0.0, "0.0"),
        (f64::NAN, "nan"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
        (123456789012345680.0, "1.2345678901234568e+17"),
        (5e-324, "5e-324"),
        (1.7976931348623157e308, "1.7976931348623157e+308"),
        (0.1 + 0.2, "0.30000000000000004"),
        (100.0, "100.0"),
    ] {
        assert_eq!(python::float_repr(x), s);
        assert_eq!(python::float_str(x), s);
    }
}

#[test]
fn format_f_matches_cpython() {
    let t = table("format_f");
    fixtures::run_table(&t, |c| {
        let prec = fixtures::i64_of(&c.input["prec"]) as usize;
        check_str(&python::format_f(x_of(c), prec), c.out.as_ref().unwrap())
    });
}

// ---- % // divmod ----------------------------------------------------------------------

#[test]
fn float_mod_matches_cpython() {
    run_floats("float_mod", python::float_mod);
}

#[test]
fn float_floordiv_matches_cpython() {
    run_floats("float_floordiv", python::float_floordiv);
}

#[test]
fn float_divmod_matches_cpython() {
    let t = table("float_divmod");
    fixtures::run_table(&t, |c| {
        let (a, b) = (
            fixtures::f64_of(&c.input["a"]),
            fixtures::f64_of(&c.input["b"]),
        );
        fixtures::check_outcome(c, python::float_divmod(a, b), |(q, r), out| {
            check_f64(*q, &out[0]).and_then(|_| check_f64(*r, &out[1]))
        })
    });
}

fn run_ints(name: &str, f: impl Fn(i64, i64) -> pooltool::error::Result<i64>) {
    let t = table(name);
    fixtures::run_table(&t, |c| {
        let (a, b) = (
            fixtures::i64_of(&c.input["a"]),
            fixtures::i64_of(&c.input["b"]),
        );
        fixtures::check_outcome(c, f(a, b), |v, out| check_i64(*v, out))
    });
}

#[test]
fn int_floordiv_matches_cpython() {
    run_ints("int_floordiv", python::int_floordiv);
}

#[test]
fn int_mod_matches_cpython() {
    run_ints("int_mod", python::int_mod);
}

#[test]
fn int_divmod_matches_cpython() {
    let t = table("int_divmod");
    fixtures::run_table(&t, |c| {
        let (a, b) = (
            fixtures::i64_of(&c.input["a"]),
            fixtures::i64_of(&c.input["b"]),
        );
        fixtures::check_outcome(c, python::int_divmod(a, b), |(q, r), out| {
            check_i64(*q, &out[0]).and_then(|_| check_i64(*r, &out[1]))
        })
    });
}

// ---- round, int, floor, ceil ----------------------------------------------------------

fn run_to_int(name: &str, f: impl Fn(f64) -> pooltool::error::Result<i64>) {
    let t = table(name);
    fixtures::run_table(&t, |c| {
        fixtures::check_outcome(c, f(x_of(c)), |v, out| check_i64(*v, out))
    });
}

#[test]
fn round_matches_cpython() {
    run_to_int("round_int", python::round);
}

#[test]
fn int_of_float_matches_cpython() {
    run_to_int("int_trunc", python::int_from_float);
}

#[test]
fn floor_matches_cpython() {
    run_to_int("math_floor", python::math_floor);
}

#[test]
fn ceil_matches_cpython() {
    run_to_int("math_ceil", python::math_ceil);
}

#[test]
fn round_with_ndigits_matches_cpython() {
    let t = table("round_ndigits");
    fixtures::run_table(&t, |c| {
        let n = fixtures::i64_of(&c.input["ndigits"]);
        fixtures::check_outcome(c, python::round_ndigits(x_of(c), n), |v, out| {
            check_f64(*v, out)
        })
    });
}

// ---- Counter ----------------------------------------------------------------------------

fn counter_of(v: &Value) -> Counter {
    Counter::from_pairs(
        v.as_object()
            .unwrap()
            .iter()
            .map(|(k, n)| (k.clone(), n.as_i64().unwrap())),
    )
}

/// The counter equals the expected dict including key order and zero entries.
fn check_counter_exact(got: &Counter, expected: &Value) -> Result<(), String> {
    let want: Vec<(String, i64)> = expected
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, n)| (k.clone(), n.as_i64().unwrap()))
        .collect();
    let have: Vec<(String, i64)> = got.items().map(|(k, n)| (k.to_owned(), n)).collect();
    if have == want {
        Ok(())
    } else {
        Err(format!("got {have:?}, expected {want:?}"))
    }
}

fn run_counter_binary(name: &str, f: impl Fn(&Counter, &Counter) -> Counter) {
    let t = table(name);
    fixtures::run_table(&t, |c| {
        let (a, b) = (counter_of(&c.input["a"]), counter_of(&c.input["b"]));
        check_counter_exact(&f(&a, &b), c.out.as_ref().unwrap())
    });
}

#[test]
fn counter_add_matches_cpython() {
    run_counter_binary("counter_add", |a, b| a.add(b));
    run_counter_binary("counter_add", |a, b| a + b);
}

#[test]
fn counter_sub_matches_cpython() {
    run_counter_binary("counter_sub", |a, b| a.sub(b));
    run_counter_binary("counter_sub", |a, b| a - b);
}

#[test]
fn counter_update_and_subtract_match_cpython() {
    run_counter_binary("counter_update", |a, b| {
        let mut r = a.clone();
        r.update(b);
        r
    });
    run_counter_binary("counter_subtract", |a, b| {
        let mut r = a.clone();
        r.subtract(b);
        r
    });
}

#[test]
fn counter_unary_matches_cpython() {
    for (name, neg) in [("counter_pos", false), ("counter_neg", true)] {
        let t = table(name);
        fixtures::run_table(&t, |c| {
            let a = counter_of(&c.input["a"]);
            let got = if neg { a.neg() } else { a.pos() };
            check_counter_exact(&got, c.out.as_ref().unwrap())
        });
    }
}

#[test]
fn counter_eq_matches_cpython() {
    let t = table("counter_eq");
    fixtures::run_table(&t, |c| {
        let got = counter_of(&c.input["a"]) == counter_of(&c.input["b"]);
        let want = c.out.as_ref().unwrap().as_bool().unwrap();
        if got == want {
            Ok(())
        } else {
            Err(format!("got {got}, expected {want}"))
        }
    });
}

#[test]
fn counter_total_matches_cpython() {
    let t = table("counter_total");
    fixtures::run_table(&t, |c| {
        check_i64(counter_of(&c.input["a"]).total(), c.out.as_ref().unwrap())
    });
}

#[test]
fn counter_increment_matches_cpython() {
    let t = table("counter_increment");
    fixtures::run_table(&t, |c| {
        let mut cnt = counter_of(&c.input["initial"]);
        for op in c.input["ops"].as_array().unwrap() {
            cnt.add_count(op[0].as_str().unwrap(), op[1].as_i64().unwrap());
        }
        let probe = c.input["probe"].as_str().unwrap();
        let out = c.out.as_ref().unwrap();
        check_counter_exact(&cnt, &out["counter"])?;
        check_i64(cnt[probe], &out["probe"])?;
        check_i64(cnt.get(probe), &out["probe"])?;
        check_i64(cnt.len() as i64, &out["len"])
    });
}

#[test]
fn counter_from_elements_matches_cpython() {
    let t = table("counter_from_elements");
    fixtures::run_table(&t, |c| {
        let els: Vec<&str> = c.input["elements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e.as_str().unwrap())
            .collect();
        check_counter_exact(&Counter::from_elements(els), c.out.as_ref().unwrap())
    });
}

#[test]
fn counter_quirks() {
    // Q-N1: `+` drops non-positive counts; `c[k] += n` keeps a zero; a read does not insert.
    let mut a = Counter::new();
    a.add_count("x", 1);
    a.add_count("x", -1);
    assert!(a.contains_key("x") && a.len() == 1);
    assert_eq!(a["missing"], 0);
    assert!(!a.contains_key("missing"));
    assert!(a.add(&Counter::new()).is_empty());
    assert!(a == Counter::new());
    let b = Counter::from_pairs([("p", 3), ("q", 1)]);
    let sum = &b + &Counter::from_pairs([("p", -3), ("r", 2)]);
    assert_eq!(sum.items().collect::<Vec<_>>(), [("q", 1), ("r", 2)]);
}

// ---- textwrap ---------------------------------------------------------------------------

fn wrapper_of(case: &Case) -> TextWrapper {
    let mut w = TextWrapper::with_width(fixtures::i64_of(&case.input["width"]));
    for (k, v) in case.input["options"].as_object().unwrap() {
        match k.as_str() {
            "initial_indent" => w.initial_indent = v.as_str().unwrap().to_owned(),
            "subsequent_indent" => w.subsequent_indent = v.as_str().unwrap().to_owned(),
            "expand_tabs" => w.expand_tabs = v.as_bool().unwrap(),
            "replace_whitespace" => w.replace_whitespace = v.as_bool().unwrap(),
            "fix_sentence_endings" => w.fix_sentence_endings = v.as_bool().unwrap(),
            "break_long_words" => w.break_long_words = v.as_bool().unwrap(),
            "drop_whitespace" => w.drop_whitespace = v.as_bool().unwrap(),
            "break_on_hyphens" => w.break_on_hyphens = v.as_bool().unwrap(),
            "tabsize" => w.tabsize = v.as_i64().unwrap(),
            "max_lines" => w.max_lines = Some(v.as_i64().unwrap()),
            "placeholder" => w.placeholder = v.as_str().unwrap().to_owned(),
            other => panic!("unknown option {other}"),
        }
    }
    w
}

#[test]
fn textwrap_wrap_matches_cpython() {
    let t = table("textwrap_wrap");
    let mut loops = 0;
    fixtures::run_table(&t, |c| {
        let got = wrapper_of(c).wrap(c.input["text"].as_str().unwrap());
        if c.error.as_deref() == Some("InfiniteLoop") {
            // CPython never returns; the port reports a RuntimeError.
            loops += 1;
            return match got {
                Err(Error::Runtime(_)) => Ok(()),
                other => Err(format!("expected the no-progress error, got {other:?}")),
            };
        }
        fixtures::check_outcome(c, got, |lines, out| {
            let want: Vec<&str> = out
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l.as_str().unwrap())
                .collect();
            if lines.iter().map(String::as_str).collect::<Vec<_>>() == want {
                Ok(())
            } else {
                Err(format!("got {lines:?}, expected {want:?}"))
            }
        })
    });
    assert_eq!(loops, 1);
}

#[test]
fn textwrap_fill_80_matches_cpython() {
    let t = table("textwrap_fill_80");
    fixtures::run_table(&t, |c| {
        let got = python::textwrap_fill(c.input["text"].as_str().unwrap(), 80);
        fixtures::check_outcome(c, got, |s, out| check_str(s, out))
    });
}

#[test]
fn textwrap_examples() {
    assert_eq!(
        python::textwrap_wrap("Look, goof-ball -- use the -b option!", 20).unwrap(),
        ["Look, goof-ball --", "use the -b option!"]
    );
    assert_eq!(python::textwrap_fill("", 80).unwrap(), "");
    assert_eq!(
        python::textwrap_wrap("x", 0).unwrap_err().python_name(),
        "ValueError"
    );
    assert_eq!(
        python::textwrap_wrap("x", -3).unwrap_err().message(),
        "invalid width -3 (must be > 0)"
    );
}

// ---- error ------------------------------------------------------------------------------

fn error_of(cls: &str, message: &str) -> Error {
    let m = message.to_owned();
    match cls {
        "PoolToolError" => Error::PoolTool(m),
        "ConfigError" => Error::Config(m),
        "StrokeError" => Error::Stroke(m),
        "SimulateError" => Error::Simulate(m),
        other => panic!("unknown class {other}"),
    }
}

#[test]
fn error_str_matches_cpython() {
    let t = table("error_str");
    fixtures::run_table(&t, |c| {
        let e = error_of(
            c.input["cls"].as_str().unwrap(),
            c.input["message"].as_str().unwrap(),
        );
        check_str(
            &e.pooltool_str_with(c.input["tty"].as_bool().unwrap()),
            c.out.as_ref().unwrap(),
        )
    });
}

#[test]
fn error_worked_example_of_the_inventory() {
    let v = fixtures::load_json("c01/misc.json");
    let ex = &v["config_error_example"];
    let e = Error::Config(ex["message"].as_str().unwrap().to_owned());
    // Under `cargo test` standard output is captured, not a terminal.
    assert_eq!(e.pooltool_str_with(false), ex["str"].as_str().unwrap());
    for (cls, ty) in v["error_types"].as_object().unwrap() {
        assert_eq!(error_of(cls, "m").error_type(), ty.as_str());
    }
}

#[test]
fn builtin_errors_print_their_message() {
    let e = Error::Value("'c' is not a valid Probe".into());
    assert_eq!(e.to_string(), "'c' is not a valid Probe");
    assert_eq!(e.pooltool_str_with(true), "'c' is not a valid Probe");
}

#[test]
fn ptmath_errors_convert_to_the_python_classes() {
    use pooltool::ptmath::error::*;
    assert_eq!(
        Error::from(ZeroDivisionError).python_name(),
        "ZeroDivisionError"
    );
    assert_eq!(Error::from(ParallelLinesError).python_name(), "ValueError");
    assert_eq!(Error::from(NoSignChangeError).python_name(), "ValueError");
    let e: Error = NotAQuarticError.into();
    assert_eq!(e.python_name(), "ValueError");
    assert!(e.message().starts_with("Leading coefficient a is zero"));
}

#[test]
fn error_variants_name_their_python_class() {
    let e = Error::Overflow("x".into());
    assert_eq!(e.python_name(), "OverflowError");
    assert_eq!(e.error_type(), None);
    let io: Error = std::io::Error::other("boom").into();
    assert_eq!(io.python_name(), "OSError");
}

// ---- utils ------------------------------------------------------------------------------

#[test]
fn human_readable_file_size_matches_cpython() {
    let t = table("human_readable_file_size");
    fixtures::run_table(&t, |c| {
        let n = fixtures::f64_of(&c.input["nbytes"]);
        // Python ints beyond 2**53 convert with correct rounding in `/`; the table keeps them as floats here.
        check_str(&utils::human_readable_file_size(n), c.out.as_ref().unwrap())
    });
    let v = fixtures::load_json("c01/misc.json");
    for (k, want) in v["human_readable"].as_object().unwrap() {
        assert_eq!(
            utils::human_readable_file_size(k.parse::<f64>().unwrap()),
            want.as_str().unwrap()
        );
    }
}

#[test]
fn timedelta_matches_cpython() {
    let micros = table("timedelta_micros");
    fixtures::run_table(&micros, |c| {
        let td = TimeDelta::from_seconds(fixtures::f64_of(&c.input["seconds"]));
        check_i64(td.microseconds, c.out.as_ref().unwrap())
    });
    let strs = table("timedelta_str");
    fixtures::run_table(&strs, |c| {
        let td = TimeDelta::from_seconds(fixtures::f64_of(&c.input["seconds"]));
        check_str(&td.to_string(), c.out.as_ref().unwrap())
    });
    let fmt = table("timer_format_time");
    fixtures::run_table(&fmt, |c| {
        let td = TimeDelta::from_seconds(fixtures::f64_of(&c.input["seconds"]));
        check_str(&Timer::format_time(td), c.out.as_ref().unwrap())
    });
}

#[test]
fn timer_measures_between_timestamps() {
    let t = Timer::new();
    let later = t.timer_start + std::time::Duration::from_secs(3725);
    assert_eq!(
        Timer::format_time(t.timedelta_to_checkpoint(later)),
        "01:02:05"
    );
    let earlier = t.timer_start - std::time::Duration::from_secs(5);
    assert_eq!(t.timedelta_to_checkpoint(earlier).microseconds, -5_000_000);
    assert_eq!(t.time_elapsed().len(), 8);
}

#[test]
fn timecode_message_matches_cpython() {
    let t = table("timecode_message");
    fixtures::run_table(&t, |c| {
        let msg = c.input["message"].as_str();
        let tc = TimeCode::new(true, msg);
        let td = TimeDelta::from_seconds(fixtures::f64_of(&c.input["seconds"]));
        let line = format!("{}\n", tc.report(td, c.input["error"].as_bool().unwrap()));
        check_str(&line, c.out.as_ref().unwrap())
    });
}

#[test]
fn timecode_keeps_the_time() {
    let mut tc = TimeCode::new(true, None);
    assert!(tc.time.is_none());
    tc.exit(false);
    assert!(tc.time.is_some());
    assert_eq!(tc.message, "Code finished after");
}

#[test]
fn run_info_matches_rich() {
    let t = table("run_info");
    fixtures::run_table(&t, |c| {
        let run = Run {
            width: fixtures::i64_of(&c.input["width"]) as usize,
            color: false,
        };
        let got = run.info_text(
            c.input["message"].as_str().unwrap(),
            c.input["style"].as_str().unwrap(),
        );
        check_str(&got, c.out.as_ref().unwrap())
    });
}

#[test]
fn run_table_matches_rich() {
    let t = table("run_table");
    fixtures::run_table(&t, |c| {
        let data: Vec<(String, TableValue)> = c.input["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let v = &row[1];
                let value = match v {
                    Value::Bool(b) => TableValue::Bool(*b),
                    Value::String(s) => TableValue::Str(s.clone()),
                    Value::Number(n) if n.is_i64() => TableValue::Int(n.as_i64().unwrap()),
                    other => TableValue::Float(fixtures::f64_of(other)),
                };
                (row[0].as_str().unwrap().to_owned(), value)
            })
            .collect();
        let run = Run {
            width: 120,
            color: false,
        };
        let got = run.table_text(
            &data,
            c.input["title"].as_str().unwrap(),
            c.input["border_style"].as_str().unwrap(),
        );
        check_str(&got, c.out.as_ref().unwrap())
    });
}

#[test]
fn memory_usage_is_positive() {
    assert!(utils::get_total_memory_usage() > 0);
}

// ---- assets -----------------------------------------------------------------------------

#[test]
fn asset_directories_exist() {
    use pooltool::assets;
    assert!(assets::model_dir().join("balls").is_dir());
    assert!(assets::logo_dir().join("logo.png").is_file());
    assert!(assets::font_dir().join("LABTSECS.ttf").is_file());
    assert!(assets::camera_states_dir().join("rack.json").is_file());
}
