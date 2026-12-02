//! Port of pooltool/evolution/event_based/detect/quartic_coefficients.py
//!
//! Work package C05 (see `port/packages.md`).
//!
//! Two jitted functions that return the five coefficients (increasing power,
//! `[c0, c1, c2, c3, c4]`) of the quartic whose roots are the times at which a
//! parabolic trajectory is a fixed distance from a point (ball-ball) or from a
//! circle (linear cushion nose). Callers reverse the order when they pass the
//! coefficients to the quartic solver.
//!
//! Operation order of the numba function is kept: `np.square(x)` on an array is
//! `x * x`, sums run left to right, and the `/ 2` of an array element by an int
//! literal is a division by `2.0`. No division by zero is possible, so neither
//! function can fail.

/// Quartic coefficients for a parabolic trajectory being a fixed distance from the origin.
///
/// The trajectory is a 3D parametric parabola `r(t) = r0 + r1 * t + r2 * t**2`,
/// with the per-axis coefficients given by the rows of `xyz`. The times `t` at
/// which `r(t)` is exactly `distance` from the origin are the roots of
///
/// ```text
/// f(t) = (|r(t)|**2 - distance**2) / 2
/// ```
///
/// which is a quartic in `t`. This returns its five coefficients.
///
/// Args:
/// - xyz:
///   The parabola coefficients as a `(3, 3)` array. Row `i` holds the
///   `(constant, linear, quadratic)` coefficients of axis `i`, so that axis `i`
///   traces `xyz[i][0] + xyz[i][1] * t + xyz[i][2] * t**2`. For ball-ball
///   detection this is the relative position polynomial of the two ball centers.
/// - distance:
///   The target separation from the origin. For ball-ball detection this is the
///   sum of the two ball radii (the contact distance).
pub fn parabola_sphere_distance_quartic_coefficients(
    xyz: &[[f64; 3]; 3],
    distance: f64,
) -> [f64; 5] {
    let x = &xyz[0];
    let y = &xyz[1];
    let z = &xyz[2];

    // np.square on the three rows.
    let xx = [x[0] * x[0], x[1] * x[1], x[2] * x[2]];
    let yy = [y[0] * y[0], y[1] * y[1], y[2] * y[2]];
    let zz = [z[0] * z[0], z[1] * z[1], z[2] * z[2]];

    [
        (xx[0] + yy[0] + zz[0] - distance * distance) / 2.0,
        x[1] * x[0] + y[1] * y[0] + z[1] * z[0],
        x[2] * x[0] + y[2] * y[0] + z[2] * z[0] + (xx[1] + yy[1] + zz[1]) / 2.0,
        x[2] * x[1] + y[2] * y[1] + z[2] * z[1],
        (xx[2] + yy[2] + zz[2]) / 2.0,
    ]
}

/// Quartic coefficients for a 2D parabolic trajectory being a fixed distance from a circle.
///
/// The 2D analogue of [`parabola_sphere_distance_quartic_coefficients`]. The
/// trajectory is a 2D parametric parabola `r(t) = r0 + r1 * t + r2 * t**2`, with
/// the per-axis coefficients given by the rows of `xy`. The times `t` at which
/// `r(t)` is exactly `radius` from `center` are the roots of
///
/// ```text
/// f(t) = (|r(t) - center|**2 - radius**2) / 2
/// ```
///
/// which is a quartic in `t`. This returns its five coefficients. For
/// linear-cushion detection the trajectory is the ball center projected into the
/// plane perpendicular to the cushion axis, and the circle is the cross-section of
/// the cushion nose cylinder.
///
/// Args:
/// - xy:
///   The parabola coefficients as a `(2, 3)` array. Row `i` holds the
///   `(constant, linear, quadratic)` coefficients of axis `i`, so that axis `i`
///   traces `xy[i][0] + xy[i][1] * t + xy[i][2] * t**2`.
/// - center:
///   The `(x, y)` coordinates of the circle center.
/// - radius:
///   The target separation from `center`. For linear-cushion detection this is
///   the cushion nose radius plus the ball radius (the contact distance).
pub fn parabola_circle_distance_2d_quartic_coefficients(
    xy: &[[f64; 3]; 2],
    center: &[f64; 2],
    radius: f64,
) -> [f64; 5] {
    let x = &xy[0];
    let y = &xy[1];

    let c_x = x[0] - center[0];
    let c_y = y[0] - center[1];
    [
        (c_x * c_x + c_y * c_y - radius * radius) / 2.0,
        x[1] * c_x + y[1] * c_y,
        x[2] * c_x + y[2] * c_y + (x[1] * x[1] + y[1] * y[1]) / 2.0,
        x[2] * x[1] + y[2] * y[1],
        (x[2] * x[2] + y[2] * y[2]) / 2.0,
    ]
}
