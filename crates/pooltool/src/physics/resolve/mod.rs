//! Port of pooltool/physics/resolve/__init__.py
//!
//! Work package C21 (see `port/packages.md`).
//!
//! Resolve events.
//!
//! The module re-exports what upstream's `__all__` names (`RESOLVER_PATH`,
//! `RESOLVER_3D_PATH`, `Resolver`) and holds [`display_models`], the listing of
//! every registered model with its parameters.
//!
//! `display_models` reads the attrs fields of each model class
//! (`attrs.fields(cls)`), which Rust has no counterpart for, so the listing is
//! a table of the fields of every model, one exhaustive `match` per slot (a
//! new model does not compile before it has a row). The tests compare the table
//! with the models themselves (the `unit/registry/models.json` fixture) and
//! the text with what upstream prints.

pub mod ball_ball;
pub mod ball_cushion;
pub mod ball_off_table;
pub mod ball_pocket;
pub mod ball_table;
pub mod models;
pub mod resolver;
pub mod serialize;
pub mod sphere_half_space_collision;
pub mod stick_ball;
pub mod stronge_compliant;
pub mod transition;

use crate::physics::resolve::models::{
    BallBallModel, BallCCushionModel, BallLCushionModel, BallOffTableModel, BallPocketModel,
    BallTableModel, BallTransitionModel, StickBallModel,
};

pub use self::resolver::{Resolver, resolver_3d_path, resolver_path};

/// One attrs field of a model class as `display_models` prints it:
/// `- {name}: type={ty}, default={default}`. The `model` field is not listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelField {
    /// The field name.
    pub name: &'static str,
    /// `str(field.type)`: Python's repr of the annotation.
    pub ty: &'static str,
    /// `str(field.default)` (`None` for a field without default).
    pub default: &'static str,
}

/// A model of a registry, for the listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelListing {
    /// `model.value`.
    pub model: &'static str,
    /// The Rust source file of the model, relative to the repository root
    /// (upstream prints `inspect.getfile(cls)`).
    pub file: &'static str,
    /// The attrs fields except `model`, in declaration order.
    pub fields: &'static [ModelField],
}

const FRICTION_TYPE: &str =
    "<class 'pooltool.physics.resolve.ball_ball.friction.BallBallFrictionStrategy'>";
const FRICTION_DEFAULT: &str = "Factory(factory=<class \
     'pooltool.physics.resolve.ball_ball.friction.AlciatoreBallBallFriction'>, takes_self=False)";
const DIM_TYPE: &str = "<enum 'Dim'>";
const FLOAT_TYPE: &str = "<class 'float'>";
const INT_TYPE: &str = "<class 'int'>";
const BOOL_TYPE: &str = "<class 'bool'>";

const FRICTION: ModelField = ModelField {
    name: "friction",
    ty: FRICTION_TYPE,
    default: FRICTION_DEFAULT,
};

const fn dim(default: &'static str) -> ModelField {
    ModelField {
        name: "dim",
        ty: DIM_TYPE,
        default,
    }
}

const fn field(name: &'static str, ty: &'static str, default: &'static str) -> ModelField {
    ModelField { name, ty, default }
}

const DIM_TWO: ModelField = dim("two");
const DIM_THREE: ModelField = dim("three");
const DIM_BOTH: ModelField = dim("both");

const NUM_ITERATIONS: ModelField = field("num_iterations", INT_TYPE, "1000");
const MAX_STEPS: ModelField = field("max_steps", INT_TYPE, "1000");
const DELTA_P: ModelField = field("delta_p", FLOAT_TYPE, "0.001");
const OMEGA_RATIO: ModelField = field("omega_ratio", FLOAT_TYPE, "1.7");
const RESTITUTION: ModelField = field("restitution", BOOL_TYPE, "False");
const ENGLISH: ModelField = field("english_throttle", FLOAT_TYPE, "1.0");
const SQUIRT: ModelField = field("squirt_throttle", FLOAT_TYPE, "1.0");
const MIN_BOUNCE: ModelField = field("min_bounce_height", FLOAT_TYPE, "0.005");

