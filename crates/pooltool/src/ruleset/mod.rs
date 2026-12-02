//! Port of pooltool/ruleset/__init__.py
//!
//! Work package C31 (see `port/packages.md`).

pub mod datatypes;
pub mod eight_ball;
pub mod nine_ball;
pub mod sandbox;
pub mod snooker;
pub mod sum_to_three;
pub mod three_cushion;
pub mod utils;

use crate::game::datatypes::GameType;

pub use self::datatypes::{
    AIPlayer, BallInHandOptions, Player, Ruleset, ShotConstraints, ShotInfo,
};
pub use self::eight_ball::EightBall as _EightBall;
pub use self::nine_ball::NineBall as _NineBall;
pub use self::sandbox::RulelessMode as _RulelessMode;
pub use self::snooker::_Snooker;
pub use self::sum_to_three::SumToThree as _SumToThree;
pub use self::three_cushion::ThreeCushion as _ThreeCushion;
pub use self::utils::{
    balls_that_hit_cushion, center_spot, foot_spot, get_ball_ids_on_table, get_highest_ball,
    get_id_of_first_ball_hit, get_lowest_ball, get_off_table_ball_ids_during_shot,
    get_out_of_play_ball_ids, get_pocketed_ball_ids, get_pocketed_ball_ids_during_shot, head_spot,
    is_ball_hit, is_ball_occupying, is_ball_off_table, is_ball_pocketed,
    is_ball_pocketed_in_pocket, is_lowest_hit_first, is_numbered_ball_pocketed,
    is_shot_called_if_required, is_target_group_hit_first, respot, spot_ball,
};

/// What `get_ruleset` returns in place of Python's uninitialized class object:
/// the constructor `cls(players)`, with every other constructor argument at its
/// Python default (`three_foul_rule=True`, `win_condition=10`).
pub type RulesetFactory = fn(Option<Vec<Player>>) -> Box<dyn Ruleset>;

fn new_nine_ball(players: Option<Vec<Player>>) -> Box<dyn Ruleset> {
    Box::new(_NineBall::new(players))
}

fn new_eight_ball(players: Option<Vec<Player>>) -> Box<dyn Ruleset> {
    Box::new(_EightBall::new(players, true))
}

fn new_three_cushion(players: Option<Vec<Player>>) -> Box<dyn Ruleset> {
    Box::new(_ThreeCushion::new(players))
}

fn new_snooker(players: Option<Vec<Player>>) -> Box<dyn Ruleset> {
    Box::new(_Snooker::new(players))
}

fn new_sum_to_three(players: Option<Vec<Player>>) -> Box<dyn Ruleset> {
    Box::new(_SumToThree::new(players))
}

fn new_ruleless_mode(players: Option<Vec<Player>>) -> Box<dyn Ruleset> {
    Box::new(_RulelessMode::new(players))
}

/// `_ruleset_classes[game]` for every game type (Python's dict has all five).
pub fn ruleset_classes(game: GameType) -> RulesetFactory {
    match game {
        GameType::NINEBALL => new_nine_ball,
        GameType::EIGHTBALL => new_eight_ball,
        GameType::THREECUSHION => new_three_cushion,
        GameType::SNOOKER => new_snooker,
        GameType::SUMTOTHREE => new_sum_to_three,
    }
}

/// Retrieve a ruleset class
///
/// Args:
///     game: The game type.
///     enforce_rules: Whether to enforce game rules. If False, returns ruleless mode.
///
/// Returns the constructor of the ruleset (Python: an uninitialized class object).
pub fn get_ruleset(game: GameType, enforce_rules: bool) -> RulesetFactory {
    if !enforce_rules {
        return new_ruleless_mode;
    }
    ruleset_classes(game)
}
