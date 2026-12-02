//! Port of pooltool/ai/action.py
//!
//! Work package C09 (see `port/packages.md`).

use crate::objects::cue::datatypes::Cue;

/// The five cueing parameters of a shot (`attrs.define`, no defaults).
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    /// See [`Cue::V0`].
    pub V0: f64,
    /// See [`Cue::phi`].
    pub phi: f64,
    /// See [`Cue::theta`].
    pub theta: f64,
    /// See [`Cue::a`].
    pub a: f64,
    /// See [`Cue::b`].
    pub b: f64,
}

impl Action {
    /// `Action.apply(cue)`: copies the five parameters into the cue.
    pub fn apply(&self, cue: &mut Cue) {
        cue.V0 = self.V0;
        cue.phi = self.phi;
        cue.theta = self.theta;
        cue.a = self.a;
        cue.b = self.b;
    }

    /// `Action.from_cue(cue)`.
    pub fn from_cue(cue: &Cue) -> Action {
        Action {
            V0: cue.V0,
            phi: cue.phi,
            theta: cue.theta,
            a: cue.a,
            b: cue.b,
        }
    }
}
