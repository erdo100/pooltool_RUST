//! Port of pooltool/physics/dimensionality.py
//!
//! Written by the contract (CONTRACT.md section 4.1).

crate::str_enum! {
    /// The dimensionality a strategy supports.
    pub enum Dim {
        TWO = "two",
        THREE = "three",
        BOTH = "both",
    }
}

/// Python: `SKIP_DIMENSION = frozenset({"ball_table", "ball_off_table"})`:
/// resolver slots whose strategies have no `dim` and are not checked by
/// `SimulationEngine._validate_dimensionality`.
pub const SKIP_DIMENSION: [&str; 2] = ["ball_table", "ball_off_table"];
