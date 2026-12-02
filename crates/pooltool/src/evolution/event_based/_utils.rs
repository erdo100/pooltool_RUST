//! Port of pooltool/evolution/event_based/_utils.py
//!
//! Work package C18 (see `port/packages.md`).

use crate::constants;
use crate::physics::utils::get_ball_energy;
use crate::system::datatypes::System;

/// Return `true` if any ball in play has nonzero mechanical energy.
///
/// Energy includes linear and rotational kinetic energy plus gravitational
/// potential energy (with PE=0 defined at the on-table resting height,
/// `z = R`). Cue energy (e.g. `system.cue.V0 > 0`) does not count. Pocketed and
/// off-table balls are ignored: they sit at fixed heights that are not the
/// resting height, yet take part in no further physics.
pub fn _system_has_energy(system: &System) -> bool {
    system
        .balls
        .values()
        .filter(|ball| !constants::is_out_of_play(ball.state.s))
        .any(|ball| {
            get_ball_energy(
                &ball.state.rvw,
                ball.params.R,
                ball.params.m,
                ball.params.g,
            ) > 0.0
        })
}
