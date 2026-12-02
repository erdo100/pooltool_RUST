//! Port of pooltool/physics/resolve/stick_ball/instantaneous_point/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! # Mapping of the Python semantics
//!
//! `cue_strike` is plain Python on `np.float64` values taken from the array `Q`
//! (`a, c, b = Q[:]`): `a**2` is `pow(a, 2.0)` and a division by zero gives
//! inf or NaN, except the divisions of two Python floats (`m / M` raises
//! `ZeroDivisionError` for `M == 0`) and the powers of Python floats (`R**2`
//! raises `OverflowError` when it overflows). `solve` reads the cue and ball
//! fields, which are Python floats: `cue.a**2` and `cue.b**2` are
//! `pow` with the overflow check, and `get_squirt_angle` raises as documented
//! there. `np.cos`/`np.sin`/`np.sqrt`/`np.arctan2` are the C library's.

use std::f64::consts::PI;

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::objects::cue::datatypes::Cue;
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::models::StickBallModel;
use crate::physics::resolve::stick_ball::core::{
    CoreStickBallCollision, StickBallCollisionStrategy,
};
use crate::physics::resolve::stick_ball::squirt::get_squirt_angle;
use crate::physics::utils::final_ball_motion_state;
use crate::ptmath::utils::coordinate_rotation;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// `x**2` of a Python float: `pow(x, 2.0)`, `OverflowError` when it overflows.
fn py_pow2(x: f64) -> Result<f64> {
    let y = x.powf(2.0);
    if y.is_infinite() && x.is_finite() {
        return Err(Error::Overflow(
            "(34, 'Numerical result out of range')".into(),
        ));
    }
    Ok(y)
}

/// Strike a ball
///
/// ```text
///                               , - ~  ,
///     ◎───────────◎         , '          ' ,
///     │           │       ,             ◎    ,
///     │      /    │      ,              │     ,
///     │     /     │     ,               │ b    ,
///     ◎    / phi  ◎     ,           ────┘      ,
///     │   /___    │     ,            -a        ,
///     │           │      ,                    ,
///     │           │       ,                  ,
///     ◎───────────◎         ,               '
///       foot rail             ' - , _ , -
///                      ______________________________
///                               playing surface
/// ```
///
/// In legacy versions of the model, the contact point was described by two normalized
/// parameters, (a, b), where:
///
/// - a: Horizontal (side) offset from the ball's center (with -1 corresponding to
///   the rightmost contact and +1 to the leftmost).
/// - b: Vertical (top/bottom) offset from the ball's center (with -1 corresponding
///   to the bottom- most contact and +1 to the topmost).
///
/// However, when the cue tip is modeled with a nonzero radius, the cue's tip center
/// does not coincide with the actual contact point on the ball's surface. To account
/// for the finite cue tip radius, the effective contact point Q is derived from (a, b)
/// by scaling:
///
/// ```text
/// Q = (a, b) / (1 + tip_radius/R)
/// ```
///
/// Args:
/// - `m`: ball mass
/// - `M`: cue mass
/// - `R`: ball radius
/// - `V0`: What initial velocity does the cue strike the ball?
/// - `phi`: The direction you strike the ball in relation to the bottom cushion
///   (degrees)
/// - `theta`: How elevated is the cue from the playing surface, in degrees?
/// - `Q`: The contact point `[a, c, b]` on the ball's surface where the cue makes
///   contact (see above).
///
/// Returns the velocity and angular velocity in the table frame.
///
/// Errors: `ZeroDivisionError` for `M == 0`, `OverflowError` when `R**2`
/// overflows.
pub fn cue_strike(
    m: f64,
    M: f64,
    R: f64,
    V0: f64,
    phi: f64,
    theta: f64,
    Q: [f64; 3],
) -> Result<([f64; 3], [f64; 3])> {
    let phi = phi * (PI / 180.0);
    let theta = theta * (PI / 180.0);

    // Moment of inertia over mass
    let I_m = 2.0 / 5.0 * py_pow2(R)?;

    let [a, c, b] = Q;

    let numerator = 2.0 * V0;
    let temp = a.powf(2.0) + (b * theta.cos()).powf(2.0) + (c * theta.sin()).powf(2.0)
        - 2.0 * b * c * theta.cos() * theta.sin();
    if M == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".into()));
    }
    let denominator = 1.0 + m / M + temp / I_m;
    let v = numerator / denominator;

    let v_B = [-v * 0.0, -v * theta.cos(), -v * theta.sin()];

    let vec_x = -c * theta.sin() + b * theta.cos();
    let vec_y = a * theta.sin();
    let vec_z = -a * theta.cos();

    let vec = [vec_x, vec_y, vec_z];
    let w_B = [v / I_m * vec[0], v / I_m * vec[1], v / I_m * vec[2]];

    // Rotate to table reference
    let rot_angle = phi + PI / 2.0;
    let v_T = coordinate_rotation(&v_B, rot_angle);
    let w_T = coordinate_rotation(&w_B, rot_angle);

    Ok((v_T, w_T))
}

