//! Port of pooltool/evolution/engine.py
//!
//! Work package C22 (see `port/packages.md`).
//!
//! The simulation engine of pooltool.

use crate::error::{Error, Result};
use crate::evolution::event_based::detect::detector::EventDetector;
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::Resolver;
use crate::physics::resolve::ball_ball::BallBallCollisionStrategy;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// A bundle of physics strategies used by the simulator.
///
/// Holds the resolver (pluggable per-event-type collision strategies) and the detector.
/// The simulator is handed an instance and routes work to its components.
///
/// Attributes:
/// - `is_3d`: Whether the simulation supports the airborne motion state and
///   ball-table events. Validated at construction against the
///   dimensionality capability (`dim`) of every bundled strategy in
///   `resolver`.
/// - `resolver`: Pluggable bundle of event-resolution strategies. Each strategy
///   declares a `Dim` capability (except `ball_table` and `ball_off_table`).
/// - `detector`: Canonical event detector. Not constructor-passable: built from
///   `is_3d` automatically.
///
/// Quirk Q-Y1: the default resolver of [`SimulationEngine::new`] is always the 2D
/// one (`Resolver.default()`), so `SimulationEngine::new(true, None)` fails the
/// dimensionality validation.
///
/// `PartialEq` is attrs' `__eq__` over the three fields.
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationEngine {
    pub is_3d: bool,
    pub resolver: Resolver,
    pub detector: EventDetector,
}

/// The name of the strategy class of a model (`type(strategy).__name__`), by
/// slot and `model` value.
fn class_name(slot: &str, model: &str) -> &'static str {
    match (slot, model) {
        ("ball_ball", "frictionless_elastic") => "FrictionlessElastic",
        ("ball_ball", "frictional_mathavan") => "FrictionalMathavan",
        ("ball_ball", "frictional_inelastic_2d") => "FrictionalInelastic2D",
        ("ball_ball", "frictional_inelastic_3d") => "FrictionalInelastic3D",
        ("ball_linear_cushion", "mathavan_2010") => "Mathavan2010Linear",
        ("ball_linear_cushion", "han_2005") => "Han2005Linear",
        ("ball_linear_cushion", "impulse_frictional_inelastic_2d") => {
            "ImpulseFrictionalInelasticLinear2D"
        }
        ("ball_linear_cushion", "impulse_frictional_inelastic_3d") => {
            "ImpulseFrictionalInelasticLinear3D"
        }
        ("ball_linear_cushion", "stronge_compliant_2d") => "StrongeCompliantLinear2D",
        ("ball_linear_cushion", "stronge_compliant_3d") => "StrongeCompliantLinear3D",
        ("ball_linear_cushion", "unrealistic") => "UnrealisticLinear",
        ("ball_circular_cushion", "mathavan_2010") => "Mathavan2010Circular",
        ("ball_circular_cushion", "han_2005") => "Han2005Circular",
        ("ball_circular_cushion", "impulse_frictional_inelastic_2d") => {
            "ImpulseFrictionalInelasticCircular2D"
        }
        ("ball_circular_cushion", "impulse_frictional_inelastic_3d") => {
            "ImpulseFrictionalInelasticCircular3D"
        }
        ("ball_circular_cushion", "stronge_compliant_2d") => "StrongeCompliantCircular2D",
        ("ball_circular_cushion", "stronge_compliant_3d") => "StrongeCompliantCircular3D",
        ("ball_circular_cushion", "unrealistic") => "UnrealisticCircular",
        ("ball_pocket", "canonical") => "CanonicalBallPocket",
        ("stick_ball", "instantaneous_point_2d") => "InstantaneousPoint2D",
        ("stick_ball", "instantaneous_point_3d") => "InstantaneousPoint3D",
        ("transition", "canonical") => "CanonicalTransition",
        _ => "object",
    }
}