/// The listing row of a ball-ball model.
pub fn ball_ball_listing(model: BallBallModel) -> ModelListing {
    match model {
        BallBallModel::FRICTIONLESS_ELASTIC => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_ball/frictionless_elastic/mod.rs",
            fields: &[DIM_TWO],
        },
        BallBallModel::FRICTIONAL_INELASTIC_2D => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_ball/frictional_inelastic/mod.rs",
            fields: &[FRICTION, DIM_TWO],
        },
        BallBallModel::FRICTIONAL_INELASTIC_3D => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_ball/frictional_inelastic/mod.rs",
            fields: &[FRICTION, DIM_THREE],
        },
        BallBallModel::FRICTIONAL_MATHAVAN => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_ball/frictional_mathavan/mod.rs",
            fields: &[FRICTION, NUM_ITERATIONS, DIM_TWO],
        },
    }
}

/// The source file of a cushion model (the same for the linear and the
/// circular class).
fn cushion_file(model: BallLCushionModel) -> &'static str {
    match model {
        BallLCushionModel::MATHAVAN_2010 => {
            "crates/pooltool/src/physics/resolve/ball_cushion/mathavan_2010/model.rs"
        }
        BallLCushionModel::HAN_2005 => {
            "crates/pooltool/src/physics/resolve/ball_cushion/han_2005/model.rs"
        }
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D
        | BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D => {
            "crates/pooltool/src/physics/resolve/ball_cushion/impulse_frictional_inelastic/model.rs"
        }
        BallLCushionModel::STRONGE_COMPLIANT_2D | BallLCushionModel::STRONGE_COMPLIANT_3D => {
            "crates/pooltool/src/physics/resolve/ball_cushion/stronge_compliant/model.rs"
        }
        BallLCushionModel::UNREALISTIC => {
            "crates/pooltool/src/physics/resolve/ball_cushion/unrealistic/mod.rs"
        }
    }
}

/// The attrs fields of a cushion model (the same for the linear and the
/// circular class).
fn cushion_fields(model: BallLCushionModel) -> &'static [ModelField] {
    match model {
        BallLCushionModel::MATHAVAN_2010 => &[MAX_STEPS, DELTA_P, DIM_TWO],
        BallLCushionModel::HAN_2005 => &[DIM_TWO],
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D => &[DIM_TWO],
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D => &[DIM_THREE],
        BallLCushionModel::STRONGE_COMPLIANT_2D => &[OMEGA_RATIO, DIM_TWO],
        BallLCushionModel::STRONGE_COMPLIANT_3D => &[OMEGA_RATIO, DIM_THREE],
        BallLCushionModel::UNREALISTIC => &[RESTITUTION, DIM_TWO],
    }
}

/// The listing row of a ball-linear cushion model.
pub fn ball_lcushion_listing(model: BallLCushionModel) -> ModelListing {
    ModelListing {
        model: model.value(),
        file: cushion_file(model),
        fields: cushion_fields(model),
    }
}

/// The listing row of a ball-circular cushion model.
pub fn ball_ccushion_listing(model: BallCCushionModel) -> ModelListing {
    // The two enums have the same members; map to the linear one for the table.
    let linear = match model {
        BallCCushionModel::MATHAVAN_2010 => BallLCushionModel::MATHAVAN_2010,
        BallCCushionModel::HAN_2005 => BallLCushionModel::HAN_2005,
        BallCCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D => {
            BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D
        }
        BallCCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D => {
            BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D
        }
        BallCCushionModel::STRONGE_COMPLIANT_2D => BallLCushionModel::STRONGE_COMPLIANT_2D,
        BallCCushionModel::STRONGE_COMPLIANT_3D => BallLCushionModel::STRONGE_COMPLIANT_3D,
        BallCCushionModel::UNREALISTIC => BallLCushionModel::UNREALISTIC,
    };
    ModelListing {
        model: model.value(),
        file: cushion_file(linear),
        fields: cushion_fields(linear),
    }
}

