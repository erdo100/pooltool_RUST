//! Port of tests/ptmath/test_ptmath.py

use std::f64::consts::PI;

use pooltool::ptmath::compat::random;
use pooltool::ptmath::utils::{
    SOLVE_TRANSCENDENTAL_MAX_ITER, SOLVE_TRANSCENDENTAL_TOL, angle, angle_between_vectors,
    are_points_on_same_side, decompose_normal_tangent, rotation_from_vector_to_vector,
    rotation_matrix_from_vector_to_vector, solve_transcendental, unit_vector, wiggle,
};

use crate::helpers::{
    allclose, approx, approx_eq, det3, identity, isclose, mat_mul, mat_vec, norm, transpose,
};

#[test]
fn test_are_points_on_same_side() {
    let same = |p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], p4: [f64; 2]| {
        are_points_on_same_side(&p1, &p2, &p3, &p4)
    };

    // Line y = x

    // left side
    assert!(same([0.0, 0.0], [1.0, 1.0], [0.0, 1.0], [1.0, 2.0]));
    assert!(same([0.0, 0.0], [1.0, 1.0], [-1.0, 0.0], [1.0, 3.0]));

    // right side
    assert!(same([0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [2.0, -1.0]));
    assert!(same([0.0, 0.0], [1.0, 1.0], [10.0, -20.0], [1.0, -2.0]));

    // different sides
    assert!(!same([0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]));
    assert!(!same([0.0, 0.0], [1.0, 1.0], [-1.0, 0.0], [1.0, -2.0]));

    // line x = 4

    // left side
    assert!(same([4.0, 0.0], [4.0, 1.0], [3.0, 1.0], [4.0, -3.0]));
    assert!(same([4.0, 0.0], [4.0, 1.0], [-10.0, 1.0], [-3.0, -4.0]));

    // left side
    assert!(same([4.0, 0.0], [4.0, 1.0], [33.0, 1.0], [40.0, -3.0]));
    assert!(same([4.0, 0.0], [4.0, 1.0], [10.0, 1.0], [5.0, -4.0]));

    // edge cases

    assert!(same([4.0, 0.0], [4.0, 1.0], [4.0, 0.0], [4.0, 1.0]));
    assert!(same([4.0, 0.0], [4.0, 1.0], [4.0, 0.0], [5.0, 1.0]));
    assert!(same([4.0, 0.0], [4.0, 1.0], [4.0, 0.0], [3.0, 1.0]));
}

fn transcendental(f: impl FnMut(f64) -> f64, a: f64, b: f64) -> Result<f64, impl std::fmt::Debug> {
    solve_transcendental(
        f,
        a,
        b,
        SOLVE_TRANSCENDENTAL_TOL,
        SOLVE_TRANSCENDENTAL_MAX_ITER,
    )
}

#[test]
fn test_transcendental_linear_equation() {
    let root = transcendental(|x| x - 5.0, 0.0, 10.0).unwrap();
    assert!(approx_eq(5.0, root, 0.00001, 1e-12));
}

#[test]
fn test_transcendental_nonlinear_equation() {
    let root = transcendental(|x| x.powi(2) - 4.0 * x + 3.0, 0.0, 2.5).unwrap();
    assert!(approx_eq(1.0, root, 0.00001, 1e-12));
}

#[test]
fn test_transcendental_no_root_error() {
    // pytest.raises(ValueError)
    assert!(transcendental(|x| x.powi(2) + 1.0, 0.0, 10.0).is_err());
}

#[test]
fn test_angle_between_vectors_basic() {
    // Test orthogonal vectors
    let v1 = [1.0, 0.0, 0.0];
    let v2 = [0.0, 1.0, 0.0];
    assert!(approx(PI / 2.0, angle_between_vectors(&v1, &v2)));

    // Test parallel vectors
    let v1 = [1.0, 0.0, 0.0];
    let v2 = [2.0, 0.0, 0.0];
    assert!(approx(0.0, angle_between_vectors(&v1, &v2)));

    // Test antiparallel vectors
    let v1 = [1.0, 0.0, 0.0];
    let v2 = [-1.0, 0.0, 0.0];
    assert!(approx(PI, angle_between_vectors(&v1, &v2)));

    // Test 45 degree angle
    let v1 = [1.0, 0.0, 0.0];
    let v2 = [1.0, 1.0, 0.0];
    assert!(approx(PI / 4.0, angle_between_vectors(&v1, &v2)));
}

