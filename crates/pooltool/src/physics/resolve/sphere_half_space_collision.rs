//! Port of pooltool/physics/resolve/sphere_half_space_collision.py
//!
//! Work package C15 (see `port/packages.md`).
//!
//! The impulse-based collision of a sphere with a half-space (the cushion
//! models `ImpulseFrictionalInelastic*` use it): the normal restitution
//! impulse and Coulomb friction at the contact, with the stick/slip decision.
//!
//! # Mapping of the Python semantics
//!
//! * `resolve_sphere_half_space_collision` is plain Python;
//!   `resolve_sphere_half_space_collision_z_normal` is `@jit(nopython=True)`.
//! * Python's `z_normal` mutates its arguments (`v_i[2] = 0.0`,
//!   `w_i[2] = 0.0`) and its only caller discards them, so Rust takes
//!   `v_i` and `w_i` by value; the returned `(v_f, w_f)` are what the
//!   fixtures record.
//! * `resolve_sphere_half_space_collision` writes into and returns its `rvw`
//!   argument: Rust mutates `rvw` and returns nothing. When the call fails,
//!   `rvw` is untouched (Python assigns `rvw[1:3]` only after the
//!   `z_normal` call).
//! * `assert v_i[2] < 0` is `Err(Error::Assertion)` (NaN fails it).
//! * The array expressions (`R * cross(...)`, `... / R`) follow numba's array
//!   semantics (no exception for `R == 0`); the scalar `2.5 / R` raises
//!   `ZeroDivisionError` like numba's scalar division.

use crate::constants;
use crate::error::{Error, Result};
use crate::physics::utils::tangent_surface_velocity_vw;
use crate::ptmath;
use crate::ptmath::cross;

/// `resolve_sphere_half_space_collision(normal, rvw, R, mu_k, e)`.
///
/// Rotates the velocities of `rvw` into the frame in which `normal` is the z
/// axis, resolves the collision there
/// ([`resolve_sphere_half_space_collision_z_normal`]) and rotates the result
/// back into `rvw[1]` and `rvw[2]`.
///
/// Errors: `ZeroDivisionError` for a zero `normal` (numba), `AssertionError`
/// when the sphere does not move into the half-space.
pub fn resolve_sphere_half_space_collision(
    normal: &[f64; 3],
    rvw: &mut [[f64; 3]; 3],
    R: f64,
    mu_k: f64,
    e: f64,
) -> Result<()> {
    let unit_z = [0.0, 0.0, 1.0];
    let frame_rotation = ptmath::rotation_matrix_from_vector_to_vector(normal, &unit_z)?;
    let rotated = ptmath::rotate_vectors(&frame_rotation, &rvw[1..3]);
    let (v_prime, w_prime) =
        resolve_sphere_half_space_collision_z_normal(rotated[0], rotated[1], R, mu_k, e)?;
    let frame_rotation_t: [[f64; 3]; 3] =
        std::array::from_fn(|i| std::array::from_fn(|j| frame_rotation[j][i]));
    let back = ptmath::rotate_vectors(&frame_rotation_t, &[v_prime, w_prime]);
    rvw[1] = back[0];
    rvw[2] = back[1];
    Ok(())
}

/// `resolve_sphere_half_space_collision_z_normal(v_i, w_i, R, mu_k, e)`:
/// the collision with the half-space `z < 0`, returning `(v_f, w_f)`.
///
/// Errors: `AssertionError` unless `v_i[2] < 0`; `ZeroDivisionError` for
/// `R == 0` in the slip branch (the scalar `2.5 / R`).
pub fn resolve_sphere_half_space_collision_z_normal(
    v_i: [f64; 3],
    w_i: [f64; 3],
    R: f64,
    mu_k: f64,
    e: f64,
) -> Result<([f64; 3], [f64; 3])> {
    let unit_z = [0.0, 0.0, 1.0];

    let mut v_f = v_i;
    let mut w_f = w_i;

    // `assert v_i[2] < 0`
    if v_i[2] >= 0.0 || v_i[2].is_nan() {
        return Err(Error::Assertion(String::new()));
    }

    let D_v_perpendicular_magnitude = (1.0 + e) * -v_i[2];
    let D_v_perpendicular = [0.0, 0.0, D_v_perpendicular_magnitude];

    // discard velocity normal components
    let mut v_i = v_i;
    let mut w_i = w_i;
    v_i[2] = 0.0;
    w_i[2] = 0.0;

    let neg_unit_z = unit_z.map(|x| -x);
    let v_c_i = tangent_surface_velocity_vw(&v_i, &w_i, &neg_unit_z, R);
    let v_c_i_magnitude = ptmath::norm3d(&v_c_i);

    let has_relative_velocity = v_c_i_magnitude > constants::EPS;
    let (v_hat_c_i, D_v_parallel_slip): ([f64; 3], [f64; 3]) = if has_relative_velocity {
        let v_hat_c_i = v_c_i.map(|x| x / v_c_i_magnitude);
        // `mu_k * D_v_perpendicular_magnitude * -v_hat_c_i`
        let k = mu_k * D_v_perpendicular_magnitude;
        (v_hat_c_i, v_hat_c_i.map(|x| k * -x))
    } else {
        ([0.0; 3], [0.0; 3])
    };

    let w_cross_z = cross(&w_i, &unit_z);
    let D_v_parallel_no_slip: [f64; 3] =
        std::array::from_fn(|i| (2.0 / 7.0) * (R * w_cross_z[i] - v_i[i]));

    if !has_relative_velocity
        || ptmath::squared_norm3d(&D_v_parallel_no_slip)
            <= ptmath::squared_norm3d(&D_v_parallel_slip)
    {
        let z_cross_v = cross(&unit_z, &v_i);
        for i in 0..3 {
            v_f[i] += D_v_perpendicular[i] + D_v_parallel_no_slip[i];
            w_f[i] += (5.0 / 7.0) * (-w_i[i] + z_cross_v[i] / R);
        }
    } else {
        let z_cross_vhat = cross(&unit_z, &v_hat_c_i);
        // `(2.5 / R) * norm3d(D_v_parallel_slip) * cross(...)`: the scalar
        // division raises in numba
        if R == 0.0 {
            return Err(Error::ZeroDivision("division by zero".into()));
        }
        let k = (2.5 / R) * ptmath::norm3d(&D_v_parallel_slip);
        for i in 0..3 {
            v_f[i] += D_v_perpendicular[i] + D_v_parallel_slip[i];
            w_f[i] += k * z_cross_vhat[i];
        }
    }

    Ok((v_f, w_f))
}
