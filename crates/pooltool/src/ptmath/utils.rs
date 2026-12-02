//! Port of pooltool/ptmath/utils.py
//!
//! Vectors are `[f64; 3]` (matrices `[[f64; 3]; 3]`, indexed `[row][column]`) where
//! the Python function is for 3D only, and slices where Python accepts any
//! indexable. Python's default arguments become explicit parameters; their
//! defaults are documented on each function.
//!
//! Numerical parity notes. Everything here is IEEE-754 binary64 arithmetic in the
//! same operation order as the Python/numba original, so results are bit-identical,
//! with these exceptions in which a library routine is involved:
//!
//! * `np.dot` and `@` go to OpenBLAS, which fuses multiply-adds; reproduced in
//!   [`super::compat::blas`].
//! * `cos`, `sin`, `atan2` and `acos` come from the platform's C library in both
//!   languages (numba and numpy call it, Rust's `f64` methods call it). On the same
//!   machine and C library the results are identical; across platforms they may
//!   differ by one ulp.
//! * Python's exceptions become [`Result`]s (see [`super::error`]).

use super::compat::blas;
use super::compat::numpy;
use super::compat::random;
use super::compat::rotation::Rotation;
use super::error::{NoSignChangeError, ParallelLinesError, ZeroDivisionError};

/// Upstream's `_X_AXIS = np.array([1, 0])`, the default second argument of
/// [`angle`].
pub const X_AXIS: [f64; 2] = [1.0, 0.0];

/// Default `tol` of [`solve_transcendental`].
pub const SOLVE_TRANSCENDENTAL_TOL: f64 = 1e-5;

/// Default `max_iter` of [`solve_transcendental`].
pub const SOLVE_TRANSCENDENTAL_MAX_ITER: usize = 100;

/// Solve transcendental equation f(x) = 0 in interval [a, b] using bisection method
///
/// Args:
/// - f: A function representing the transcendental equation.
/// - a: The lower bound of the interval.
/// - b: The upper bound of the interval.
/// - tol: The tolerance level for the solution. The function stops when the
///   absolute difference between the upper and lower bounds is less than tol
///   (upstream default [`SOLVE_TRANSCENDENTAL_TOL`]).
/// - max_iter: The maximum number of iterations to perform (upstream default
///   [`SOLVE_TRANSCENDENTAL_MAX_ITER`]).
///
/// Returns the approximate root of f within the interval [a, b], or
/// [`NoSignChangeError`] (Python's `ValueError`) if f(a) and f(b) do not have
/// opposite signs. Like upstream, running out of iterations is not an error: the
/// last midpoint is returned.
///
/// `f` is called exactly as often, and in the same order, as in Python (`f(a)`,
/// `f(b)`, then per iteration `f(c)`, and `f(c)`, `f(a)` again unless it returned).
pub fn solve_transcendental<F: FnMut(f64) -> f64>(
    mut f: F,
    mut a: f64,
    mut b: f64,
    tol: f64,
    max_iter: usize,
) -> Result<f64, NoSignChangeError> {
    if f(a) * f(b) >= 0.0 {
        return Err(NoSignChangeError);
    }

    let mut c = (a + b) / 2.0;
    for _ in 0..max_iter {
        c = (a + b) / 2.0;
        if f(c) == 0.0 || (b - a) / 2.0 < tol {
            return Ok(c);
        }

        if f(c) * f(a) < 0.0 {
            b = c;
        } else {
            a = c;
        }
    }

    Ok(c)
}

/// Convert a 2D vector to a 3D vector, setting z=0
///
/// Like `np.pad(array, (0, 1))` this appends one zero to whatever length it gets.
pub fn convert_2d_to_3d(array: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(array.len() + 1);
    out.extend_from_slice(array);
    out.push(0.0);
    out
}

/// Vary a float or int x by +- val according to a uniform distribution
///
/// Draws from NumPy's global legacy generator (`np.random.rand()`), which this port
/// reproduces in [`super::compat::random`]; call [`random::seed`] to make it
/// deterministic.
pub fn wiggle(x: f64, val: f64) -> f64 {
    x + val * (2.0 * random::rand() - 1.0)
}

