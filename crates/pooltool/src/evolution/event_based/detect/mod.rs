//! Port of pooltool/evolution/event_based/detect/__init__.py
//!
//! Work package C31 (see `port/packages.md`).

pub mod ball_ball;
pub mod ball_cushion;
pub mod ball_off_table;
pub mod ball_pocket;
pub mod ball_position_polynomial;
pub mod ball_table;
pub mod detector;
pub mod quartic_coefficients;
pub mod stick_ball;
pub mod torus;

pub use self::ball_ball::get_next_ball_ball_event;
pub use self::ball_cushion::{
    get_next_ball_circular_cushion_event, get_next_ball_linear_cushion_event,
};
pub use self::ball_off_table::get_next_ball_off_table_event;
pub use self::ball_pocket::get_next_ball_pocket_event;
pub use self::ball_table::get_next_ball_table_event;
pub use self::detector::EventDetector;
pub use self::stick_ball::get_next_stick_ball_event;
