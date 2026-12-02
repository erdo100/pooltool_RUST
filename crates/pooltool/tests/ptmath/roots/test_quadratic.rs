//! Port of tests/ptmath/roots/test_quadratic.py

use num_complex::Complex64;
use pooltool::ptmath::roots::quadratic::solve;

use crate::helpers::approx_eq;

/// `sorted([u1, u2], key=lambda z: (z.real, z.imag))`
fn sorted(roots: [Complex64; 2]) -> [Complex64; 2] {
    let mut roots = roots;
    roots.sort_by(|x, y| x.re.total_cmp(&y.re).then(x.im.total_cmp(&y.im)));
    roots
}

#[test]
fn test_solve_standard_quadratic() {
    // x^2 - 5x + 6 = 0
    // Solutions: x = 2, x = 3
    let [s0, s1] = sorted(solve(1.0, -5.0, 6.0));
    // First root -> 2.0 + 0.0j
    assert_eq!(s0.re, 2.0);
    assert_eq!(s0.im, 0.0);
    // Second root -> 3.0 + 0.0j
    assert_eq!(s1.re, 3.0);
    assert_eq!(s1.im, 0.0);

    // x^2 - x - 2 = 0
    // Solutions: x = -1, x = 2
    let [s0, s1] = sorted(solve(1.0, -1.0, -2.0));
    // First root -> -1.0 + 0.0j
    assert_eq!(s0.re, -1.0);
    assert_eq!(s0.im, 0.0);
    // Second root -> 2.0 + 0.0j
    assert_eq!(s1.re, 2.0);
    assert_eq!(s1.im, 0.0);

    // Perfect square: x^2 - 4x + 4 = 0
    // Single repeated solution: x = 2
    for root in sorted(solve(1.0, -4.0, 4.0)) {
        assert_eq!(root.re, 2.0);
        assert_eq!(root.im, 0.0);
    }

    // Difference of squares: x^2 - 4 = 0
    // Solutions: x = -2, x = 2
    let [s0, s1] = sorted(solve(1.0, 0.0, -4.0));
    // First root -> -2.0 + 0.0j
    assert_eq!(s0.re, -2.0);
    assert_eq!(s0.im, 0.0);
    // Second root -> 2.0 + 0.0j
    assert_eq!(s1.re, 2.0);
    assert_eq!(s1.im, 0.0);

    // Complex roots: x^2 + 1 = 0
    // Solutions: x = i, x = -i
    let [s0, s1] = sorted(solve(1.0, 0.0, 1.0));
    // First root -> -i -> (0.0, -1.0)
    assert_eq!(s0.re, 0.0);
    assert_eq!(s0.im, -1.0);
    // Second root -> i -> (0.0, 1.0)
    assert_eq!(s1.re, 0.0);
    assert_eq!(s1.im, 1.0);
}

#[test]
fn test_solve_large_values() {
    // Test large coefficients for numerical stability.

    // Equation: x^2 - 1e7*x + 1 = 0
    // This should give one very large and one very small solution.
    let (a, b, c) = (1.0, -1e7, 1.0);
    let [s0, s1] = sorted(solve(a, b, c));

    // The large root should be close to 1e7, the smaller should be close to 1e-7. We're
    // able to use a very small relative tolerance due to the way the solver avoids
    // catastrophic cancellation. (pytest's absolute tolerance default of 1e-12 applies
    // as well, as in the original.)
    assert!(approx_eq(s0.re, 1e-7, 1e-12, 1e-12));
    assert!(approx_eq(s1.re, 1e7, 1e-12, 1e-12));

    assert_eq!(s0.im, 0.0);
    assert_eq!(s1.im, 0.0);
}

#[test]
fn test_solve_linear_equation() {
    // a=0, b≠0 => linear equation b*t + c = 0 => t=-c/b
    // e.g. 2t + 4 = 0 => t=-2
    let [r1, r2] = solve(0.0, 2.0, 4.0);
    assert_eq!(r1.re, -2.0);
    assert_eq!(r1.im, 0.0);
    assert!(r2.re.is_nan() || r2.im.is_nan());
}

#[test]
fn test_solve_degenerate_no_solution() {
    // a=0, b=0, c≠0 => no solutions
    // e.g. 0*t^2 + 0*t + 5 = 0 => no real solution
    let [r1, r2] = solve(0.0, 0.0, 5.0);
    assert!(r1.re.is_nan() || r1.im.is_nan());
    assert!(r2.re.is_nan() || r2.im.is_nan());
}

#[test]
fn test_solve_degenerate_infinite_solutions() {
    // a=0, b=0, c=0 => infinite solutions
    // e.g. 0*t^2 + 0*t + 0 = 0 => t can be anything
    let [r1, r2] = solve(0.0, 0.0, 0.0);
    assert!(r1.re.is_nan() || r1.im.is_nan());
    assert!(r2.re.is_nan() || r2.im.is_nan());
}
