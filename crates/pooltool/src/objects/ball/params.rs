//! Port of pooltool/objects/ball/params.py
//!
//! Work package C07 (see `port/packages.md`).
//!
//! [`BallParams`] holds the physical constants of a ball. Python's class is
//! `attrs.define(frozen=True)`: the constructor validates five fields, and the
//! instance never changes afterwards. The Rust struct is `Copy` with public
//! fields (the physics reads `params.R`, `params.u_s`, ... everywhere);
//! [`BallParams::new`] is the validating constructor, [`BallParams::validate`]
//! checks a struct built with a literal, and the file readers
//! ([`Structure`]) always validate.

use crate::compat::python::float_repr;
use crate::error::{Error, Result};
use crate::game::datatypes::GameType;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// Ball parameters and physical constants (SI units).
///
/// The presence of an attribute does not guarantee its usage by the physics
/// engine: with the frictionless elastic ball-ball model, `u_b` has no effect.
/// Most defaults are taken from
/// <https://billiards.colostate.edu/faq/physics/physical-properties/>.
///
/// `PartialEq` is the attrs `__eq__` (field by field with `==`, so a NaN field
/// makes a value unequal to itself).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallParams {
    /// The mass of the ball.
    pub m: f64,
    /// The radius of the ball.
    pub R: f64,
    /// The sliding coefficient of friction.
    pub u_s: f64,
    /// The rolling coefficient of friction.
    pub u_r: f64,
    /// The spinning coefficient of friction, with `R` factored out.
    pub u_sp_proportionality: f64,
    /// The ball-ball coefficient of sliding friction.
    pub u_b: f64,
    /// The ball-ball coefficient of restitution.
    pub e_b: f64,
    /// The ball-table coefficient of restitution.
    pub e_t: f64,
    /// The cushion coefficient of restitution.
    pub e_c: f64,
    /// The cushion coefficient of friction.
    pub f_c: f64,
    /// The gravitational constant.
    pub g: f64,
}

/// `10 * 2 / 5 / 9`, evaluated left to right as Python does.
fn default_u_sp_proportionality() -> f64 {
    10.0 * 2.0 / 5.0 / 9.0
}

impl Default for BallParams {
    /// `BallParams()`: the attrs defaults (the pool values), not
    /// `BallParams.default(game_type)`, which is [`BallParams::default_for`].
    fn default() -> Self {
        BallParams {
            m: 0.170097,
            R: 0.028575,
            u_s: 0.2,
            u_r: 0.01,
            u_sp_proportionality: default_u_sp_proportionality(),
            u_b: 0.05,
            e_b: 0.95,
            e_t: 0.5,
            e_c: 0.85,
            f_c: 0.2,
            g: 9.81,
        }
    }
}

impl BallParams {
    /// `BallParams(m, R, u_s, u_r, u_sp_proportionality, u_b, e_b, e_t, e_c,
    /// f_c, g)`: Python's positional order. `ValueError` when one of `u_s`,
    /// `u_r`, `u_sp_proportionality`, `u_b`, `f_c` is not positive.
    pub fn new(
        m: f64,
        R: f64,
        u_s: f64,
        u_r: f64,
        u_sp_proportionality: f64,
        u_b: f64,
        e_b: f64,
        e_t: f64,
        e_c: f64,
        f_c: f64,
        g: f64,
    ) -> Result<Self> {
        let params = BallParams {
            m,
            R,
            u_s,
            u_r,
            u_sp_proportionality,
            u_b,
            e_b,
            e_t,
            e_c,
            f_c,
            g,
        };
        params.validate()?;
        Ok(params)
    }

    /// The attrs validator `_validate_positive_friction`, run on `u_s`, `u_r`,
    /// `u_sp_proportionality`, `u_b` and `f_c` in this (declaration) order;
    /// the first failure is reported. `m`, `R`, `e_b`, `e_t`, `e_c` and `g` are
    /// not validated (quirk Q-O9), and NaN passes (`nan <= 0` is false).
    pub fn validate(&self) -> Result<()> {
        let checked = [
            ("u_s", self.u_s),
            ("u_r", self.u_r),
            ("u_sp_proportionality", self.u_sp_proportionality),
            ("u_b", self.u_b),
            ("f_c", self.f_c),
        ];
        for (name, value) in checked {
            if value <= 0.0 {
                return Err(Error::Value(format!(
                    "{name} must be positive, got {}",
                    float_repr(value)
                )));
            }
        }
        Ok(())
    }

    /// Coefficient of spinning friction: `u_sp_proportionality * R`
    /// (Python's `cached_property`; recomputed on every call, same bits).
    pub fn u_sp(&self) -> f64 {
        self.u_sp_proportionality * self.R
    }

    /// `BallParams.copy()`: returns `self` in Python (frozen class), a copy of
    /// the plain value here.
    pub fn copy(&self) -> BallParams {
        *self
    }

