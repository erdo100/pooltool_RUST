//! Port of pooltool/ptmath/__init__.py
//!
//! Math functions

pub mod compat;
pub mod error;
pub mod roots;
pub mod utils;

pub use utils::{
    angle, angle_between_vectors, are_points_on_same_side, convert_2d_to_3d, coordinate_rotation,
    coordinate_rotation_matrix, cross, decompose_normal_tangent, find_intersection_2d,
    is_overlapping, norm2d, norm3d, point_on_line_closest_to_point, rotate_vector, rotate_vectors,
    rotation_from_vector_to_vector, rotation_matrix_from_vector_to_vector, solve_transcendental,
    squared_norm2d, squared_norm3d, unit_vector, unit_vector_slow, unit_vector_slow_rows, wiggle,
};
