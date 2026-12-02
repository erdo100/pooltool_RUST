//! Work package C06: Stronge compliant collision math.
//!
//! * the fixture tables `fixtures/unit/resolve/stronge__*.json` (every public
//!   function of `stronge_compliant.py`, 160 cases each): class `Unit` for the
//!   closed-form functions, class `Iter` for the three paths through
//!   `scipy.optimize.toms748` (`slip_time_for_initial_stick`,
//!   `slip_time_for_stick`, `resolve_collinear_...`), CONTRACT.md 5.6;
//! * `fixtures/c06/edge_cases.json`: the failure paths and quirks, recorded
//!   from the real Python (`oracle/gen_c06.py`);
//! * upstream has no pytest file for this module (the cushion tests of C15
//!   reach it through the models).

#![allow(non_snake_case)]

use pooltool::error::{Error, Result};
use pooltool::physics::resolve::stronge_compliant::*;
use pooltool::testkit::fixtures::{
    Case, Value, check_outcome, f64_of, f64s, load_table, run_table,
};
use pooltool::testkit::tol::Tol;

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn g(i: &Value, key: &str) -> f64 {
    f64_of(&i[key])
}

fn og(i: &Value, key: &str) -> Option<f64> {
    i.get(key).filter(|v| !v.is_null()).map(f64_of)
}

fn check_scalar(actual: f64, out: &Value, tol: Tol) -> std::result::Result<(), String> {
    check_f64(actual, f64_of(out), tol)
}

fn check_f64(actual: f64, expected: f64, tol: Tol) -> std::result::Result<(), String> {
    if tol.accepts(actual, expected) {
        Ok(())
    } else {
        Err(format!(
            "got {actual:e} ({:#018x}), expected {expected:e} ({:#018x})",
            actual.to_bits(),
            expected.to_bits()
        ))
    }
}

fn scalar_table(rel: &str, tol: Tol, call: impl Fn(&Value) -> Result<f64>) {
    let t = load_table(rel);
    run_table(&t, |case: &Case| {
        check_outcome(case, call(&case.input), |v, out| check_scalar(*v, out, tol))
    });
}

fn bool_table(rel: &str, call: impl Fn(&Value) -> Result<bool>) {
    let t = load_table(rel);
    run_table(&t, |case: &Case| {
        check_outcome(case, call(&case.input), |v, out| {
            if Some(*v) == out.as_bool() {
                Ok(())
            } else {
                Err(format!("got {v}, expected {out}"))
            }
        })
    });
}

// ---------------------------------------------------------------------------
// fixture tables: closed-form functions, one test per fixture file
// ---------------------------------------------------------------------------

#[test]
fn fixture_c() {
    scalar_table("unit/resolve/stronge__C.json", Tol::Unit, |i| {
        c(g(i, "time"), g(i, "t_c"), g(i, "omega_n"), g(i, "e_n"))
    });
}

#[test]
fn fixture_c_compression() {
    scalar_table("unit/resolve/stronge__C_compression.json", Tol::Unit, |i| {
        Ok(c_compression(g(i, "time"), g(i, "omega_n")))
    });
}

#[test]
fn fixture_c_restitution() {
    scalar_table("unit/resolve/stronge__C_restitution.json", Tol::Unit, |i| {
        c_restitution(g(i, "time"), g(i, "omega_n"), g(i, "e_n"))
    });
}

#[test]
fn fixture_collision_duration() {
    scalar_table(
        "unit/resolve/stronge__collision_duration.json",
        Tol::Unit,
        |i| Ok(collision_duration(g(i, "t_c"), g(i, "e_n"))),
    );
}

#[test]
fn fixture_compression_duration() {
    scalar_table(
        "unit/resolve/stronge__compression_duration.json",
        Tol::Unit,
        |i| compression_duration(g(i, "omega_n")),
    );
}

#[test]
fn fixture_f_per_m_n() {
    scalar_table("unit/resolve/stronge__f_per_m_n.json", Tol::Unit, |i| {
        f_per_m_n(
            g(i, "time"),
            g(i, "compression_duration"),
            g(i, "v_n_0"),
            g(i, "beta_n"),
            g(i, "omega_n"),
            g(i, "e_n"),
        )
    });
}