/// The body of `InstantaneousPoint3D.solve`, shared with the 2D model.
fn solve_3d(english_throttle: f64, squirt_throttle: f64, cue: &Cue, ball: &mut Ball) -> Result<()> {
    // Transform contact point Q from cue frame to ball frame
    // ball_Q represents the point Q_cue after a passive coordinate frame rotation by theta around the x-axis
    // cue_Q = [cue_a, cue_c, cue_b]
    // ball_Q = [ball_a, ball_c, ball_b]
    // FIXME: use a common rotation function
    let theta_rad = cue.theta * PI / 180.0;
    let cue_c = (1.0 - py_pow2(cue.a)? - py_pow2(cue.b)?).sqrt();
    let ball_a = cue.a;
    let ball_c = theta_rad.cos() * cue_c - theta_rad.sin() * cue.b;
    let ball_b = theta_rad.sin() * cue_c + theta_rad.cos() * cue.b;

    let R = ball.params.R;
    let (v, w) = cue_strike(
        ball.params.m,
        cue.specs.M,
        R,
        cue.V0,
        cue.phi,
        cue.theta,
        [R * ball_a, R * ball_c, R * ball_b],
    )?;

    let alpha = get_squirt_angle(ball.params.m, cue.specs.end_mass, ball_a, squirt_throttle)?;
    let v = coordinate_rotation(&v, alpha);

    let rvw = [
        ball.state.rvw[0],
        v,
        [
            w[0] * english_throttle,
            w[1] * english_throttle,
            w[2] * english_throttle,
        ],
    ];
    let s = final_ball_motion_state(&rvw, R);

    ball.state = BallState::new(rvw, s, 0.0);

    Ok(())
}

/// Instantaneous and point-like stick-ball interaction
///
/// This collision assumes the stick-ball interaction is instantaneous and point-like.
///
/// Note:
/// - A derivation of this model can be found in Dr. Dave Billiard's technical proof
///   A-30 (<https://billiards.colostate.edu/technical_proofs/new/TP_A-30.pdf>)
///
/// Additionally, a deflection (squirt) angle is calculated via
/// [`crate::physics::resolve::stick_ball::squirt`]).
#[derive(Debug, Clone, PartialEq)]
pub struct InstantaneousPoint3D {
    /// This modulates the amount of spin that is generated from a cue strike, where
    /// `english_throttle < 1` produces less spin than the model's default, and
    /// `english_throttle > 1` produces more.
    pub english_throttle: f64,
    /// Scales the squirt angle (0.0 turns squirt off).
    pub squirt_throttle: f64,
}

impl Default for InstantaneousPoint3D {
    /// `InstantaneousPoint3D()`: both throttles 1.0.
    fn default() -> Self {
        InstantaneousPoint3D {
            english_throttle: 1.0,
            squirt_throttle: 1.0,
        }
    }
}

impl InstantaneousPoint3D {
    /// `InstantaneousPoint3D(english_throttle, squirt_throttle)`.
    pub fn new(english_throttle: f64, squirt_throttle: f64) -> Self {
        InstantaneousPoint3D {
            english_throttle,
            squirt_throttle,
        }
    }

