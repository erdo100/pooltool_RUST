//! Port of pooltool/constants.py
//!
//! Motion states and numeric constants. Written by the contract (CONTRACT.md
//! section 3.1); work package C01 adds the fixture test against
//! `fixtures/unit/registry/constants.json`.
//!
//! Python keeps the motion state as a plain `int` (`BallState.s`) and stores it
//! as `float64` in `BallHistory`. The port keeps it as [`MotionState`] (`i64`)
//! so that values, comparisons and files stay identical.
//!
//! `np.set_printoptions(precision=16, suppress=True)` (a side effect of the
//! Python module) only changes how numpy prints arrays; it has no counterpart.

/// The type of `BallState.s`.
pub type MotionState = i64;

/// Python: `use_numba_cache = True`. Numba's on-disk cache flag; kept for
/// completeness, nothing in the port reads it.
pub const USE_NUMBA_CACHE: bool = true;

/// Python: `EPS = np.finfo(float).eps * 100`.
pub const EPS: f64 = f64::EPSILON * 100.0;

/// Python: `MIN_DIST = 1e-6`.
pub const MIN_DIST: f64 = 1e-6;

/// The ball is not moving.
pub const STATIONARY: MotionState = 0;
/// The ball is spinning about the z axis in place.
pub const SPINNING: MotionState = 1;
/// The ball is sliding (the contact point slips on the cloth).
pub const SLIDING: MotionState = 2;
/// The ball is rolling without slipping.
pub const ROLLING: MotionState = 3;
/// The ball is in a pocket.
pub const POCKETED: MotionState = 4;
/// The ball is in the air (also a ball at z = R moving downward).
pub const AIRBORNE: MotionState = 5;
/// The ball left the table.
pub const OFF_TABLE: MotionState = 6;

/// Python: `state_dict`, in insertion order.
pub const STATE_DICT: [(MotionState, &str); 7] = [
    (STATIONARY, "stationary"),
    (SPINNING, "spinning"),
    (SLIDING, "sliding"),
    (ROLLING, "rolling"),
    (POCKETED, "pocketed"),
    (AIRBORNE, "airborne"),
    (OFF_TABLE, "off_table"),
];

/// Python: `on_table = {stationary, spinning, sliding, rolling}`.
pub const ON_TABLE: [MotionState; 4] = [STATIONARY, SPINNING, SLIDING, ROLLING];

/// Python: `nontranslating = {stationary, spinning, pocketed, off_table}`.
pub const NONTRANSLATING: [MotionState; 4] = [STATIONARY, SPINNING, POCKETED, OFF_TABLE];

/// Python: `out_of_play = {pocketed, off_table}`.
pub const OUT_OF_PLAY: [MotionState; 2] = [POCKETED, OFF_TABLE];

/// Python: `energetic = {spinning, sliding, rolling, airborne}`.
pub const ENERGETIC: [MotionState; 4] = [SPINNING, SLIDING, ROLLING, AIRBORNE];

/// Python: `s in const.on_table`.
pub fn is_on_table(s: MotionState) -> bool {
    ON_TABLE.contains(&s)
}

/// Python: `s in const.nontranslating`.
pub fn is_nontranslating(s: MotionState) -> bool {
    NONTRANSLATING.contains(&s)
}

/// Python: `s in const.out_of_play`.
pub fn is_out_of_play(s: MotionState) -> bool {
    OUT_OF_PLAY.contains(&s)
}

/// Python: `s in const.energetic`.
pub fn is_energetic(s: MotionState) -> bool {
    ENERGETIC.contains(&s)
}

/// Python: `state_dict[s]` (`KeyError` for an unknown state becomes `None`).
pub fn state_name(s: MotionState) -> Option<&'static str> {
    STATE_DICT.iter().find(|(k, _)| *k == s).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eps_is_numpy_value() {
        // np.finfo(float).eps * 100 == 2.220446049250313e-14
        assert_eq!(EPS, 2.220446049250313e-14);
    }

    #[test]
    fn sets() {
        assert!(is_on_table(ROLLING) && !is_on_table(AIRBORNE));
        assert!(is_nontranslating(OFF_TABLE) && !is_nontranslating(AIRBORNE));
        assert!(is_energetic(AIRBORNE) && !is_energetic(STATIONARY));
        assert_eq!(state_name(OFF_TABLE), Some("off_table"));
    }
}
