//! Port of pooltool/physics/__init__.py
//!
//! Work package C31 (see `port/packages.md`).

pub mod dimensionality;
pub mod evolve;
pub mod resolve;
pub mod utils;

pub use self::evolve::evolve_ball_motion;
pub use self::resolve::ball_ball::ball_ball_models;
pub use self::resolve::ball_ball::friction::{BallBallFrictionModel, ball_ball_friction_models};
pub use self::resolve::ball_cushion::{
    BallCCushionModel, BallLCushionModel, ball_ccushion_models, ball_lcushion_models,
};
pub use self::resolve::ball_off_table::{BallOffTableModel, ball_off_table_models};
pub use self::resolve::ball_pocket::{BallPocketModel, ball_pocket_models};
pub use self::resolve::ball_table::{BallTableModel, ball_table_models};
pub use self::resolve::display_models;
pub use self::resolve::models::BallBallModel;
pub use self::resolve::resolver::{Resolver, resolver_3d_path, resolver_path};
pub use self::resolve::stick_ball::{StickBallModel, stick_ball_models};
pub use self::resolve::transition::{BallTransitionModel, ball_transition_models};
pub use self::utils::{
    get_airborne_time, get_ball_energy, get_roll_time, get_slide_time, get_spin_time, get_u_vec,
    rel_velocity, surface_velocity, surface_velocity_vw,
};