    /// The `model` field (`init=False`).
    pub fn model(&self) -> StickBallModel {
        StickBallModel::INSTANTANEOUS_POINT_3D
    }

    /// The `dim` field (`init=False`).
    pub fn dim(&self) -> Dim {
        Dim::THREE
    }
}

impl CoreStickBallCollision for InstantaneousPoint3D {
    /// Strike the ball: new state with `t = 0` (`BallState(rvw, s)`).
    fn solve(&self, cue: &Cue, ball: &mut Ball) -> Result<()> {
        solve_3d(self.english_throttle, self.squirt_throttle, cue, ball)
    }
}

impl StickBallCollisionStrategy for InstantaneousPoint3D {
    fn model(&self) -> StickBallModel {
        InstantaneousPoint3D::model(self)
    }

    fn dim(&self) -> Dim {
        InstantaneousPoint3D::dim(self)
    }
}

/// Instantaneous and point-like stick-ball interaction (2D)
///
/// For details see [`InstantaneousPoint3D`]. Python subclasses the 3D model; the
/// fields are the same here and `solve` zeroes the vertical velocity afterwards.
#[derive(Debug, Clone, PartialEq)]
pub struct InstantaneousPoint2D {
    /// See [`InstantaneousPoint3D::english_throttle`].
    pub english_throttle: f64,
    /// See [`InstantaneousPoint3D::squirt_throttle`].
    pub squirt_throttle: f64,
}

impl Default for InstantaneousPoint2D {
    /// `InstantaneousPoint2D()`: both throttles 1.0.
    fn default() -> Self {
        InstantaneousPoint2D {
            english_throttle: 1.0,
            squirt_throttle: 1.0,
        }
    }
}

impl InstantaneousPoint2D {
    /// `InstantaneousPoint2D(english_throttle, squirt_throttle)`.
    pub fn new(english_throttle: f64, squirt_throttle: f64) -> Self {
        InstantaneousPoint2D {
            english_throttle,
            squirt_throttle,
        }
    }

    /// The `model` field (`init=False`).
    pub fn model(&self) -> StickBallModel {
        StickBallModel::INSTANTANEOUS_POINT_2D
    }

    /// The `dim` field (`init=False`).
    pub fn dim(&self) -> Dim {
        Dim::BOTH
    }
}

impl CoreStickBallCollision for InstantaneousPoint2D {
    /// The 3D strike with `v_z` set to zero afterwards; the motion state is
    /// classified again. The new state has `t = 0`.
    fn solve(&self, cue: &Cue, ball: &mut Ball) -> Result<()> {
        solve_3d(self.english_throttle, self.squirt_throttle, cue, ball)?;
        ball.state.rvw[1][2] = 0.0;
        ball.state.s = final_ball_motion_state(&ball.state.rvw, ball.params.R);
        Ok(())
    }
}

impl StickBallCollisionStrategy for InstantaneousPoint2D {
    fn model(&self) -> StickBallModel {
        InstantaneousPoint2D::model(self)
    }

    fn dim(&self) -> Dim {
        InstantaneousPoint2D::dim(self)
    }
}

macro_rules! throttle_structure {
    ($ty:ident) => {
        /// `{"english_throttle": .., "squirt_throttle": .., "model": .., "dim": ..}`
        /// (`model` and `dim` are `init=False`, written by the resolver YAML
        /// hooks, ignored when reading).
        impl Structure for $ty {
            fn unstructure(&self, fmt: SerializeFormat) -> Value {
                MapBuilder::new(fmt)
                    .field("english_throttle", &self.english_throttle)
                    .field("squirt_throttle", &self.squirt_throttle)
                    .raw("model", Value::Str(self.model().value().to_string()))
                    .raw("dim", Value::Str(self.dim().value().to_string()))
                    .build()
            }

            fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
                let f = Fields::new(stringify!($ty), v, fmt)?;
                Ok($ty {
                    english_throttle: f.opt("english_throttle", || 1.0)?,
                    squirt_throttle: f.opt("squirt_throttle", || 1.0)?,
                })
            }
        }
    };
}

throttle_structure!(InstantaneousPoint3D);
throttle_structure!(InstantaneousPoint2D);
