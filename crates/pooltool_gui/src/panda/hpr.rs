//! No Python original (Panda3D): the HPR angle convention of `NodePath`.
//!
//! Panda3D describes an orientation by heading, pitch and roll in degrees
//! (`set_hpr(h, p, r)`): **H** turns about +Z, **P** about +X and **R** about
//! +Y, applied roll first, then pitch, then heading. The forward axis of nodes,
//! cameras and lights is +Y. Verified basis images (`port/gui.md` section 10,
//! and `fixtures/gui/g01/hpr.json` from Panda3D itself):
//!
//! * H = 90: x -> (0, 1, 0), y -> (-1, 0, 0)
//! * P = 90: y -> (0, 0, 1), z -> (0, -1, 0)
//! * R = 90: x -> (0, 0, -1), z -> (1, 0, 0)
//! * HPR (30, 20, 10): x -> (0.8232, 0.5438, -0.1632), y -> (-0.4698, 0.8138,
//!   0.3420), z -> (0.3188, -0.2049, 0.9254)
//!
//! Panda stores an orientation set by `set_hpr` as the angles *and* the matrix
//! and gives the angles back exactly as set; an orientation set any other way
//! (quaternion, matrix, `look_at`) is decomposed on `get_hpr` into the unwound
//! range. [`quat_to_hpr`] is that decomposition; the angles that were set live in
//! `nodepath::PandaXform`.
//!
//! All arithmetic is `f32`, like Panda's `LQuaternionf` and `LMatrix3f`.

use bevy::math::{Mat3, Quat, Vec3};

/// `NodePath.set_hpr(h, p, r)` as a quaternion (degrees in, f32 math).
pub fn hpr_to_quat(h: f32, p: f32, r: f32) -> Quat {
    let qh = axis_quat(Vec3::Z, h);
    let qp = axis_quat(Vec3::X, p);
    let qr = axis_quat(Vec3::Y, r);
    (qh * qp * qr).normalize()
}

fn axis_quat(axis: Vec3, degrees: f32) -> Quat {
    let half = degrees.to_radians() * 0.5;
    let (s, c) = half.sin_cos();
    Quat::from_xyzw(axis.x * s, axis.y * s, axis.z * s, c)
}

/// `NodePath.get_mat().get_upper_3()` after `set_hpr(h, p, r)`. The columns of
/// the returned matrix are the images of the basis vectors (Panda's rows).
pub fn hpr_to_mat3(h: f32, p: f32, r: f32) -> Mat3 {
    Mat3::from_quat(hpr_to_quat(h, p, r))
}

/// Panda's `decompose_matrix` for the z-up right-handed system: the HPR angles
/// (degrees) of a rotation. Heading is taken from the image of +Y projected
/// into the XY plane, then pitch and roll are read from the matrix with the
/// heading unwound. At gimbal lock (the image of +Y is vertical) the heading is
/// 0 and roll takes the whole twist.
pub fn mat3_to_hpr(m: Mat3) -> Vec3 {
    let x = m.x_axis;
    let y = m.y_axis;
    let z = m.z_axis;
    let xy_len = (y.x * y.x + y.y * y.y).sqrt();
    // 1e-6 is Panda's flat tolerance for "the vector has no length".
    let heading = if xy_len < 1e-6 {
        0.0
    } else {
        (-y.x / xy_len).atan2(y.y / xy_len)
    };
    // Unwind the heading: rotate the images by -heading about Z.
    let (sh, ch) = heading.sin_cos();
    let unwind = |v: Vec3| Vec3::new(ch * v.x + sh * v.y, -sh * v.x + ch * v.y, v.z);
    let (x, y, z) = (unwind(x), unwind(y), unwind(z));
    let pitch = y.z.atan2(y.y);
    // Unwind the pitch: rotate about X by -pitch; what remains is the roll.
    let (sp, cp) = pitch.sin_cos();
    let x = Vec3::new(x.x, cp * x.y + sp * x.z, -sp * x.y + cp * x.z);
    let z = Vec3::new(z.x, cp * z.y + sp * z.z, -sp * z.y + cp * z.z);
    let roll = (-x.z).atan2(z.z);
    Vec3::new(heading.to_degrees(), pitch.to_degrees(), roll.to_degrees())
}

/// `NodePath.get_hpr()` of an orientation that was not set through `set_hpr`.
pub fn quat_to_hpr(q: Quat) -> Vec3 {
    mat3_to_hpr(Mat3::from_quat(q))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.abs_diff_eq(b, 1e-4)
    }

    #[test]
    fn basis_images_of_the_documented_examples() {
        let m = hpr_to_mat3(90.0, 0.0, 0.0);
        assert!(close(m * Vec3::X, Vec3::Y));
        assert!(close(m * Vec3::Y, -Vec3::X));
        let m = hpr_to_mat3(0.0, 90.0, 0.0);
        assert!(close(m * Vec3::Y, Vec3::Z));
        assert!(close(m * Vec3::Z, -Vec3::Y));
        let m = hpr_to_mat3(0.0, 0.0, 90.0);
        assert!(close(m * Vec3::X, -Vec3::Z));
        assert!(close(m * Vec3::Z, Vec3::X));
        let m = hpr_to_mat3(30.0, 20.0, 10.0);
        assert!(close(m * Vec3::X, Vec3::new(0.8232, 0.5438, -0.1632)));
        assert!(close(m * Vec3::Y, Vec3::new(-0.4698, 0.8138, 0.3420)));
        assert!(close(m * Vec3::Z, Vec3::new(0.3188, -0.2049, 0.9254)));
    }

    #[test]
    fn decomposition_round_trips_in_the_unwound_range() {
        for &(h, p, r) in &[
            (30.0, 20.0, 10.0),
            (-120.0, 45.0, 170.0),
            (179.0, -60.0, -90.0),
            (0.0, 0.0, 0.0),
        ] {
            let got = quat_to_hpr(hpr_to_quat(h, p, r));
            assert!(close(got, Vec3::new(h, p, r)), "{got:?} != {h} {p} {r}");
        }
    }

    #[test]
    fn camera_look_at_heading() {
        // The camera at (2, 0, 0) looking at the origin has HPR (90, 0, 0):
        // its forward axis +Y maps to -X.
        let q = hpr_to_quat(90.0, 0.0, 0.0);
        assert!(close(q * Vec3::Y, -Vec3::X));
    }
}
