//! Port of pooltool/physics/resolve/ball_cushion/han_2005/properties.py
//!
//! Work package C15 (see `port/packages.md`).

use crate::ptmath;

/// Get restitution coefficient dependent on ball state.
///
/// `rvw` is assumed to be in the reference frame such that `<1,0,0>` points
/// perpendicular to the cushion, and in the direction away from the table.
///
/// Notes:
/// - <https://essay.utwente.nl/59134/1/scriptie_J_van_Balen.pdf> suggests a
///   constant value of 0.85
///
/// Upstream returns `e_c` before reaching the velocity-dependent formula that
/// follows it (dead code, `max([0.40, 0.50 + 0.257 * v - 0.044 * v**2])`), so
/// the coefficient does not depend on the ball state.
pub fn get_ball_cushion_restitution(_rvw: &[[f64; 3]; 3], e_c: f64) -> f64 {
    e_c
}

/// Get friction coefficient depending on ball state.
///
/// `rvw` is assumed to be in the reference frame such that `<1,0,0>` points
/// perpendicular to the cushion, and in the direction away from the table.
///
/// Upstream computes the angle of the velocity (and folds it into `[0, pi]`)
/// but then returns `f_c` unchanged, so the coefficient does not depend on the
/// ball state. The angle is computed here too (it cannot fail: `atan2`).
pub fn get_ball_cushion_friction(rvw: &[[f64; 3]; 3], f_c: f64) -> f64 {
    let mut ang = ptmath::angle(&rvw[1], &ptmath::utils::X_AXIS);

    if ang > std::f64::consts::PI {
        ang = (2.0 * std::f64::consts::PI - ang).abs();
    }
    let _ = ang;

    f_c
}