    /// `BallParams.default(game_type)`: the prebuilt parameters of a game
    /// (`GameType.EIGHTBALL` is Python's default argument).
    pub fn default_for(game_type: GameType) -> BallParams {
        prebuilt_ball_params(default_map(game_type))
    }

    /// `BallParams.prebuilt(name)`.
    pub fn prebuilt(name: PrebuiltBallParams) -> BallParams {
        prebuilt_ball_params(name)
    }
}

crate::str_enum! {
    /// An Enum specifying prebuilt ball parameters.
    pub enum PrebuiltBallParams {
        POOL_GENERIC = "pool_generic",
        SNOOKER_GENERIC = "snooker_generic",
        BILLIARD_GENERIC = "billiard_generic",
    }
}
crate::str_enum_structure!(PrebuiltBallParams);

/// `BALL_PARAMS[name]`. Nothing here is well-researched or perfect (upstream
/// says so too); the values are upstream's, every expression in Python's
/// operation order.
fn prebuilt_ball_params(name: PrebuiltBallParams) -> BallParams {
    match name {
        PrebuiltBallParams::POOL_GENERIC => BallParams {
            m: 0.170097,
            R: 0.028575,
            u_s: 0.2,
            u_r: 0.01,
            u_sp_proportionality: default_u_sp_proportionality(),
            e_c: 0.85,
            f_c: 0.2,
            g: 9.81,
            ..BallParams::default()
        },
        PrebuiltBallParams::SNOOKER_GENERIC => BallParams {
            m: 0.140,
            R: 0.02619375,
            u_s: 0.5,
            u_r: 0.01,
            u_sp_proportionality: default_u_sp_proportionality(),
            e_c: 0.85,
            f_c: 0.5,
            g: 9.81,
            ..BallParams::default()
        },
        PrebuiltBallParams::BILLIARD_GENERIC => BallParams {
            m: 0.210,
            R: 0.0615 / 2.0,
            u_s: 0.2,
            u_r: 0.01,
            u_sp_proportionality: default_u_sp_proportionality(),
            e_c: 0.85,
            f_c: 0.15,
            g: 9.81,
            ..BallParams::default()
        },
    }
}

/// `_default_map[game_type]`.
fn default_map(game_type: GameType) -> PrebuiltBallParams {
    match game_type {
        GameType::EIGHTBALL => PrebuiltBallParams::POOL_GENERIC,
        GameType::NINEBALL => PrebuiltBallParams::POOL_GENERIC,
        GameType::THREECUSHION => PrebuiltBallParams::BILLIARD_GENERIC,
        GameType::SNOOKER => PrebuiltBallParams::SNOOKER_GENERIC,
        GameType::SUMTOTHREE => PrebuiltBallParams::BILLIARD_GENERIC,
    }
}

/// The cattrs layout: the eleven fields in declaration order, each a float,
/// every key optional on reading; the validators run after the fields are
/// read and report as `ClassValidationError`. `u_sp` is a `cached_property`,
/// not a field, and is not written.
impl Structure for BallParams {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("m", &self.m)
            .field("R", &self.R)
            .field("u_s", &self.u_s)
            .field("u_r", &self.u_r)
            .field("u_sp_proportionality", &self.u_sp_proportionality)
            .field("u_b", &self.u_b)
            .field("e_b", &self.e_b)
            .field("e_t", &self.e_t)
            .field("e_c", &self.e_c)
            .field("f_c", &self.f_c)
            .field("g", &self.g)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let defaults = BallParams::default();
        let f = Fields::new("BallParams", v, fmt)?;
        let params = BallParams {
            m: f.opt("m", || defaults.m)?,
            R: f.opt("R", || defaults.R)?,
            u_s: f.opt("u_s", || defaults.u_s)?,
            u_r: f.opt("u_r", || defaults.u_r)?,
            u_sp_proportionality: f
                .opt("u_sp_proportionality", || defaults.u_sp_proportionality)?,
            u_b: f.opt("u_b", || defaults.u_b)?,
            e_b: f.opt("e_b", || defaults.e_b)?,
            e_t: f.opt("e_t", || defaults.e_t)?,
            e_c: f.opt("e_c", || defaults.e_c)?,
            f_c: f.opt("f_c", || defaults.f_c)?,
            g: f.opt("g", || defaults.g)?,
        };
        params.validate().map_err(|e| f.validation_error(e))?;
        Ok(params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_u_sp_proportionality_is_the_python_value() {
        assert_eq!(default_u_sp_proportionality(), 0.4444444444444444);
        assert_eq!(BallParams::default().u_sp(), 0.4444444444444444 * 0.028575);
    }

    #[test]
    fn validator_names_the_first_bad_field_with_python_repr() {
        let bad = BallParams {
            u_r: -1e-5,
            u_b: 0.0,
            ..BallParams::default()
        };
        let e = bad.validate().unwrap_err();
        assert_eq!(e.python_name(), "ValueError");
        assert_eq!(e.message(), "u_r must be positive, got -1e-05");
    }
}