#[test]
fn test_decompose_normal_tangent() {
    let sqrt2 = 2.0_f64.sqrt();
    // (vector, normal, expected_v_n, expected_v_t, expected_tangent)
    #[allow(clippy::type_complexity)]
    let cases: [([f64; 3], [f64; 3], f64, f64, [f64; 3]); 4] = [
        ([1.0, 2.0, 0.0], [1.0, 0.0, 0.0], 1.0, 2.0, [0.0, 1.0, 0.0]),
        (
            [-1.0, 2.0, 0.0], // Reverse x-direction compared to above
            [1.0, 0.0, 0.0],
            -1.0,
            2.0,
            [0.0, 1.0, 0.0],
        ),
        (
            [1.0, 1.0, 1.0],
            [1.0 / sqrt2, 1.0 / sqrt2, 0.0],
            sqrt2,
            1.0,
            [0.0, 0.0, 1.0],
        ),
        (
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            1.0,
            0.0,
            [0.0, 0.0, 0.0], // indeterminate tangent direction
        ),
    ];
    for (vector, normal, expected_v_n, expected_v_t, expected_tangent) in cases {
        let (v_n, v_t, tangent) = decompose_normal_tangent(&vector, &normal, false);
        assert!(
            isclose(v_n, expected_v_n),
            "normal={normal:?}, tangent={tangent:?}"
        );
        assert!(
            isclose(v_t, expected_v_t),
            "normal={normal:?}, tangent={tangent:?}"
        );
        assert!(allclose(&tangent, &expected_tangent));
    }
}

#[test]
fn test_rotation_from_vector_to_vector() {
    // Test rotation from x-axis to y-axis
    let v1 = [1.0, 0.0, 0.0];
    let v2 = [0.0, 1.0, 0.0];
    let rotation = rotation_from_vector_to_vector(&v1, &v2);

    // Apply rotation to v1 and check it matches v2
    let rotated = rotation.apply(&v1);
    assert!(allclose(&rotated, &v2));

    // Apply rotation and check direction is preserved
    let normalized_rotated = rotated.map(|x| x / norm(&rotated));
    let normalized_v2 = v2.map(|x| x / norm(&v2));
    assert!(allclose(&normalized_rotated, &normalized_v2));

    // Test that rotation preserves magnitude when applied to unit vectors
    let v1_unit = v1.map(|x| x / norm(&v1));
    let v2_unit = v2.map(|x| x / norm(&v2));
    let rotation = rotation_from_vector_to_vector(&v1_unit, &v2_unit);
    let rotated_unit = rotation.apply(&v1_unit);
    assert!(allclose(&[norm(&rotated_unit)], &[1.0]));
}

fn rotation_matrix_cases() -> Vec<([f64; 3], [f64; 3])> {
    vec![
        // x-axis to y-axis, a 90 degree rotation about z
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        // Parallel vectors of different length, should give the identity
        ([1.0, 0.0, 0.0], [2.0, 0.0, 0.0]),
        // Generic non-unit vectors
        ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]),
        // x-axis to z-axis, orthogonal vectors
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        // Antiparallel along a coordinate axis, cross product is exactly zero
        ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]),
        // Antiparallel off-axis, exercises the perpendicular axis selection
        ([0.3, -0.4, 0.5], [-0.6, 0.8, -1.0]),
        // Nearly parallel, a small but non-degenerate rotation
        ([1.0, 0.0, 0.0], [1.0, 1e-3, 0.0]),
    ]
}

#[test]
fn test_rotation_matrix_from_vector_to_vector() {
    for (a, b) in rotation_matrix_cases() {
        let m = rotation_matrix_from_vector_to_vector(&a, &b).unwrap();

        // m @ m.T == pytest.approx(np.eye(3))
        let mmt = mat_mul(&m, &transpose(&m));
        let eye = identity();
        for i in 0..3 {
            for j in 0..3 {
                assert!(approx(mmt[i][j], eye[i][j]), "a={a:?} b={b:?}");
            }
        }
        assert!(approx(det3(&m), 1.0));

        let rotated = mat_vec(&m, &a);
        let rotated_dir = rotated.map(|x| x / norm(&rotated));
        let b_dir = b.map(|x| x / norm(&b));
        for i in 0..3 {
            assert!(approx(rotated_dir[i], b_dir[i]), "a={a:?} b={b:?}");
        }
        let back = mat_vec(&transpose(&m), &rotated);
        for i in 0..3 {
            assert!(approx(back[i], a[i]), "a={a:?} b={b:?}");
        }
    }
}

