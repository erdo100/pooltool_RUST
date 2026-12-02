//! Port of pooltool/physics/resolve/serialize.py
//!
//! Work package C21 (see `port/packages.md`).
//!
//! The hooks that let a `Resolver` be written to and read from a file.
//!
//! Upstream builds `_model_map`, the map from every strategy slot type
//! (`BallBallCollisionStrategy`, `BallLCushionCollisionStrategy`, ...) to the
//! registry of the slot, and registers on the YAML and JSON converters
//!
//! * a structure hook for each slot type that reads the `model` key of the map
//!   and structures the map as the registered class
//!   (`_disambiguate_model_structuring_yaml` / `_json`), and
//! * an unstructure hook for each model class that writes every attrs field,
//!   `init=False` fields (`model`, `dim`) included
//!   (`make_dict_unstructure_fn(.., _cattrs_include_init_false=True)`).
//!
//! In the port the converters are the [`Structure`] implementations of the
//! types themselves (CONTRACT.md 6, `serialize::convert`), so this file holds
//! those implementations for the models and slots that no other package owns:
//!
//! * the slot enums [`BallBallStrategy`], [`BallBallFrictionStrategy`],
//!   [`BallLCushionStrategy`], [`BallCCushionStrategy`] and
//!   [`BallTransitionStrategy`] (the other four slots are written by C17 next
//!   to their models, with the same dispatch), and
//! * the ball-ball, friction, cushion and transition model structs (their
//!   packages C14 to C16 only define the physics).
//!
//! Every model writes the map `{<init fields>.., "model": .., "dim": ..}` in
//! the field order of the Python class; reading takes the init fields (a
//! missing key falls back to the attrs default) and ignores `model` and `dim`
//! (they are `init=False`, a file cannot set them). A slot map is dispatched on
//! its `model` value: a missing key is `KeyError('model')`, a value that is not
//! in the registry of the slot is `KeyError`, as upstream.
//!
//! The hooks exist for YAML and JSON only. For msgpack, cattrs falls back to
//! its defaults: the maps carry no `model` and `dim` and a file cannot be read
//! back (`StructureHandlerNotFoundError`); see `resolver.rs`.

use crate::error::{Error, Result};
use crate::physics::resolve::ball_ball::friction::{
    AlciatoreBallBallFriction, AverageBallBallFriction, BallBallFrictionModel,
    BallBallFrictionStrategy,
};
use crate::physics::resolve::ball_ball::{
    BallBallCollisionStrategy, BallBallStrategy, FrictionalInelastic2D, FrictionalInelastic3D,
    FrictionalMathavan, FrictionlessElastic,
};
use crate::physics::resolve::ball_cushion::{
    BallCCushionCollisionStrategy, BallCCushionModel, BallCCushionStrategy,
    BallLCushionCollisionStrategy, BallLCushionModel, BallLCushionStrategy, Han2005Circular,
    Han2005Linear, ImpulseFrictionalInelasticCircular2D, ImpulseFrictionalInelasticCircular3D,
    ImpulseFrictionalInelasticLinear2D, ImpulseFrictionalInelasticLinear3D, Mathavan2010Circular,
    Mathavan2010Linear, StrongeCompliantCircular2D, StrongeCompliantCircular3D,
    StrongeCompliantLinear2D, StrongeCompliantLinear3D, UnrealisticCircular, UnrealisticLinear,
};
use crate::physics::resolve::models::BallBallModel;
use crate::physics::resolve::transition::{
    BallTransitionModel, BallTransitionStrategy, CanonicalTransition,
};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// `register_serialize_hooks()`.
///
/// Upstream registers its hooks on the global converters when
/// `physics.resolve.resolver` is imported. The hooks of the port are the
/// [`Structure`] implementations of this file and of the model files, always
/// in place, so there is nothing to register; the function exists to keep the
/// name of the original.
pub fn register_serialize_hooks() {}

/// `v["model"]` of the disambiguation hooks: the model value of a slot map.
///
/// Errors: `TypeError` when `v` is not a dict (Python subscripts it),
/// `KeyError('model')` when the key is missing, `KeyError` for a value that is
/// not a string (no registry holds such a key), `TypeError` for an unhashable
/// value (a list or a dict).
pub fn _model_key(v: &Value) -> Result<&str> {
    match v {
        Value::Map(map) => match map.get("model") {
            None => Err(Error::Key("'model'".into())),
            Some(Value::Str(s)) => Ok(s.as_str()),
            Some(Value::List(_)) => Err(Error::Type("unhashable type: 'list'".into())),
            Some(Value::Map(_)) => Err(Error::Type("unhashable type: 'dict'".into())),
            Some(other) => Err(Error::Key(crate::serialize::describe(other))),
        },
        other => Err(Error::Type(format!(
            "'{}' object is not subscriptable",
            other.type_name()
        ))),
    }
}

/// The `KeyError` of `_model_map[t][v["model"]]` for a value that is no key of
/// the registry.
pub fn _unknown_model(model: &str) -> Error {
    Error::Key(format!("'{model}'"))
}