/// Are points p3, p4 are on the same side of the line formed by points p1 and p2?
///
/// Accepts slices of at least two elements. This is a 2D function, but if higher
/// dimensions are provided, that's ok (only the first two dimensions will be used).
pub fn are_points_on_same_side(p1: &[f64], p2: &[f64], p3: &[f64], p4: &[f64]) -> bool {
    /// Calculate the sign of the cross product of vectors (a, b) and (a, c)
    fn cross_product_sign(a: &[f64], b: &[f64], c: &[f64]) -> f64 {
        (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
    }

    let cp1 = cross_product_sign(p1, p2, p3);
    let cp2 = cross_product_sign(p1, p2, p4);

    // If both cross products have the same sign, then p3 and p4 are on the same side
    cp1 * cp2 >= 0.0
}

/// Find the intersection point of two lines in 2D space
///
/// The lines are defined by their linear equations in the general form:
/// (l1x)x + (l1y)y + l10 = 0 and (l2x)x + (l2y)y + l20 = 0.
///
/// Returns the intersection point `(x, y)`, or [`ParallelLinesError`] (Python's
/// `ValueError`) if the lines are parallel or coincident (no unique intersection).
pub fn find_intersection_2d(
    l1x: f64,
    l1y: f64,
    l10: f64,
    l2x: f64,
    l2y: f64,
    l20: f64,
) -> Result<(f64, f64), ParallelLinesError> {
    let determinant = l1x * l2y - l2x * l1y;
    if determinant == 0.0 {
        return Err(ParallelLinesError);
    }

    let x = (l1y * l20 - l2y * l10) / determinant;
    let y = (l2x * l10 - l1x * l20) / determinant;

    Ok((x, y))
}

/// Compute cross product u x v, where u and v are 3-dimensional vectors
pub fn cross(u: &[f64; 3], v: &[f64; 3]) -> [f64; 3] {
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

/// Returns the unit vector of the vector.
///
/// "Slow", but supports more than just 3D.
///
/// Args:
/// - handle_zero: If true and vector = <0,0,0>, <0,0,0> is returned (upstream
///   default `false`, which yields NaNs for the zero vector).
///
/// The norm is `np.linalg.norm(vector)`, i.e. `sqrt(vector.dot(vector))` through
/// BLAS `ddot` ([`blas::ddot`]). For a 2D array of row vectors see
/// [`unit_vector_slow_rows`].
pub fn unit_vector_slow(vector: &[f64], handle_zero: bool) -> Vec<f64> {
    let mut norm = blas::ddot(vector, vector).sqrt();
    if norm == 0.0 && handle_zero {
        norm = 1.0;
    }
    vector.iter().map(|x| x / norm).collect()
}

/// [`unit_vector_slow`] for a 2D array: every row is normalized separately.
///
/// Upstream computes `np.linalg.norm(vector, axis=1, keepdims=True)`, which is
/// `sqrt(add.reduce(vector * vector, axis=1))`: NumPy's pairwise summation of the
/// squares ([`numpy::pairwise_sum`]; plain left-to-right below 8 columns). With
/// `handle_zero`, rows whose norm is zero get the norm 1 and stay zero.
pub fn unit_vector_slow_rows<const N: usize>(
    vectors: &[[f64; N]],
    handle_zero: bool,
) -> Vec<[f64; N]> {
    vectors
        .iter()
        .map(|row| {
            let squares = row.map(|x| x * x);
            let sum = numpy::pairwise_sum(&squares);
            let mut norm = sum.sqrt();
            if handle_zero && norm == 0.0 {
                norm = 1.0;
            }
            row.map(|x| x / norm)
        })
        .collect()
}

/// Returns the unit vector of the vector
///
/// Args:
/// - handle_zero: If true and vector = <0,0,0>, <0,0,0> is returned (upstream
///   default `false`, which yields NaNs for the zero vector).
///
/// Notes:
/// - Only supports 3D (for 2D see [`unit_vector_slow`])
pub fn unit_vector(vector: &[f64; 3], handle_zero: bool) -> [f64; 3] {
    let mut norm = norm3d(vector);
    if handle_zero && norm == 0.0 {
        norm = 1.0;
    }
    vector.map(|x| x / norm)
}

/// Returns counter-clockwise angle of projections of v1 and v2 onto the x-y plane
///
/// `v1` defaults to the x axis upstream; pass [`X_AXIS`] for that. Only the first
/// two elements of each are used. Uses the C library's `atan2` (numba lowers
/// `np.arctan2` to it as well).
pub fn angle(v2: &[f64], v1: &[f64]) -> f64 {
    let ang = v2[1].atan2(v2[0]) - v1[1].atan2(v1[0]);

    if ang < 0.0 {
        return 2.0 * std::f64::consts::PI + ang;
    }

    ang
}

/// Compute the angle between two 3D vectors in radians.
///
/// Returns the angle between vectors a and b in radians. Can take on values within
/// [0, pi]. Zero-length input gives NaN (numpy's float division does not raise).
pub fn angle_between_vectors(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (blas::ddot(a, b) / (norm3d(a) * norm3d(b))).acos()
}

/// Compute the rotation that transforms vector a to vector b.
///
/// Returns a [`Rotation`] (upstream: a scipy `Rotation`) from a to b. Parallel or
/// antiparallel vectors give NaN components, as upstream.
pub fn rotation_from_vector_to_vector(a: &[f64; 3], b: &[f64; 3]) -> Rotation {
    let angle = angle_between_vectors(a, b);
    let axis = unit_vector(&cross(a, b), false);
    Rotation::from_rotvec([axis[0] * angle, axis[1] * angle, axis[2] * angle])
}

/// Compute the rotation matrix that rotates vector a onto vector b
///
/// Uses Rodrigues' formula with the sine and cosine of the rotation angle taken
/// directly from the cross and dot products, which stays accurate for arbitrarily
/// small angles where an arccos-based angle loses precision.
///
/// The inverse rotation is the transpose of the returned matrix. Antiparallel
/// vectors yield a 180 degree rotation about an axis perpendicular to a.
///
/// Args:
/// - a: Initial 3D vector
/// - b: Target 3D vector
///
/// Returns a 3x3 rotation matrix such that `m @ a` is parallel to `b`, or
/// [`ZeroDivisionError`] when `a` or `b` is the zero vector (numba raises there).
pub fn rotation_matrix_from_vector_to_vector(
    a: &[f64; 3],
    b: &[f64; 3],
) -> Result<[[f64; 3]; 3], ZeroDivisionError> {
    let norm_product = norm3d(a) * norm3d(b);
    let v = cross(a, b);
    let v_norm = norm3d(&v);
    if norm_product == 0.0 {
        return Err(ZeroDivisionError);
    }
    let mut c = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / norm_product;
    let k: [f64; 3];
    let s: f64;
    if v_norm == 0.0 {
        if c > 0.0 {
            return Ok([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        }
        let p = perpendicular_vector(a);
        let p_norm = norm3d(&p);
        k = p.map(|x| x / p_norm);
        s = 0.0;
        c = -1.0;
    } else {
        k = v.map(|x| x / v_norm);
        s = v_norm / norm_product;
    }
    let t = 1.0 - c;
    let mut m = [[0.0; 3]; 3];
    m[0][0] = c + t * k[0] * k[0];
    m[0][1] = t * k[0] * k[1] - s * k[2];
    m[0][2] = t * k[0] * k[2] + s * k[1];
    m[1][0] = t * k[0] * k[1] + s * k[2];
    m[1][1] = c + t * k[1] * k[1];
    m[1][2] = t * k[1] * k[2] - s * k[0];
    m[2][0] = t * k[0] * k[2] - s * k[1];
    m[2][1] = t * k[1] * k[2] + s * k[0];
    m[2][2] = c + t * k[2] * k[2];
    Ok(m)
}

/// Return a nonzero vector perpendicular to v
///
/// Crosses v with the coordinate axis it is least aligned with (`np.argmin` as numba
/// implements it: the first NaN if there is one, else the first smallest).
pub(crate) fn perpendicular_vector(v: &[f64; 3]) -> [f64; 3] {
    let abs = v.map(f64::abs);
    let mut i = 0;
    let mut min_value = abs[0];
    if !min_value.is_nan() {
        for (idx, &x) in abs.iter().enumerate() {
            if x.is_nan() {
                i = idx;
                break;
            }
            if x < min_value {
                min_value = x;
                i = idx;
            }
        }
    }
    let mut e = [0.0; 3];
    e[i] = 1.0;
    cross(v, &e)
}

/// Apply rotation matrix m to a single 3D vector
pub fn rotate_vector(m: &[[f64; 3]; 3], v: &[f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

/// Apply rotation matrix m to each row of an (N, 3) array of vectors
pub fn rotate_vectors(m: &[[f64; 3]; 3], vectors: &[[f64; 3]]) -> Vec<[f64; 3]> {
    vectors.iter().map(|v| rotate_vector(m, v)).collect()
}

/// The rotation matrix of [`coordinate_rotation`] and
/// [`coordinate_rotation_matrix`]: `phi` about the z axis.
fn z_rotation(phi: f64) -> [[f64; 3]; 3] {
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();
    let mut rotation = [[0.0; 3]; 3];
    rotation[0][0] = cos_phi;
    rotation[0][1] = -sin_phi;
    rotation[1][0] = sin_phi;
    rotation[1][1] = cos_phi;
    rotation[2][2] = 1.0;
    rotation
}

/// Rotate vector from one frame of reference to another (3D FIXME)
///
/// This is the vector case of upstream's `np.dot(rotation, v)`, a BLAS `dgemv`
/// ([`blas::dgemv_3x3`]). For the matrix case (upstream is called with `rvw.T`) see
/// [`coordinate_rotation_matrix`]. Uses the C library's `cos` and `sin`.
pub fn coordinate_rotation(v: &[f64; 3], phi: f64) -> [f64; 3] {
    blas::dgemv_3x3(&z_rotation(phi), v)
}

/// [`coordinate_rotation`] for a 3x3 matrix whose columns are the vectors to rotate:
/// `rotation @ v`, a BLAS `dgemm` ([`blas::dgemm_3x3`]).
///
/// Upstream callers pass `rvw.T` and transpose the result back; here `v[k][j]` is
/// that matrix indexed `[row][column]`, so the caller transposes explicitly.
pub fn coordinate_rotation_matrix(v: &[[f64; 3]; 3], phi: f64) -> [[f64; 3]; 3] {
    blas::dgemm_3x3(&z_rotation(phi), v)
}

/// Decomposes a vector into normal and tangent components given the unit normal
/// direction
///
/// Returns tuple of decomposed components and directions, `(v_n, v_t, t)`.
/// `v_n` is the signed component in the normal direction,
/// `v_t` is the signed component in the tangent component, and
/// `t` is the unit tangent direction. The unit normal direction
/// isn't returned, since it's passed as an argument.
///
/// `flip_tangent_direction` defaults to `false` upstream.
pub fn decompose_normal_tangent(
    v: &[f64; 3],
    n: &[f64; 3],
    flip_tangent_direction: bool,
) -> (f64, f64, [f64; 3]) {
    let v_n = blas::ddot(n, v);
    let n_cross_v = cross(n, v);
    let mut v_t = norm3d(&n_cross_v);
    if flip_tangent_direction {
        v_t = -v_t;
    }
    let t = if v_t != 0.0 {
        cross(&n_cross_v, n).map(|x| x / v_t)
    } else {
        [0.0; 3]
    };
    (v_n, v_t, t)
}

/// Returns point on line defined by points p1 and p2 closest to the point p0
///
/// Equations from <https://mathworld.wolfram.com/Point-LineDistance3-Dimensional.html>
///
/// Returns [`ZeroDivisionError`] when `p1 == p2` (numba raises there).
pub fn point_on_line_closest_to_point(
    p1: &[f64; 3],
    p2: &[f64; 3],
    p0: &[f64; 3],
) -> Result<[f64; 3], ZeroDivisionError> {
    let diff: [f64; 3] = std::array::from_fn(|i| p2[i] - p1[i]);
    let p1_minus_p0: [f64; 3] = std::array::from_fn(|i| p1[i] - p0[i]);
    let numerator = -blas::ddot(&p1_minus_p0, &diff);
    let denominator = blas::ddot(&diff, &diff);
    if denominator == 0.0 {
        return Err(ZeroDivisionError);
    }
    let t = numerator / denominator;
    Ok(std::array::from_fn(|i| p1[i] + diff[i] * t))
}

/// Calculate the squared norm of a 3D vector
pub fn squared_norm3d(vec: &[f64]) -> f64 {
    vec[0] * vec[0] + vec[1] * vec[1] + vec[2] * vec[2]
}

/// Calculate the norm of a 3D vector
///
/// This is ~10x faster than np.linalg.norm
pub fn norm3d(vec: &[f64]) -> f64 {
    squared_norm3d(vec).sqrt()
}

/// Calculate the squared norm of a 2D vector
pub fn squared_norm2d(vec: &[f64]) -> f64 {
    vec[0] * vec[0] + vec[1] * vec[1]
}

/// Calculate the norm of a 2D vector
///
/// This is faster than np.linalg.norm
pub fn norm2d(vec: &[f64]) -> f64 {
    squared_norm2d(vec).sqrt()
}

/// Are the two balls overlapping? `rvw1` and `rvw2` are the 3x3 ball states
/// (`rvw[0]` is the position). `min_spacer` defaults to `0.0` upstream.
pub fn is_overlapping(
    rvw1: &[[f64; 3]; 3],
    rvw2: &[[f64; 3]; 3],
    r1: f64,
    r2: f64,
    min_spacer: f64,
) -> bool {
    let diff: [f64; 3] = std::array::from_fn(|i| rvw1[0][i] - rvw2[0][i]);
    norm3d(&diff) < (r1 + r2 + min_spacer)
}