/// Rodrigues' formula with the angle recovered from arccos of the dot product.
///
/// This is the textbook construction. It is kept here only to demonstrate its loss
/// of precision for small angles, which motivates the sine-cosine formulation used
/// by rotation_matrix_from_vector_to_vector.
fn rotation_matrix_via_arccos(a: &[f64; 3], b: &[f64; 3]) -> [[f64; 3]; 3] {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let angle = (dot / (norm(a) * norm(b))).acos();
    let c = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let axis = c.map(|x| x / norm(&c));
    let k = [
        [0.0, -axis[2], axis[1]],
        [axis[2], 0.0, -axis[0]],
        [-axis[1], axis[0], 0.0],
    ];
    let kk = mat_mul(&k, &k);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            identity()[i][j] + angle.sin() * k[i][j] + (1.0 - angle.cos()) * kk[i][j]
        })
    })
}

/// Rotating a onto a nearly parallel b must be accurate for tiny angles.
///
/// Below roughly 1e-8 radians the cosine of the angle rounds to exactly 1.0, so
/// arccos returns 0 and the textbook construction loses the rotation entirely.
/// Taking sine and cosine directly from the cross and dot products has no such loss.
#[test]
fn test_rotation_matrix_small_angle_precision() {
    for small_angle in [1e-8, 1e-9, 1e-10_f64] {
        let a = [1.0, 0.0, 0.0];
        let b = [small_angle.cos(), small_angle.sin(), 0.0];

        let direction_error = |m: &[[f64; 3]; 3]| {
            let rotated = mat_vec(m, &a);
            (0..3)
                .map(|i| (rotated[i] / norm(&rotated) - b[i]).abs())
                .fold(0.0, f64::max)
        };

        let arccos_error = direction_error(&rotation_matrix_via_arccos(&a, &b));
        let direct_error = direction_error(&rotation_matrix_from_vector_to_vector(&a, &b).unwrap());

        assert!(
            approx(arccos_error, small_angle),
            "{arccos_error} {small_angle}"
        );
        assert!(direct_error < 1e-15, "{direct_error}");
    }
}

// The remaining tests are additions of the port: functions upstream's tests do not
// exercise but that behave in documented ways.

#[test]
fn test_angle_counter_clockwise_and_default_axis() {
    use pooltool::ptmath::utils::X_AXIS;
    assert_eq!(angle(&[1.0, 0.0, 0.0], &X_AXIS), 0.0);
    assert_eq!(angle(&[0.0, 1.0, 0.0], &X_AXIS), PI / 2.0);
    // negative angles wrap into [0, 2 pi)
    assert_eq!(angle(&[0.0, -1.0, 0.0], &X_AXIS), 2.0 * PI - PI / 2.0);
    assert_eq!(angle(&[-1.0, -1e-300, 0.0], &X_AXIS), PI);
    // relative to a given second vector
    assert_eq!(
        angle(&[0.0, 1.0], &[1.0, 1.0]),
        2.0 * PI + (PI / 2.0 - PI / 4.0) - 2.0 * PI
    );
}

#[test]
fn test_unit_vector_zero_vector() {
    let nan = unit_vector(&[0.0; 3], false);
    assert!(nan.iter().all(|x| x.is_nan()));
    assert_eq!(unit_vector(&[0.0; 3], true), [0.0; 3]);
}

#[test]
fn test_wiggle_matches_numpy_global_generator() {
    // np.random.seed(42); [wiggle(1.0, 0.5) for _ in range(3)] in NumPy 2.3.5
    random::seed(42);
    let draws: Vec<f64> = (0..3).map(|_| wiggle(1.0, 0.5)).collect();
    let expected = [
        1.0 + 0.5 * (2.0 * 0.3745401188473625 - 1.0),
        1.0 + 0.5 * (2.0 * 0.9507143064099162 - 1.0),
        1.0 + 0.5 * (2.0 * 0.7319939418114051 - 1.0),
    ];
    assert_eq!(draws, expected);
}