#[test]
fn fixture_f_per_m_n_compression() {
    scalar_table(
        "unit/resolve/stronge__f_per_m_n_compression.json",
        Tol::Unit,
        |i| f_per_m_n_compression(g(i, "time"), g(i, "v_n_0"), g(i, "beta_n"), g(i, "omega_n")),
    );
}

#[test]
fn fixture_f_per_m_n_restitution() {
    scalar_table(
        "unit/resolve/stronge__f_per_m_n_restitution.json",
        Tol::Unit,
        |i| {
            f_per_m_n_restitution(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "beta_n"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_f_per_m_t_intermediate_angle_of_incidence() {
    scalar_table(
        "unit/resolve/stronge__f_per_m_t_intermediate_angle_of_incidence.json",
        Tol::Unit,
        |i| {
            f_per_m_t_intermediate_angle_of_incidence(
                g(i, "time"),
                g(i, "compression_duration"),
                g(i, "v_n_0"),
                g(i, "beta_t"),
                g(i, "beta_n"),
                g(i, "omega_t"),
                g(i, "omega_n"),
                g(i, "mu"),
                g(i, "e_n"),
                g(i, "v_t_stick"),
                g(i, "u_t_stick"),
                g(i, "time_stick"),
                g(i, "time_slip"),
            )
        },
    );
}

#[test]
fn fixture_f_per_m_t_slip() {
    scalar_table(
        "unit/resolve/stronge__f_per_m_t_slip.json",
        Tol::Unit,
        |i| {
            f_per_m_t_slip(
                g(i, "time"),
                g(i, "compression_duration"),
                g(i, "v_n_0"),
                g(i, "beta_n"),
                g(i, "omega_n"),
                g(i, "mu"),
                g(i, "e_n"),
                g(i, "s"),
            )
        },
    );
}

#[test]
fn fixture_f_per_m_t_stick() {
    scalar_table(
        "unit/resolve/stronge__f_per_m_t_stick.json",
        Tol::Unit,
        |i| {
            f_per_m_t_stick(
                g(i, "time"),
                g(i, "beta_t"),
                g(i, "omega_t"),
                g(i, "v_t_stick"),
                g(i, "u_t_stick"),
                g(i, "time_stick"),
            )
        },
    );
}

#[test]
fn fixture_frequency_n() {
    scalar_table("unit/resolve/stronge__frequency_n.json", Tol::Unit, |i| {
        frequency_n(g(i, "beta_n"), g(i, "k_n"), g(i, "m"))
    });
}

#[test]
fn fixture_frequency_t() {
    scalar_table("unit/resolve/stronge__frequency_t.json", Tol::Unit, |i| {
        frequency_t(
            g(i, "omega_n"),
            g(i, "beta_t_by_beta_n"),
            g(i, "eta_squared"),
        )
    });
}

#[test]
fn fixture_nd_c() {
    scalar_table("unit/resolve/stronge__nd_C.json", Tol::Unit, |i| {
        nd_c(g(i, "tau"), g(i, "e_n"))
    });
}

#[test]
fn fixture_nd_c_compression() {
    scalar_table(
        "unit/resolve/stronge__nd_C_compression.json",
        Tol::Unit,
        |i| Ok(nd_c_compression(g(i, "tau"))),
    );
}

#[test]
fn fixture_nd_c_restitution() {
    scalar_table(
        "unit/resolve/stronge__nd_C_restitution.json",
        Tol::Unit,
        |i| nd_c_restitution(g(i, "tau"), g(i, "e_n")),
    );
}

#[test]
fn fixture_nd_s() {
    scalar_table("unit/resolve/stronge__nd_S.json", Tol::Unit, |i| {
        nd_s(g(i, "tau"), g(i, "e_n"))
    });
}

#[test]
fn fixture_nd_s_compression() {
    scalar_table(
        "unit/resolve/stronge__nd_S_compression.json",
        Tol::Unit,
        |i| Ok(nd_s_compression(g(i, "tau"))),
    );
}

#[test]
fn fixture_nd_s_restitution() {
    scalar_table(
        "unit/resolve/stronge__nd_S_restitution.json",
        Tol::Unit,
        |i| nd_s_restitution(g(i, "tau"), g(i, "e_n")),
    );
}

#[test]
fn fixture_nondimensional_stick_time_for_initial_slip() {
    scalar_table(
        "unit/resolve/stronge__nondimensional_stick_time_for_initial_slip.json",
        Tol::Unit,
        |i| {
            nondimensional_stick_time_for_initial_slip(
                g(i, "v_t_0_by_v_n_0"),
                g(i, "beta_t_by_beta_n"),
                g(i, "mu"),
                g(i, "e_n"),
                g(i, "eta_squared"),
            )
        },
    );
}

#[test]
fn fixture_normal_tangent_stiffness_ratio() {
    scalar_table(
        "unit/resolve/stronge__normal_tangent_stiffness_ratio.json",
        Tol::Unit,
        |i| normal_tangent_stiffness_ratio(g(i, "poisson_ratio")),
    );
}

#[test]
fn fixture_omega_ratio_from_poisson_ratio() {
    scalar_table(
        "unit/resolve/stronge__omega_ratio_from_poisson_ratio.json",
        Tol::Unit,
        |i| omega_ratio_from_poisson_ratio(g(i, "poisson_ratio"), g(i, "beta_t"), g(i, "beta_n")),
    );
}

#[test]
fn fixture_p_per_m_n() {
    scalar_table("unit/resolve/stronge__p_per_m_n.json", Tol::Unit, |i| {
        p_per_m_n(
            g(i, "time"),
            g(i, "t_c"),
            g(i, "v_n_0"),
            g(i, "beta_n"),
            g(i, "omega_n"),
            g(i, "e_n"),
        )
    });
}

#[test]
fn fixture_p_per_m_n_compression() {
    scalar_table(
        "unit/resolve/stronge__p_per_m_n_compression.json",
        Tol::Unit,
        |i| p_per_m_n_compression(g(i, "time"), g(i, "v_n_0"), g(i, "beta_n"), g(i, "omega_n")),
    );
}

#[test]
fn fixture_p_per_m_n_restitution() {
    scalar_table(
        "unit/resolve/stronge__p_per_m_n_restitution.json",
        Tol::Unit,
        |i| {
            p_per_m_n_restitution(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "beta_n"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_phase_angle_compression() {
    scalar_table(
        "unit/resolve/stronge__phase_angle_compression.json",
        Tol::Unit,
        |i| Ok(phase_angle_compression(g(i, "time"), g(i, "omega_n"))),
    );
}

#[test]
fn fixture_phase_angle_restitution() {
    scalar_table(
        "unit/resolve/stronge__phase_angle_restitution.json",
        Tol::Unit,
        |i| phase_angle_restitution(g(i, "time"), g(i, "omega_n"), g(i, "e_n")),
    );
}

#[test]
fn fixture_poisson_ratio_from_omega_ratio() {
    scalar_table(
        "unit/resolve/stronge__poisson_ratio_from_omega_ratio.json",
        Tol::Unit,
        |i| poisson_ratio_from_omega_ratio(g(i, "omega_ratio"), g(i, "beta_t"), g(i, "beta_n")),
    );
}

#[test]
fn fixture_stick_time_for_initial_slip() {
    scalar_table(
        "unit/resolve/stronge__stick_time_for_initial_slip.json",
        Tol::Unit,
        |i| {
            stick_time_for_initial_slip(
                g(i, "v_t_0_by_v_n_0"),
                g(i, "beta_t_by_beta_n"),
                g(i, "mu"),
                g(i, "e_n"),
                g(i, "eta_squared"),
                g(i, "t_c"),
            )
        },
    );
}

#[test]
fn fixture_t_c_shift() {
    scalar_table("unit/resolve/stronge__t_c_shift.json", Tol::Unit, |i| {
        t_c_shift(g(i, "e_n"))
    });
}

#[test]
fn fixture_u_t_dot_initial_slip() {
    scalar_table(
        "unit/resolve/stronge__u_t_dot_initial_slip.json",
        Tol::Unit,
        |i| {
            u_t_dot_initial_slip(
                g(i, "time"),
                g(i, "t_c"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "eta_squared"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_u_t_dot_initial_slip_compression() {
    scalar_table(
        "unit/resolve/stronge__u_t_dot_initial_slip_compression.json",
        Tol::Unit,
        |i| {
            Ok(u_t_dot_initial_slip_compression(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "eta_squared"),
                g(i, "omega_n"),
            ))
        },
    );
}

#[test]
fn fixture_u_t_dot_initial_slip_restitution() {
    scalar_table(
        "unit/resolve/stronge__u_t_dot_initial_slip_restitution.json",
        Tol::Unit,
        |i| {
            u_t_dot_initial_slip_restitution(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "eta_squared"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_u_t_initial_slip() {
    scalar_table(
        "unit/resolve/stronge__u_t_initial_slip.json",
        Tol::Unit,
        |i| {
            u_t_initial_slip(
                g(i, "time"),
                g(i, "t_c"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "eta_squared"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_u_t_initial_slip_compression() {
    scalar_table(
        "unit/resolve/stronge__u_t_initial_slip_compression.json",
        Tol::Unit,
        |i| {
            u_t_initial_slip_compression(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "eta_squared"),
                g(i, "omega_n"),
            )
        },
    );
}

#[test]
fn fixture_u_t_initial_slip_restitution() {
    scalar_table(
        "unit/resolve/stronge__u_t_initial_slip_restitution.json",
        Tol::Unit,
        |i| {
            u_t_initial_slip_restitution(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "eta_squared"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_v_n() {
    scalar_table("unit/resolve/stronge__v_n.json", Tol::Unit, |i| {
        v_n(
            g(i, "time"),
            g(i, "compression_duration"),
            g(i, "v_n_0"),
            g(i, "omega_n"),
            g(i, "e_n"),
        )
    });
}

#[test]
fn fixture_v_n_compression() {
    scalar_table(
        "unit/resolve/stronge__v_n_compression.json",
        Tol::Unit,
        |i| {
            Ok(v_n_compression(
                g(i, "time"),
                g(i, "v_n_0"),
                g(i, "omega_n"),
            ))
        },
    );
}

#[test]
fn fixture_v_n_restitution() {
    scalar_table(
        "unit/resolve/stronge__v_n_restitution.json",
        Tol::Unit,
        |i| v_n_restitution(g(i, "time"), g(i, "v_n_0"), g(i, "omega_n"), g(i, "e_n")),
    );
}

#[test]
fn fixture_v_t_initial_slip() {
    scalar_table(
        "unit/resolve/stronge__v_t_initial_slip.json",
        Tol::Unit,
        |i| {
            v_t_initial_slip(
                g(i, "time"),
                g(i, "t_c"),
                g(i, "v_t_0"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "beta_t_by_beta_n"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

#[test]
fn fixture_v_t_initial_slip_compression() {
    scalar_table(
        "unit/resolve/stronge__v_t_initial_slip_compression.json",
        Tol::Unit,
        |i| {
            Ok(v_t_initial_slip_compression(
                g(i, "time"),
                g(i, "v_t_0"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "beta_t_by_beta_n"),
                g(i, "omega_n"),
            ))
        },
    );
}

#[test]
fn fixture_v_t_initial_slip_restitution() {
    scalar_table(
        "unit/resolve/stronge__v_t_initial_slip_restitution.json",
        Tol::Unit,
        |i| {
            v_t_initial_slip_restitution(
                g(i, "time"),
                g(i, "v_t_0"),
                g(i, "v_n_0"),
                g(i, "mu"),
                g(i, "beta_t_by_beta_n"),
                g(i, "omega_n"),
                g(i, "e_n"),
            )
        },
    );
}

// ---------------------------------------------------------------------------
// fixture tables: the rest
// ---------------------------------------------------------------------------

#[test]
fn fixture_is_gross_slip() {
    bool_table("unit/resolve/stronge__is_gross_slip.json", |i| {
        is_gross_slip(
            g(i, "v_t_0_by_v_n_0"),
            g(i, "mu"),
            g(i, "e_n"),
            g(i, "eta_squared"),
            g(i, "beta_t_by_beta_n"),
        )
    });
}

#[test]
fn fixture_is_initial_stick() {
    bool_table("unit/resolve/stronge__is_initial_stick.json", |i| {
        Ok(is_initial_stick(
            g(i, "v_t_0_by_v_n_0"),
            g(i, "mu"),
            g(i, "eta_squared"),
        ))
    });
}

#[test]
fn fixture_u_t_stick() {
    scalar_table("unit/resolve/stronge__u_t_stick.json", Tol::Unit, |i| {
        u_t_stick(
            g(i, "time"),
            g(i, "omega_t"),
            g(i, "v_t_stick_0"),
            og(i, "u_t_stick_0"),
            og(i, "time_stick"),
        )
    });
}

#[test]
fn fixture_v_t_stick() {
    scalar_table("unit/resolve/stronge__v_t_stick.json", Tol::Unit, |i| {
        Ok(v_t_stick(
            g(i, "time"),
            g(i, "omega_t"),
            g(i, "v_t_stick_0"),
            og(i, "u_t_stick_0"),
            og(i, "time_stick"),
        ))
    });
}

#[test]
fn fixture_slip_time_for_initial_stick() {
    scalar_table(
        "unit/resolve/stronge__slip_time_for_initial_stick.json",
        Tol::Iter,
        |i| {
            slip_time_for_initial_stick(
                g(i, "v_t_0_by_v_n_0"),
                g(i, "omega_t"),
                g(i, "omega_n"),
                g(i, "mu"),
                g(i, "e_n"),
                g(i, "eta_squared"),
                g(i, "t_c"),
                g(i, "t_f"),
            )
        },
    );
}

#[test]
fn fixture_slip_time_for_stick() {
    scalar_table(
        "unit/resolve/stronge__slip_time_for_stick.json",
        Tol::Iter,
        |i| {
            slip_time_for_stick(
                g(i, "v_t_0"),
                g(i, "v_n_0"),
                g(i, "beta_t_by_beta_n"),
                g(i, "omega_t"),
                g(i, "omega_n"),
                g(i, "mu"),
                g(i, "e_n"),
                g(i, "eta_squared"),
                g(i, "t_c"),
                g(i, "t_f"),
                og(i, "t_stick"),
                og(i, "u_t_stick"),
                og(i, "v_t_stick"),
            )
        },
    );
}

#[test]
fn fixture_resolve_collinear_compliant_frictional_inelastic_collision() {
    let t = load_table(
        "unit/resolve/stronge__resolve_collinear_compliant_frictional_inelastic_collision.json",
    );
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let r = resolve_collinear_compliant_frictional_inelastic_collision(
            g(i, "v_t_0"),
            g(i, "v_n_0"),
            g(i, "m"),
            g(i, "beta_t"),
            g(i, "beta_n"),
            g(i, "mu"),
            g(i, "e_n"),
            g(i, "k_n"),
            g(i, "eta_squared"),
        );
        check_outcome(case, r, |v, out| {
            let expected = f64s(out);
            check_f64(v.0, expected[0], Tol::Iter).map_err(|e| format!("v_t_f: {e}"))?;
            check_f64(v.1, expected[1], Tol::Iter).map_err(|e| format!("v_n_f: {e}"))
        })
    });
}

/// A missing or extra fixture is a failing test: the directory holds exactly
/// the tables the tests above read.
#[test]
fn every_stronge_table_is_tested() {
    const TESTED: &[&str] = &[
        "C",
        "C_compression",
        "C_restitution",
        "collision_duration",
        "compression_duration",
        "f_per_m_n",
        "f_per_m_n_compression",
        "f_per_m_n_restitution",
        "f_per_m_t_intermediate_angle_of_incidence",
        "f_per_m_t_slip",
        "f_per_m_t_stick",
        "frequency_n",
        "frequency_t",
        "is_gross_slip",
        "is_initial_stick",
        "nd_C",
        "nd_C_compression",
        "nd_C_restitution",
        "nd_S",
        "nd_S_compression",
        "nd_S_restitution",
        "nondimensional_stick_time_for_initial_slip",
        "normal_tangent_stiffness_ratio",
        "omega_ratio_from_poisson_ratio",
        "p_per_m_n",
        "p_per_m_n_compression",
        "p_per_m_n_restitution",
        "phase_angle_compression",
        "phase_angle_restitution",
        "poisson_ratio_from_omega_ratio",
        "resolve_collinear_compliant_frictional_inelastic_collision",
        "slip_time_for_initial_stick",
        "slip_time_for_stick",
        "stick_time_for_initial_slip",
        "t_c_shift",
        "u_t_dot_initial_slip",
        "u_t_dot_initial_slip_compression",
        "u_t_dot_initial_slip_restitution",
        "u_t_initial_slip",
        "u_t_initial_slip_compression",
        "u_t_initial_slip_restitution",
        "u_t_stick",
        "v_n",
        "v_n_compression",
        "v_n_restitution",
        "v_t_initial_slip",
        "v_t_initial_slip_compression",
        "v_t_initial_slip_restitution",
        "v_t_stick",
    ];
    let dir = pooltool::testkit::fixtures::path("unit/resolve");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            name.strip_prefix("stronge__")
                .and_then(|n| n.strip_suffix(".json"))
                .map(str::to_owned)
        })
        .collect();
    on_disk.sort();
    let mut tested: Vec<String> = TESTED.iter().map(|s| (*s).to_owned()).collect();
    tested.sort();
    assert_eq!(on_disk, tested);
}

// ---------------------------------------------------------------------------
// fixtures/c06/edge_cases.json: failure paths and quirks, recorded from the
// real Python by oracle/gen_c06.py
// ---------------------------------------------------------------------------

enum Out {
    F(f64),
    B(bool),
    P(f64, f64),
}

/// The Python class name of an error. The only class `Error` cannot express
/// is `OverflowError` of `float ** 2` (`OVERFLOW_MESSAGE`).
fn class_of(e: &Error) -> &'static str {
    if e.message() == OVERFLOW_MESSAGE {
        "OverflowError"
    } else {
        e.python_name()
    }
}

fn edge_call(name: &str, i: &Value) -> Result<Out> {
    use Out::{B, F, P};
    let a = |k: &str| g(i, k);
    let o = |k: &str| og(i, k);
    match name {
        "t_c_shift" => t_c_shift(a("e_n")).map(F),
        "phase_angle_restitution" => {
            phase_angle_restitution(a("time"), a("omega_n"), a("e_n")).map(F)
        }
        "nd_S" => nd_s(a("tau"), a("e_n")).map(F),
        "nd_C" => nd_c(a("tau"), a("e_n")).map(F),
        "C" => c(a("time"), a("t_c"), a("omega_n"), a("e_n")).map(F),
        "v_n_restitution" => v_n_restitution(a("time"), a("v_n_0"), a("omega_n"), a("e_n")).map(F),
        "u_t_dot_initial_slip_restitution" => u_t_dot_initial_slip_restitution(
            a("time"),
            a("v_n_0"),
            a("mu"),
            a("eta_squared"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "is_gross_slip" => is_gross_slip(
            a("v_t_0_by_v_n_0"),
            a("mu"),
            a("e_n"),
            a("eta_squared"),
            a("beta_t_by_beta_n"),
        )
        .map(B),
        "is_initial_stick" => Ok(B(is_initial_stick(
            a("v_t_0_by_v_n_0"),
            a("mu"),
            a("eta_squared"),
        ))),
        "normal_tangent_stiffness_ratio" => {
            normal_tangent_stiffness_ratio(a("poisson_ratio")).map(F)
        }
        "omega_ratio_from_poisson_ratio" => {
            omega_ratio_from_poisson_ratio(a("poisson_ratio"), a("beta_t"), a("beta_n")).map(F)
        }
        "poisson_ratio_from_omega_ratio" => {
            poisson_ratio_from_omega_ratio(a("omega_ratio"), a("beta_t"), a("beta_n")).map(F)
        }
        "compression_duration" => compression_duration(a("omega_n")).map(F),
        "frequency_n" => frequency_n(a("beta_n"), a("k_n"), a("m")).map(F),
        "frequency_t" => frequency_t(a("omega_n"), a("beta_t_by_beta_n"), a("eta_squared")).map(F),
        "collision_duration" => Ok(F(collision_duration(a("t_c"), a("e_n")))),
        "f_per_m_n_compression" => {
            f_per_m_n_compression(a("time"), a("v_n_0"), a("beta_n"), a("omega_n")).map(F)
        }
        "f_per_m_n_restitution" => {
            f_per_m_n_restitution(a("time"), a("v_n_0"), a("beta_n"), a("omega_n"), a("e_n")).map(F)
        }
        "f_per_m_n" => f_per_m_n(
            a("time"),
            a("compression_duration"),
            a("v_n_0"),
            a("beta_n"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "v_n" => v_n(
            a("time"),
            a("compression_duration"),
            a("v_n_0"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "p_per_m_n_compression" => {
            p_per_m_n_compression(a("time"), a("v_n_0"), a("beta_n"), a("omega_n")).map(F)
        }
        "p_per_m_n_restitution" => {
            p_per_m_n_restitution(a("time"), a("v_n_0"), a("beta_n"), a("omega_n"), a("e_n")).map(F)
        }
        "p_per_m_n" => p_per_m_n(
            a("time"),
            a("t_c"),
            a("v_n_0"),
            a("beta_n"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "u_t_initial_slip_compression" => u_t_initial_slip_compression(
            a("time"),
            a("v_n_0"),
            a("mu"),
            a("eta_squared"),
            a("omega_n"),
        )
        .map(F),
        "u_t_initial_slip_restitution" => u_t_initial_slip_restitution(
            a("time"),
            a("v_n_0"),
            a("mu"),
            a("eta_squared"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "u_t_initial_slip" => u_t_initial_slip(
            a("time"),
            a("t_c"),
            a("v_n_0"),
            a("mu"),
            a("eta_squared"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "v_t_initial_slip" => v_t_initial_slip(
            a("time"),
            a("t_c"),
            a("v_t_0"),
            a("v_n_0"),
            a("mu"),
            a("beta_t_by_beta_n"),
            a("omega_n"),
            a("e_n"),
        )
        .map(F),
        "u_t_stick" => u_t_stick(
            a("time"),
            a("omega_t"),
            a("v_t_stick_0"),
            o("u_t_stick_0"),
            o("time_stick"),
        )
        .map(F),
        "v_t_stick" => Ok(F(v_t_stick(
            a("time"),
            a("omega_t"),
            a("v_t_stick_0"),
            o("u_t_stick_0"),
            o("time_stick"),
        ))),
        "f_per_m_t_stick" => f_per_m_t_stick(
            a("time"),
            a("beta_t"),
            a("omega_t"),
            a("v_t_stick"),
            a("u_t_stick"),
            a("time_stick"),
        )
        .map(F),
        "f_per_m_t_slip" => f_per_m_t_slip(
            a("time"),
            a("compression_duration"),
            a("v_n_0"),
            a("beta_n"),
            a("omega_n"),
            a("mu"),
            a("e_n"),
            a("s"),
        )
        .map(F),
        "f_per_m_t_intermediate_angle_of_incidence" => f_per_m_t_intermediate_angle_of_incidence(
            a("time"),
            a("compression_duration"),
            a("v_n_0"),
            a("beta_t"),
            a("beta_n"),
            a("omega_t"),
            a("omega_n"),
            a("mu"),
            a("e_n"),
            a("v_t_stick"),
            a("u_t_stick"),
            a("time_stick"),
            a("time_slip"),
        )
        .map(F),
        "nondimensional_stick_time_for_initial_slip" => nondimensional_stick_time_for_initial_slip(
            a("v_t_0_by_v_n_0"),
            a("beta_t_by_beta_n"),
            a("mu"),
            a("e_n"),
            a("eta_squared"),
        )
        .map(F),
        "stick_time_for_initial_slip" => stick_time_for_initial_slip(
            a("v_t_0_by_v_n_0"),
            a("beta_t_by_beta_n"),
            a("mu"),
            a("e_n"),
            a("eta_squared"),
            a("t_c"),
        )
        .map(F),
        "slip_time_for_initial_stick" => slip_time_for_initial_stick(
            a("v_t_0_by_v_n_0"),
            a("omega_t"),
            a("omega_n"),
            a("mu"),
            a("e_n"),
            a("eta_squared"),
            a("t_c"),
            a("t_f"),
        )
        .map(F),
        "slip_time_for_stick" => slip_time_for_stick(
            a("v_t_0"),
            a("v_n_0"),
            a("beta_t_by_beta_n"),
            a("omega_t"),
            a("omega_n"),
            a("mu"),
            a("e_n"),
            a("eta_squared"),
            a("t_c"),
            a("t_f"),
            o("t_stick"),
            o("u_t_stick"),
            o("v_t_stick"),
        )
        .map(F),
        "resolve_collinear_compliant_frictional_inelastic_collision" => {
            resolve_collinear_compliant_frictional_inelastic_collision(
                a("v_t_0"),
                a("v_n_0"),
                a("m"),
                a("beta_t"),
                a("beta_n"),
                a("mu"),
                a("e_n"),
                a("k_n"),
                a("eta_squared"),
            )
            .map(|(x, y)| P(x, y))
        }
        other => panic!("edge_cases.json: unknown function {other}"),
    }
}

/// Iterative paths (TOMS748) are compared with class `Iter`.
fn edge_tol(name: &str) -> Tol {
    match name {
        "slip_time_for_initial_stick"
        | "slip_time_for_stick"
        | "resolve_collinear_compliant_frictional_inelastic_collision" => Tol::Iter,
        _ => Tol::Unit,
    }
}

#[test]
fn fixture_edge_cases() {
    let t = load_table("c06/edge_cases.json");
    let mut seen = std::collections::BTreeSet::new();
    run_table(&t, |case: &Case| {
        let name = case.input["fn"].as_str().unwrap().to_owned();
        seen.insert(name.clone());
        let tol = edge_tol(&name);
        let outcome = edge_call(&name, &case.input["args"]);
        // `check_outcome` compares `python_name()`; map OverflowError first
        let expected_error = case.error.as_deref();
        if let (Err(e), Some("OverflowError")) = (&outcome, expected_error) {
            return if class_of(e) == "OverflowError" {
                Ok(())
            } else {
                Err(format!(
                    "{name}: raised {}, expected OverflowError",
                    class_of(e)
                ))
            };
        }
        check_outcome(case, outcome, |v, out| {
            let r = match v {
                Out::F(x) => check_scalar(*x, out, tol),
                Out::B(b) => {
                    if Some(*b) == out.as_bool() {
                        Ok(())
                    } else {
                        Err(format!("got {b}, expected {out}"))
                    }
                }
                Out::P(x, y) => {
                    let e = f64s(out);
                    check_f64(*x, e[0], tol).and_then(|()| check_f64(*y, e[1], tol))
                }
            };
            r.map_err(|m| format!("{name}: {m}"))
        })
        .map_err(|m| format!("{name} {}: {m}", case.input["args"]))
    });
    // the table must cover every function of the module that can fail
    for f in [
        "t_c_shift",
        "slip_time_for_initial_stick",
        "slip_time_for_stick",
        "nondimensional_stick_time_for_initial_slip",
        "resolve_collinear_compliant_frictional_inelastic_collision",
        "poisson_ratio_from_omega_ratio",
        "omega_ratio_from_poisson_ratio",
        "f_per_m_n_compression",
        "f_per_m_t_intermediate_angle_of_incidence",
    ] {
        assert!(seen.contains(f), "edge_cases.json has no case for {f}");
    }
}