/// Structure and unstructure of a model class: the init fields (with their
/// attrs defaults), then `model`, then `dim` (`dim` only for the arm that names
/// it).
macro_rules! model_structure {
    ($ty:ident, dim, [$( $name:ident : $T:ty = $default:expr ),*]) => {
        /// The map `{<init fields>.., "model": .., "dim": ..}` (`model` and
        /// `dim` are `init=False`: written by the resolver hooks, ignored when
        /// reading).
        impl Structure for $ty {
            fn unstructure(&self, fmt: SerializeFormat) -> Value {
                MapBuilder::new(fmt)
                    $( .field(stringify!($name), &self.$name) )*
                    .raw("model", Value::Str(self.model().value().to_string()))
                    .raw("dim", Value::Str(self.dim().value().to_string()))
                    .build()
            }

            fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
                let f = Fields::new(stringify!($ty), v, fmt)?;
                let _ = &f;
                Ok($ty {
                    $( $name: f.opt::<$T>(stringify!($name), || $default)? ),*
                })
            }
        }
    };
    ($ty:ident, no_dim, [$( $name:ident : $T:ty = $default:expr ),*]) => {
        /// The map `{<init fields>.., "model": ..}` (`model` is `init=False`:
        /// written by the resolver hooks, ignored when reading).
        impl Structure for $ty {
            fn unstructure(&self, fmt: SerializeFormat) -> Value {
                MapBuilder::new(fmt)
                    $( .field(stringify!($name), &self.$name) )*
                    .raw("model", Value::Str(self.model().value().to_string()))
                    .build()
            }

            fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
                let f = Fields::new(stringify!($ty), v, fmt)?;
                let _ = &f;
                Ok($ty {
                    $( $name: f.opt::<$T>(stringify!($name), || $default)? ),*
                })
            }
        }
    };
}

// ---------------------------------------------------------------------------
// Ball-ball friction (nested in the ball-ball models)
// ---------------------------------------------------------------------------

model_structure!(
    AlciatoreBallBallFriction,
    no_dim,
    [
        a: f64 = 9.951e-3,
        b: f64 = 0.108,
        c: f64 = 1.088
    ]
);
model_structure!(AverageBallBallFriction, no_dim, []);

/// Dispatch on the `model` key of the map (`ball_ball_friction_models`).
impl Structure for BallBallFrictionStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            BallBallFrictionStrategy::Average(s) => s.unstructure(fmt),
            BallBallFrictionStrategy::Alciatore(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = _model_key(v)?;
        match BallBallFrictionModel::from_value(model) {
            Ok(BallBallFrictionModel::AVERAGE) => Ok(BallBallFrictionStrategy::Average(
                AverageBallBallFriction::structure(v, fmt)?,
            )),
            Ok(BallBallFrictionModel::ALCIATORE) => Ok(BallBallFrictionStrategy::Alciatore(
                AlciatoreBallBallFriction::structure(v, fmt)?,
            )),
            Err(_) => Err(_unknown_model(model)),
        }
    }
}

// ---------------------------------------------------------------------------
// Ball-ball
// ---------------------------------------------------------------------------

model_structure!(FrictionlessElastic, dim, []);
model_structure!(
    FrictionalMathavan,
    dim,
    [
        friction: BallBallFrictionStrategy = BallBallFrictionStrategy::default(),
        num_iterations: i64 = 1000
    ]
);
model_structure!(
    FrictionalInelastic2D,
    dim,
    [friction: BallBallFrictionStrategy = BallBallFrictionStrategy::default()]
);
model_structure!(
    FrictionalInelastic3D,
    dim,
    [friction: BallBallFrictionStrategy = BallBallFrictionStrategy::default()]
);

/// Dispatch on the `model` key of the map (`ball_ball_models`).
impl Structure for BallBallStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            BallBallStrategy::FrictionlessElastic(s) => s.unstructure(fmt),
            BallBallStrategy::FrictionalMathavan(s) => s.unstructure(fmt),
            BallBallStrategy::FrictionalInelastic2D(s) => s.unstructure(fmt),
            BallBallStrategy::FrictionalInelastic3D(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = _model_key(v)?;
        match BallBallModel::from_value(model) {
            Ok(BallBallModel::FRICTIONLESS_ELASTIC) => Ok(BallBallStrategy::FrictionlessElastic(
                FrictionlessElastic::structure(v, fmt)?,
            )),
            Ok(BallBallModel::FRICTIONAL_MATHAVAN) => Ok(BallBallStrategy::FrictionalMathavan(
                FrictionalMathavan::structure(v, fmt)?,
            )),
            Ok(BallBallModel::FRICTIONAL_INELASTIC_2D) => Ok(
                BallBallStrategy::FrictionalInelastic2D(FrictionalInelastic2D::structure(v, fmt)?),
            ),
            Ok(BallBallModel::FRICTIONAL_INELASTIC_3D) => Ok(
                BallBallStrategy::FrictionalInelastic3D(FrictionalInelastic3D::structure(v, fmt)?),
            ),
            Err(_) => Err(_unknown_model(model)),
        }
    }
}