/// The listing row of a stick-ball model.
pub fn stick_ball_listing(model: StickBallModel) -> ModelListing {
    let file = "crates/pooltool/src/physics/resolve/stick_ball/instantaneous_point/mod.rs";
    match model {
        StickBallModel::INSTANTANEOUS_POINT_2D => ModelListing {
            model: model.value(),
            file,
            fields: &[ENGLISH, SQUIRT, DIM_BOTH],
        },
        StickBallModel::INSTANTANEOUS_POINT_3D => ModelListing {
            model: model.value(),
            file,
            fields: &[ENGLISH, SQUIRT, DIM_THREE],
        },
    }
}

/// The listing row of a ball-pocket model.
pub fn ball_pocket_listing(model: BallPocketModel) -> ModelListing {
    match model {
        BallPocketModel::CANONICAL => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_pocket/mod.rs",
            fields: &[DIM_BOTH],
        },
    }
}

/// The listing row of a ball-table model.
pub fn ball_table_listing(model: BallTableModel) -> ModelListing {
    match model {
        BallTableModel::FRICTIONLESS_INELASTIC => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_table/frictionless_inelastic/mod.rs",
            fields: &[MIN_BOUNCE],
        },
        BallTableModel::FRICTIONAL_INELASTIC => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_table/frictional_inelastic/mod.rs",
            fields: &[MIN_BOUNCE],
        },
    }
}

/// The listing row of a ball-off-table model.
pub fn ball_off_table_listing(model: BallOffTableModel) -> ModelListing {
    match model {
        BallOffTableModel::FREEZE => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/ball_off_table/freeze/mod.rs",
            fields: &[],
        },
    }
}

/// The listing row of a ball-transition model.
pub fn ball_transition_listing(model: BallTransitionModel) -> ModelListing {
    match model {
        BallTransitionModel::CANONICAL => ModelListing {
            model: model.value(),
            file: "crates/pooltool/src/physics/resolve/transition/mod.rs",
            fields: &[DIM_BOTH],
        },
    }
}

/// `_display_model(cls, model)`: the lines of one model.
fn display_model(out: &mut String, listing: &ModelListing) {
    out.push_str(&format!("  {} ({})\n", listing.model, listing.file));
    for f in listing.fields {
        out.push_str(&format!(
            "      - {}: type={}, default={}\n",
            f.name, f.ty, f.default
        ));
    }
}

/// What [`display_models`] prints, as a string.
pub fn display_models_text() -> String {
    let mut out = String::new();

    out.push_str("\nball_ball models:\n");
    for model in BallBallModel::ALL {
        display_model(&mut out, &ball_ball_listing(*model));
    }
    out.push_str("\nball_linear_cushion models:\n");
    for model in BallLCushionModel::ALL {
        display_model(&mut out, &ball_lcushion_listing(*model));
    }
    out.push_str("\nball_circular_cushion models:\n");
    for model in BallCCushionModel::ALL {
        display_model(&mut out, &ball_ccushion_listing(*model));
    }
    out.push_str("\nstick_ball models:\n");
    for model in StickBallModel::ALL {
        display_model(&mut out, &stick_ball_listing(*model));
    }
    out.push_str("\nball_pocket models:\n");
    for model in BallPocketModel::ALL {
        display_model(&mut out, &ball_pocket_listing(*model));
    }
    out.push_str("\nball_table models:\n");
    for model in BallTableModel::ALL {
        display_model(&mut out, &ball_table_listing(*model));
    }
    out.push_str("\nball_off_table models:\n");
    for model in BallOffTableModel::ALL {
        display_model(&mut out, &ball_off_table_listing(*model));
    }
    out.push_str("\nball_transition models:\n");
    for model in BallTransitionModel::ALL {
        display_model(&mut out, &ball_transition_listing(*model));
    }

    out
}

/// Print every model of every registry (the ball-ball friction models are not
/// part of it: upstream quirk Q-Y20), in the enum order of each slot, with the
/// source file of the model and its parameters. The file is the Rust file of
/// the port, where upstream prints the Python file.
pub fn display_models() {
    print!("{}", display_models_text());
}
