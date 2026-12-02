//! Port of pooltool/ani/utils.py (numerics)
//!
//! `as_quaternion` (the only numeric kernel of the GUI, rendering only, not in
//! the physics contract) and the vector helpers of the Python module. The UI
//! half (`CustomOnscreenText`, `TextOverlay`, `alignTo`, anchors) is
//! [`gui`] (G05).

pub mod gui;

use bevy::math::Vec3;

/// `get_list_of_Vec3s_from_array(array)` (utils.py:107): one `Vec3` per row of
/// an `(N, 3)` array. Panda's `Vec3` is single precision, so each component is
/// rounded to `f32` (round to nearest, as the C conversion does).
pub fn get_list_of_vec3s_from_array(array: &[[f64; 3]]) -> Vec<Vec3> {
    array
        .iter()
        .map(|row| Vec3::new(row[0] as f32, row[1] as f32, row[2] as f32))
        .collect()
}

/// `as_quaternion(w, t)` (utils.py:116-162), the numba kernel, op for op.
///
/// `w` holds the angular velocity of each timestamp in `t`, shape `(N, 3)` and
/// `(N,)`. Row 0 is the identity `(r, i, j, k) = (1, 0, 0, 0)`. For `i >= 1`:
/// with `norm = |w[i]|`, a zero spin copies the previous orientation (no
/// renormalization); otherwise `half = 0.5 * norm * (t[i] - t[i-1])`,
/// `scale = sin(half) / norm`, `dq = (cos half, w * scale)` and the new
/// orientation is `dq * q_prev` (Hamilton product with `dq` on the left), then
/// divided by `sqrt(sum(q*q))`. The angular velocity of the END of each step
/// drives the whole step (kept as written upstream).
///
/// Quirks (see the handoff): numba does not bounds-check, so Python reads out
/// of range when `w` is shorter than `t`; Rust panics there instead. For an
/// empty `t` Python writes past an empty array (undefined); Rust returns an
/// empty vector.
pub fn as_quaternion(w: &[[f64; 3]], t: &[f64]) -> Vec<[f64; 4]> {
    let num = t.len();
    if num == 0 {
        return Vec::new();
    }
    let mut quats = vec![[0.0_f64; 4]; num];
    quats[0] = [1.0, 0.0, 0.0, 0.0];

    for i in 1..num {
        let [wx, wy, wz] = w[i];
        let norm = (wx * wx + wy * wy + wz * wz).sqrt();
        if norm == 0.0 {
            quats[i] = quats[i - 1];
            continue;
        }

        let half = 0.5 * norm * (t[i] - t[i - 1]);
        let scale = half.sin() / norm;
        let dr = half.cos();
        let di = wx * scale;
        let dj = wy * scale;
        let dk = wz * scale;
        let [r, a, b, c] = quats[i - 1];

        let mut q = [
            dr * r - di * a - dj * b - dk * c,
            dr * a + di * r + dj * c - dk * b,
            dr * b - di * c + dj * r + dk * a,
            dr * c + di * b - dj * a + dk * r,
        ];
        // `quats[i] /= np.sqrt((quats[i] ** 2).sum())`: numpy's sum of four
        // elements is sequential, and `x ** 2` is `x * x`.
        let sum = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
        let s = sum.sqrt();
        for v in &mut q {
            *v /= s;
        }
        quats[i] = q;
    }

    quats
}

/// Panda3D's `normalize()` on a single-precision vector, in place (`LVecBase3f`
/// and `LQuaternionf`). A non-zero squared length `s` (sum of the squares, in
/// `f32`, sequentially) scales every component by `1 / sqrt(s)`; the reciprocal
/// is multiplied, not divided, which is what the oracle's values show. A
/// squared length of exactly zero (also one that underflows in `f32`, such as
/// `1e-23`) sets the vector to zero and returns `false`.
///
/// Measured against the oracle (`fixtures/g04/vector_helpers.json`): 27 of 31
/// normalized outputs bit for bit, the others one ulp apart, inside the GuiF32
/// class. Upstream does the same in single precision (`Vec4` and `LVector3` are
/// f32 in the Panda build).
fn panda_normalize(v: &mut [f32]) -> bool {
    let mut s = 0.0_f32;
    for x in v.iter() {
        s += x * x;
    }
    if s != 0.0 {
        let inv = 1.0_f32 / s.sqrt();
        for x in v.iter_mut() {
            *x *= inv;
        }
        true
    } else {
        for x in v.iter_mut() {
            *x = 0.0;
        }
        false
    }
}

/// `get_quat_from_vector(v, normalize=True)` (utils.py:165-172): `Quat(Vec4(*v))`
/// then `normalize()` when asked. Panda's quaternion order is `(r, i, j, k)`;
/// the components are rounded to `f32` first, as Panda stores them.
pub fn get_quat_from_vector(v: [f64; 4], normalize: bool) -> [f32; 4] {
    let mut q = [v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32];
    if normalize {
        panda_normalize(&mut q);
    }
    q
}

/// `normalize(*args)` (utils.py:175-178): `LVector3(*args)` then `normalize()`.
pub fn normalize(args: [f64; 3]) -> Vec3 {
    let mut v = [args[0] as f32, args[1] as f32, args[2] as f32];
    panda_normalize(&mut v);
    Vec3::new(v[0], v[1], v[2])
}

/// `multiply_cw(v, c)` (utils.py:181-182): `LVector3(v[0] * c, v[1] * c, v[2] * c)`.
/// The products are formed in `f64` (Python floats) and rounded to `f32` by the
/// `LVector3` constructor.
pub fn multiply_cw(v: [f64; 3], c: f64) -> Vec3 {
    Vec3::new((v[0] * c) as f32, (v[1] * c) as f32, (v[2] * c) as f32)
}
