//! Port of pooltool/physics/resolve/ball_cushion/__init__.py
//!
//! Work package C21 (see `port/packages.md`).
//!
//! Models for ball-cushion collisions. The two Python registries
//! `ball_lcushion_models: dict[BallLCushionModel, type[BallLCushionCollisionStrategy]]`
//! and `ball_ccushion_models` are the enums [`BallLCushionStrategy`] and
//! [`BallCCushionStrategy`] (one variant per model, named like the Python class
//! and in registry order: Mathavan 2010, Han 2005, impulse frictional inelastic
//! 2D and 3D, Stronge compliant 2D and 3D, unrealistic; CONTRACT.md 2.7, 4.1),
//! plus [`ball_lcushion_models`], [`ball_ccushion_models`] and the functions
//! `default_for`. The enums combine the models of C15 and C16, which is why they
//! are written here (`port/types.md` C.10).
//!
//! `resolve(ball, cushion, inplace=True)` of every model is `make_kiss`
//! followed by `solve` (`CoreBallLCushionCollision.resolve`); the Mathavan
//! classes inherit it as well, so the enum builds it from
//! [`make_kiss_linear`] / [`make_kiss_circular`] and the model's own `solve`.

pub mod core;
pub mod han_2005;
pub mod impulse_frictional_inelastic;
pub mod mathavan_2010;
pub mod stronge_compliant;
pub mod unrealistic;

use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;

pub use self::core::{BallCCushionCollisionStrategy, BallLCushionCollisionStrategy};
pub use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};

use self::core::{
    CoreBallCCushionCollision, CoreBallLCushionCollision, make_kiss_circular, make_kiss_linear,
};
pub use self::han_2005::{Han2005Circular, Han2005Linear};
pub use self::impulse_frictional_inelastic::{
    ImpulseFrictionalInelasticCircular2D, ImpulseFrictionalInelasticCircular3D,
    ImpulseFrictionalInelasticLinear2D, ImpulseFrictionalInelasticLinear3D,
};
pub use self::mathavan_2010::{Mathavan2010Circular, Mathavan2010Linear};
pub use self::stronge_compliant::{
    StrongeCompliantCircular2D, StrongeCompliantCircular3D, StrongeCompliantLinear2D,
    StrongeCompliantLinear3D,
};
pub use self::unrealistic::{UnrealisticCircular, UnrealisticLinear};