impl SimulationEngine {
    /// `SimulationEngine(is_3d=is_3d, resolver=resolver)`: `None` for the
    /// resolver is the attrs default factory, `Resolver.default()` (the 2D
    /// resolver YAML of the config directory, written when missing).
    ///
    /// Errors: those of `Resolver.default()`; `ValueError` from
    /// [`SimulationEngine::_validate_dimensionality`].
    pub fn new(is_3d: bool, resolver: Option<Resolver>) -> Result<SimulationEngine> {
        let resolver = match resolver {
            Some(resolver) => resolver,
            None => Resolver::default(false)?,
        };
        let engine = SimulationEngine {
            is_3d,
            resolver,
            detector: EventDetector::new(is_3d),
        };
        engine.__attrs_post_init__()?;
        Ok(engine)
    }

    /// `SimulationEngine()`: the 2D engine with the default resolver.
    pub fn default_engine() -> Result<SimulationEngine> {
        SimulationEngine::new(false, None)
    }

    /// `__attrs_post_init__`.
    pub fn __attrs_post_init__(&self) -> Result<()> {
        self._validate_dimensionality()
    }

    /// Check the `dim` of every strategy of the resolver, in field order,
    /// except the slots of `SKIP_DIMENSION` (`ball_table`, `ball_off_table`),
    /// which carry no `dim`. The nested friction strategy of ball-ball models
    /// is not a field of the resolver and is not checked.
    ///
    /// Errors: `ValueError` ("Resolver.{slot} ({class}) has dim={dim},
    /// incompatible with is_3d={is_3d}; expected {required} or both") for the
    /// first strategy whose `dim` is neither the required one nor `both`.
    /// (Python's `AttributeError` for a strategy without `dim` cannot occur:
    /// every slot enum has one.)
    pub fn _validate_dimensionality(&self) -> Result<()> {
        let required = if self.is_3d { Dim::THREE } else { Dim::TWO };
        let r = &self.resolver;

        // (slot name, model value, dim) in the field order of `Resolver`
        let slots: [(&str, &str, Dim); 6] = [
            (
                "ball_ball",
                r.ball_ball.model().value(),
                BallBallCollisionStrategy::dim(&r.ball_ball),
            ),
            (
                "ball_linear_cushion",
                r.ball_linear_cushion.model().value(),
                r.ball_linear_cushion.dim(),
            ),
            (
                "ball_circular_cushion",
                r.ball_circular_cushion.model().value(),
                r.ball_circular_cushion.dim(),
            ),
            (
                "ball_pocket",
                r.ball_pocket.model().value(),
                r.ball_pocket.dim(),
            ),
            (
                "stick_ball",
                r.stick_ball.model().value(),
                r.stick_ball.dim(),
            ),
            (
                "transition",
                r.transition.model().value(),
                r.transition.dim(),
            ),
        ];

        for (slot, model, dim) in slots {
            if dim != required && dim != Dim::BOTH {
                return Err(Error::Value(format!(
                    "Resolver.{slot} ({}) has dim={}, incompatible with is_3d={}; \
                     expected {} or {}",
                    class_name(slot, model),
                    dim,
                    if self.is_3d { "True" } else { "False" },
                    required,
                    Dim::BOTH,
                )));
            }
        }
        Ok(())
    }
}

/// The layout of the cattrs converter: `{"is_3d", "resolver"}`; `detector`
/// is `init=False` and not written. Reading builds the engine through its
/// constructor (so the validation runs; a failure is a
/// `ClassValidationError`); a missing `resolver` is the attrs default
/// factory.
impl Structure for SimulationEngine {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("is_3d", &self.is_3d)
            .field("resolver", &self.resolver)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("SimulationEngine", v, fmt)?;
        let is_3d: bool = f.opt("is_3d", || false)?;
        let resolver: Option<Resolver> = if f.has("resolver") {
            Some(f.req("resolver")?)
        } else {
            None
        };
        SimulationEngine::new(is_3d, resolver).map_err(|e| f.validation_error(e))
    }
}
