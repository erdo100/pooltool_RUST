//! Port of pooltool/evolution/event_based/detect/ball_position_polynomial.py
//!
//! Work package C04 (see `port/packages.md`).

use crate::constants::{self, MotionState};
use crate::error::{Error, Result};
use crate::physics::utils::tangent_surface_velocity;
use crate::ptmath::utils::{norm3d, unit_vector};

/// Build the position-vs-time polynomial for a ball.
///
/// The trajectory is expressed as
///
/// ```text
/// r(t) = r0   + V0   * t + 1/2 a * t**2
///      = p[0] + p[1] * t + p[2]  * t**2
/// ```
///
/// where each row of the returned `3 x 3` array is an `(x, y, z)` vector.
///
/// Returns:
/// A `3 x 3` array `p` where rows are the coefficients of the position polynomial in
/// increasing power of `t`:
///
/// * `p[0]`: initial position (`rvw[0]`).
/// * `p[1]`: initial velocity (`rvw[1]`).
/// * `p[2]`: half the acceleration vector (the coefficient of `t**2`, not the
///   acceleration itself).
///
/// `ValueError("'{s}' is an unknown motion state")` for a state that is not one of
/// the seven. A rolling ball with zero velocity, or a sliding ball whose contact
/// point does not move, gets NaN in `p[2]` (division of an array by a zero norm).
pub fn ball_position_polynomial(
    s: MotionState,
    rvw: &[[f64; 3]; 3],
    R: f64,
    u_r: f64,
    u_s: f64,
    g: f64,
) -> Result<[[f64; 3]; 3]> {
    let mut p = [[0.0; 3]; 3];
    p[0] = rvw[0];
    p[1] = rvw[1];

    if s == constants::STATIONARY
        || s == constants::SPINNING
        || s == constants::POCKETED
        || s == constants::OFF_TABLE
    {
        p[2] = [0.0; 3];
    } else if s == constants::ROLLING {
        // 0.5 * u_r * g * -(rvw[1] / norm3d(rvw[1])): scalar product, then the array
        let c = 0.5 * u_r * g;
        let n = norm3d(&rvw[1]);
        p[2] = std::array::from_fn(|i| c * -(rvw[1][i] / n));
    } else if s == constants::SLIDING {
        // `-unit_z` is the integer array [0, 0, -1]
        let v_c = tangent_surface_velocity(rvw, &[0.0, 0.0, -1.0], R);
        // 0.5 * u_s * g * -unit_vector(v_c)
        let c = 0.5 * u_s * g;
        let u = unit_vector(&v_c, false);
        p[2] = std::array::from_fn(|i| c * -u[i]);
    } else if s == constants::AIRBORNE {
        // 0.5 * np.array([0, 0, -g])
        p[2] = [0.5 * 0.0, 0.5 * 0.0, 0.5 * -g];
    } else {
        return Err(Error::Value(format!("'{s}' is an unknown motion state")));
    }

    Ok(p)
}
