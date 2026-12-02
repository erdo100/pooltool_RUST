//! Port of tests/ptmath/roots/test_quartic.py

use num_complex::Complex64;
use pooltool::ptmath::roots::_quartic_numba::{solve, solve_many};

use crate::helpers::{allclose_complex, data_dir};
use crate::npy::Npy;

/// `np.abs(computed - t_root)` for complex numbers
fn distance(a: Complex64, b: Complex64) -> f64 {
    (a.re - b.re).hypot(a.im - b.im)
}

/// `np.argmin`: the first NaN if there is one, else the first smallest value.
fn argmin(values: &[f64]) -> usize {
    let mut min_idx = 0;
    let mut min_value = values[0];
    if min_value.is_nan() {
        return 0;
    }
    for (idx, &v) in values.iter().enumerate() {
        if v.is_nan() {
            return idx;
        }
        if v < min_value {
            min_value = v;
            min_idx = idx;
        }
    }
    min_idx
}

fn match_roots(
    computed_roots: &[Complex64; 4],
    true_roots: &[Complex64; 4],
) -> (Vec<Complex64>, Vec<Complex64>) {
    let mut computed = computed_roots.to_vec();
    let true_roots = true_roots.to_vec();

    let mut matched_computed = vec![];
    let mut matched_true = vec![];

    for &t_root in &true_roots {
        let distances: Vec<f64> = computed.iter().map(|&c| distance(c, t_root)).collect();
        let min_idx = argmin(&distances);
        matched_computed.push(computed[min_idx]);
        matched_true.push(t_root);
        computed.remove(min_idx);
    }

    (matched_computed, matched_true)
}

/// `coeffs[:, ::-1]`
fn reversed(coeffs: &[[f64; 5]]) -> Vec<[f64; 5]> {
    coeffs
        .iter()
        .map(|c| [c[4], c[3], c[2], c[1], c[0]])
        .collect()
}

#[test]
fn test_hard_coefficients_ground_truth() {
    let coeffs = Npy::load(&data_dir().join("hard_quartic_coeffs.npy")).rows_f64::<5>();

    let true_roots_array =
        Npy::load(&data_dir().join("hard_quartic_coeffs.roots.npy")).rows_complex::<4>();
    let computed_roots_array = solve_many(&reversed(&coeffs)).unwrap();

    for i in 0..coeffs.len() {
        let (computed_roots, true_roots) =
            match_roots(&computed_roots_array[i], &true_roots_array[i]);
        assert!(
            allclose_complex(&computed_roots, &true_roots, 1e-3, 1e-8),
            "case {i}: {computed_roots:?} vs {true_roots:?}"
        );
    }
}

#[test]
fn test_coefficients_ground_truth() {
    let coeffs = Npy::load(&data_dir().join("quartic_coeffs.npy")).rows_f64::<5>();

    let true_roots_array =
        Npy::load(&data_dir().join("quartic_coeffs.roots.npy")).rows_complex::<4>();
    let computed_roots_array = solve_many(&reversed(&coeffs)).unwrap();

    for i in 0..coeffs.len() {
        let (computed_roots, true_roots) =
            match_roots(&computed_roots_array[i], &true_roots_array[i]);
        assert!(
            allclose_complex(&computed_roots, &true_roots, 1e-15, 1e-8),
            "case {i}: {computed_roots:?} vs {true_roots:?}"
        );
    }
}

#[test]
fn test_raises_when_not_a_quartic() {
    let err = solve(0.0, 1.0, -6.0, 11.0, -6.0).unwrap_err();
    assert!(err.to_string().contains("not a quartic"));
}

#[test]
fn test_1010_reference() {
    let coeffs = Npy::load(&data_dir().join("1010_reference_coeffs.npy")).rows_f64::<5>();
    let c_roots_array =
        Npy::load(&data_dir().join("1010_reference_coeffs.roots.npy")).rows_complex::<4>();

    let numba_roots_array = solve_many(&coeffs).unwrap();

    for i in 0..coeffs.len() {
        let (numba_roots, c_roots) = match_roots(&numba_roots_array[i], &c_roots_array[i]);
        assert!(
            allclose_complex(&numba_roots, &c_roots, 1e-15, 1e-15),
            "case {i}: {numba_roots:?} vs {c_roots:?}"
        );
    }
}