/// Defines one cushion slot enum (linear or circular) with the same methods.
macro_rules! cushion_strategy {
    (
        $(#[$meta:meta])*
        $Strategy:ident, $Model:ident, $Cushion:ty, $make_kiss:ident,
        $Core:ident,
        [$Mathavan:ident, $Han:ident, $Imp2:ident, $Imp3:ident, $S2:ident, $S3:ident, $Unreal:ident]
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub enum $Strategy {
            $Mathavan($Mathavan),
            $Han($Han),
            $Imp2($Imp2),
            $Imp3($Imp3),
            $S2($S2),
            $S3($S3),
            $Unreal($Unreal),
        }

        impl $Strategy {
            /// The registry lookup `models[model]()`: the model with its class
            /// defaults (`omega_ratio = 1.7`, Mathavan `max_steps = 1000` and
            /// `delta_p = 0.001`, `restitution = False`).
            pub fn default_for(model: $Model) -> $Strategy {
                match model {
                    $Model::MATHAVAN_2010 => $Strategy::$Mathavan($Mathavan::default()),
                    $Model::HAN_2005 => $Strategy::$Han($Han::default()),
                    $Model::IMPULSE_FRICTIONAL_INELASTIC_2D => {
                        $Strategy::$Imp2($Imp2::default())
                    }
                    $Model::IMPULSE_FRICTIONAL_INELASTIC_3D => {
                        $Strategy::$Imp3($Imp3::default())
                    }
                    $Model::STRONGE_COMPLIANT_2D => $Strategy::$S2($S2::default()),
                    $Model::STRONGE_COMPLIANT_3D => $Strategy::$S3($S3::default()),
                    $Model::UNREALISTIC => $Strategy::$Unreal($Unreal::default()),
                }
            }

            /// The `model` field of the wrapped strategy.
            pub fn model(&self) -> $Model {
                match self {
                    $Strategy::$Mathavan(s) => s.model(),
                    $Strategy::$Han(s) => s.model(),
                    $Strategy::$Imp2(s) => s.model(),
                    $Strategy::$Imp3(s) => s.model(),
                    $Strategy::$S2(s) => s.model(),
                    $Strategy::$S3(s) => s.model(),
                    $Strategy::$Unreal(s) => s.model(),
                }
            }

            /// The `dim` field of the wrapped strategy.
            pub fn dim(&self) -> Dim {
                match self {
                    $Strategy::$Mathavan(s) => s.dim(),
                    $Strategy::$Han(s) => s.dim(),
                    $Strategy::$Imp2(s) => s.dim(),
                    $Strategy::$Imp3(s) => s.dim(),
                    $Strategy::$S2(s) => s.dim(),
                    $Strategy::$S3(s) => s.dim(),
                    $Strategy::$Unreal(s) => s.dim(),
                }
            }

            /// Resolve the collision math on the ball as it is (no
            /// `make_kiss`).
            pub fn solve(&self, ball: &mut Ball, cushion: &$Cushion) -> Result<()> {
                match self {
                    $Strategy::$Mathavan(s) => s.solve(ball, cushion),
                    $Strategy::$Han(s) => $Core::solve(s, ball, cushion),
                    $Strategy::$Imp2(s) => $Core::solve(s, ball, cushion),
                    $Strategy::$Imp3(s) => $Core::solve(s, ball, cushion),
                    $Strategy::$S2(s) => $Core::solve(s, ball, cushion),
                    $Strategy::$S3(s) => $Core::solve(s, ball, cushion),
                    $Strategy::$Unreal(s) => $Core::solve(s, ball, cushion),
                }
            }

            /// Translate the ball along its velocity so it nearly touches the
            /// cushion (the `make_kiss` of the base class; no model overrides
            /// it).
            pub fn make_kiss(&self, ball: &mut Ball, cushion: &$Cushion) -> Result<()> {
                $make_kiss(ball, cushion)
            }

            /// `resolve(ball, cushion, inplace=True)`: `make_kiss`, then
            /// `solve`.
            pub fn resolve(&self, ball: &mut Ball, cushion: &$Cushion) -> Result<()> {
                self.make_kiss(ball, cushion)?;
                self.solve(ball, cushion)
            }
        }
    };
}

cushion_strategy! {
    /// The ball-linear cushion slot of a `Resolver`: one of the registered
    /// collision models.
    BallLCushionStrategy, BallLCushionModel, LinearCushionSegment, make_kiss_linear,
    CoreBallLCushionCollision,
    [
        Mathavan2010Linear, Han2005Linear, ImpulseFrictionalInelasticLinear2D,
        ImpulseFrictionalInelasticLinear3D, StrongeCompliantLinear2D,
        StrongeCompliantLinear3D, UnrealisticLinear
    ]
}

cushion_strategy! {
    /// The ball-circular cushion slot of a `Resolver`: one of the registered
    /// collision models.
    BallCCushionStrategy, BallCCushionModel, CircularCushionSegment, make_kiss_circular,
    CoreBallCCushionCollision,
    [
        Mathavan2010Circular, Han2005Circular, ImpulseFrictionalInelasticCircular2D,
        ImpulseFrictionalInelasticCircular3D, StrongeCompliantCircular2D,
        StrongeCompliantCircular3D, UnrealisticCircular
    ]
}

/// `ball_lcushion_models`: the registry keys in registry order. Build a strategy
/// with [`BallLCushionStrategy::default_for`].
pub fn ball_lcushion_models() -> &'static [BallLCushionModel] {
    &[
        BallLCushionModel::MATHAVAN_2010,
        BallLCushionModel::HAN_2005,
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D,
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D,
        BallLCushionModel::STRONGE_COMPLIANT_2D,
        BallLCushionModel::STRONGE_COMPLIANT_3D,
        BallLCushionModel::UNREALISTIC,
    ]
}

/// `ball_ccushion_models`: the registry keys in registry order. Build a strategy
/// with [`BallCCushionStrategy::default_for`].
pub fn ball_ccushion_models() -> &'static [BallCCushionModel] {
    &[
        BallCCushionModel::MATHAVAN_2010,
        BallCCushionModel::HAN_2005,
        BallCCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D,
        BallCCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D,
        BallCCushionModel::STRONGE_COMPLIANT_2D,
        BallCCushionModel::STRONGE_COMPLIANT_3D,
        BallCCushionModel::UNREALISTIC,
    ]
}
