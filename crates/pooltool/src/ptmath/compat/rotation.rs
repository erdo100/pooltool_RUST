//! The part of `scipy.spatial.transform.Rotation` that pooltool uses
//! (`ptmath.rotation_from_vector_to_vector` returns one).
//!
//! No Python original: this follows scipy 1.18.1's formulas for `from_rotvec`,
//! `as_quat`, `as_matrix` and `apply`. For random rotation vectors (norms from 1e-5
//! to 3) and random vectors, all four agree with scipy bit for bit (20000 cases
//! each, see the handoff notes of the ptmath port). The quaternion is scalar-last
//! (`x, y, z, w`) as in scipy's default.

use super::blas;

/// A rotation in 3D, stored as a unit quaternion `[x, y, z, w]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotation {
    quat: [f64; 4],
}

impl Rotation {
    /// `Rotation.from_rotvec(rotvec)`: the rotation about the axis `rotvec` by the
    /// angle `|rotvec|` (radians).
    ///
    /// Below an angle of 1e-3 scipy uses a Taylor expansion of `sin(angle/2)/angle`.
    /// A NaN rotation vector yields a NaN quaternion, as in scipy.
    pub fn from_rotvec(rotvec: [f64; 3]) -> Self {
        let angle = (rotvec[0] * rotvec[0] + rotvec[1] * rotvec[1] + rotvec[2] * rotvec[2]).sqrt();
        let scale = if angle <= 1e-3 {
            let angle2 = angle * angle;
            0.5 - angle2 / 48.0 + angle2 * angle2 / 3840.0
        } else {
            (angle / 2.0).sin() / angle
        };
        Self {
            quat: [
                scale * rotvec[0],
                scale * rotvec[1],
                scale * rotvec[2],
                (angle / 2.0).cos(),
            ],
        }
    }

    /// `rotation.as_quat()`: `[x, y, z, w]`.
    pub fn as_quat(&self) -> [f64; 4] {
        self.quat
    }

    /// `rotation.as_matrix()`: the 3x3 rotation matrix, `m[row][column]`.
    pub fn as_matrix(&self) -> [[f64; 3]; 3] {
        let [x, y, z, w] = self.quat;
        let x2 = x * x;
        let y2 = y * y;
        let z2 = z * z;
        let w2 = w * w;
        let xy = x * y;
        let zw = z * w;
        let xz = x * z;
        let yw = y * w;
        let yz = y * z;
        let xw = x * w;
        [
            [x2 - y2 - z2 + w2, 2.0 * (xy - zw), 2.0 * (xz + yw)],
            [2.0 * (xy + zw), -x2 + y2 - z2 + w2, 2.0 * (yz - xw)],
            [2.0 * (xz - yw), 2.0 * (yz + xw), -x2 - y2 + z2 + w2],
        ]
    }

    /// `rotation.apply(v)` for a single vector: `as_matrix() @ v`, evaluated like
    /// NumPy's matrix-vector product (see [`blas::dgemv_3x3`]).
    pub fn apply(&self, v: &[f64; 3]) -> [f64; 3] {
        blas::dgemv_3x3(&self.as_matrix(), v)
    }
}