// ---------------------------------------------------------------------------
// Ball-cushion
// ---------------------------------------------------------------------------

model_structure!(
    Mathavan2010Linear,
    dim,
    [max_steps: i64 = 1000, delta_p: f64 = 0.001]
);
model_structure!(
    Mathavan2010Circular,
    dim,
    [max_steps: i64 = 1000, delta_p: f64 = 0.001]
);
model_structure!(Han2005Linear, dim, []);
model_structure!(Han2005Circular, dim, []);
model_structure!(ImpulseFrictionalInelasticLinear2D, dim, []);
model_structure!(ImpulseFrictionalInelasticCircular2D, dim, []);
model_structure!(ImpulseFrictionalInelasticLinear3D, dim, []);
model_structure!(ImpulseFrictionalInelasticCircular3D, dim, []);
model_structure!(StrongeCompliantLinear2D, dim, [omega_ratio: f64 = 1.7]);
model_structure!(StrongeCompliantCircular2D, dim, [omega_ratio: f64 = 1.7]);
model_structure!(StrongeCompliantLinear3D, dim, [omega_ratio: f64 = 1.7]);
model_structure!(StrongeCompliantCircular3D, dim, [omega_ratio: f64 = 1.7]);
model_structure!(UnrealisticLinear, dim, [restitution: bool = false]);
model_structure!(UnrealisticCircular, dim, [restitution: bool = false]);

/// The `Structure` of a cushion slot enum: dispatch on the `model` key.
macro_rules! cushion_slot_structure {
    (
        $Strategy:ident, $Model:ident,
        [$Mathavan:ident, $Han:ident, $Imp2:ident, $Imp3:ident, $S2:ident, $S3:ident, $Unreal:ident]
    ) => {
        /// Dispatch on the `model` key of the map (the cushion registry).
        impl Structure for $Strategy {
            fn unstructure(&self, fmt: SerializeFormat) -> Value {
                match self {
                    $Strategy::$Mathavan(s) => s.unstructure(fmt),
                    $Strategy::$Han(s) => s.unstructure(fmt),
                    $Strategy::$Imp2(s) => s.unstructure(fmt),
                    $Strategy::$Imp3(s) => s.unstructure(fmt),
                    $Strategy::$S2(s) => s.unstructure(fmt),
                    $Strategy::$S3(s) => s.unstructure(fmt),
                    $Strategy::$Unreal(s) => s.unstructure(fmt),
                }
            }

            fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
                let model = _model_key(v)?;
                match $Model::from_value(model) {
                    Ok($Model::MATHAVAN_2010) => {
                        Ok($Strategy::$Mathavan($Mathavan::structure(v, fmt)?))
                    }
                    Ok($Model::HAN_2005) => Ok($Strategy::$Han($Han::structure(v, fmt)?)),
                    Ok($Model::IMPULSE_FRICTIONAL_INELASTIC_2D) => {
                        Ok($Strategy::$Imp2($Imp2::structure(v, fmt)?))
                    }
                    Ok($Model::IMPULSE_FRICTIONAL_INELASTIC_3D) => {
                        Ok($Strategy::$Imp3($Imp3::structure(v, fmt)?))
                    }
                    Ok($Model::STRONGE_COMPLIANT_2D) => {
                        Ok($Strategy::$S2($S2::structure(v, fmt)?))
                    }
                    Ok($Model::STRONGE_COMPLIANT_3D) => {
                        Ok($Strategy::$S3($S3::structure(v, fmt)?))
                    }
                    Ok($Model::UNREALISTIC) => {
                        Ok($Strategy::$Unreal($Unreal::structure(v, fmt)?))
                    }
                    Err(_) => Err(_unknown_model(model)),
                }
            }
        }
    };
}

cushion_slot_structure!(
    BallLCushionStrategy,
    BallLCushionModel,
    [
        Mathavan2010Linear,
        Han2005Linear,
        ImpulseFrictionalInelasticLinear2D,
        ImpulseFrictionalInelasticLinear3D,
        StrongeCompliantLinear2D,
        StrongeCompliantLinear3D,
        UnrealisticLinear
    ]
);

cushion_slot_structure!(
    BallCCushionStrategy,
    BallCCushionModel,
    [
        Mathavan2010Circular,
        Han2005Circular,
        ImpulseFrictionalInelasticCircular2D,
        ImpulseFrictionalInelasticCircular3D,
        StrongeCompliantCircular2D,
        StrongeCompliantCircular3D,
        UnrealisticCircular
    ]
);

// ---------------------------------------------------------------------------
// Transition
// ---------------------------------------------------------------------------

model_structure!(CanonicalTransition, dim, []);

/// Dispatch on the `model` key of the map (`ball_transition_models`).
impl Structure for BallTransitionStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            BallTransitionStrategy::Canonical(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = _model_key(v)?;
        match BallTransitionModel::from_value(model) {
            Ok(BallTransitionModel::CANONICAL) => Ok(BallTransitionStrategy::Canonical(
                CanonicalTransition::structure(v, fmt)?,
            )),
            Err(_) => Err(_unknown_model(model)),
        }
    }
}
