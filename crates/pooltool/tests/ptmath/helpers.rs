//! Stand-ins for the numpy / pytest helpers the upstream tests use.

use std::path::PathBuf;

use num_complex::Complex64;

/// `tests/ptmath/roots/data` of the upstream tests, copied to the fixtures directory.
pub fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/upstream_tests/ptmath/roots/data")
}

/// `x == pytest.approx(expected, rel=rel, abs=abs)` for scalars: the tolerance is the
/// larger of `rel * |expected|` and `abs`. Pytest's defaults are `rel=1e-6`,
/// `abs=1e-12`.
pub fn approx_eq(actual: f64, expected: f64, rel: f64, abs: f64) -> bool {
    (actual - expected).abs() <= (rel * expected.abs()).max(abs)
}

/// `actual == pytest.approx(expected)` with pytest's default tolerances.
pub fn approx(actual: f64, expected: f64) -> bool {
    approx_eq(actual, expected, 1e-6, 1e-12)
}

/// `np.isclose(a, b)` for real scalars (`rtol=1e-5`, `atol=1e-8`).
pub fn isclose(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 + 1e-5 * b.abs()
}

/// `np.allclose(a, b)` for real arrays with default tolerances.
pub fn allclose(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| isclose(*x, *y))
}

fn is_finite(z: Complex64) -> bool {
    z.re.is_finite() && z.im.is_finite()
}

/// `np.allclose(a, b, rtol=rtol, atol=atol)` for complex arrays: finite pairs satisfy
/// `|a - b| <= atol + rtol * |b|` (`np.abs` of a complex number is `hypot`), all other
/// pairs must be equal.
pub fn allclose_complex(a: &[Complex64], b: &[Complex64], rtol: f64, atol: f64) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(&x, &y)| {
            if is_finite(x) && is_finite(y) {
                let diff = Complex64::new(x.re - y.re, x.im - y.im);
                diff.re.hypot(diff.im) <= atol + rtol * y.re.hypot(y.im)
            } else {
                x == y
            }
        })
}

pub fn mat_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum::<f64>()))
}

pub fn mat_vec(m: &[[f64; 3]; 3], v: &[f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum::<f64>())
}

pub fn transpose(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

pub fn det3(m: &[[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

pub fn identity() -> [[f64; 3]; 3] {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

/// `np.linalg.norm` of a 3-vector.
pub fn norm(v: &[f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}
