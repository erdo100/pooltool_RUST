//! C31: public API and ruleset registry.
//!
//! Every name of the Python `__all__` lists (`pooltool`, `ruleset`, `objects`,
//! `events`, `evolution`, `detect`, `physics`, `system`) is reachable at the same
//! path. `pooltool.interact` (`Game`, `show`), `pooltool.ani.image` and
//! `system.SystemRender` belong to the GUI crate and are not part of this crate;
//! `system.multisystem` (a module global instance) is not ported.

#![allow(clippy::no_effect_underscore_binding)]

use pooltool::GameType;
use pooltool::ruleset::{Player, Ruleset, ShotConstraints, get_ruleset, ruleset_classes};

/// Importing a path fails to compile when the name is not reachable there.
macro_rules! uses {
    ($($p:path),* $(,)?) => { $( #[allow(unused_imports)] use $p; )* };
}

#[test]
fn top_level_all_names() {
    uses!(
        pooltool::Ball,
        pooltool::BallParams,
        pooltool::Cue,
        pooltool::EventType,
        pooltool::GameType,
        pooltool::MultiSystem,
        pooltool::Player,
        pooltool::System,
        pooltool::Table,
        pooltool::TableType,
    );
    uses!(
        pooltool::continuize,
        pooltool::generate_layout,
        pooltool::get_rack,
        pooltool::get_ruleset,
        pooltool::interpolate_ball_states,
        pooltool::simulate,
    );
    // Modules named by `__all__`.
    uses!(
        pooltool::ai,
        pooltool::aim,
        pooltool::pot,
        pooltool::constants,
        pooltool::events,
        pooltool::evolution,
        pooltool::game,
        pooltool::layouts,
        pooltool::objects,
        pooltool::physics,
        pooltool::ptmath,
        pooltool::ruleset,
        pooltool::serialize,
        pooltool::system,
        pooltool::utils,
    );
    assert_eq!(pooltool::VERSION, "0.6.0");
}

#[test]
fn ruleset_all_names() {
    uses!(
        pooltool::ruleset::AIPlayer,
        pooltool::ruleset::BallInHandOptions,
        pooltool::ruleset::Player,
        pooltool::ruleset::Ruleset,
        pooltool::ruleset::ShotConstraints,
        pooltool::ruleset::ShotInfo,
        pooltool::ruleset::_NineBall,
        pooltool::ruleset::_EightBall,
        pooltool::ruleset::_RulelessMode,
        pooltool::ruleset::_Snooker,
        pooltool::ruleset::_SumToThree,
        pooltool::ruleset::_ThreeCushion,
    );
    uses!(
        pooltool::ruleset::balls_that_hit_cushion,
        pooltool::ruleset::center_spot,
        pooltool::ruleset::foot_spot,
        pooltool::ruleset::get_ball_ids_on_table,
        pooltool::ruleset::get_highest_ball,
        pooltool::ruleset::get_id_of_first_ball_hit,
        pooltool::ruleset::get_lowest_ball,
        pooltool::ruleset::get_off_table_ball_ids_during_shot,
        pooltool::ruleset::get_out_of_play_ball_ids,
        pooltool::ruleset::get_pocketed_ball_ids,
        pooltool::ruleset::get_pocketed_ball_ids_during_shot,
        pooltool::ruleset::get_ruleset,
        pooltool::ruleset::head_spot,
        pooltool::ruleset::is_ball_hit,
        pooltool::ruleset::is_ball_occupying,
        pooltool::ruleset::is_ball_off_table,
        pooltool::ruleset::is_ball_pocketed,
        pooltool::ruleset::is_ball_pocketed_in_pocket,
        pooltool::ruleset::is_lowest_hit_first,
        pooltool::ruleset::is_numbered_ball_pocketed,
        pooltool::ruleset::is_shot_called_if_required,
        pooltool::ruleset::is_target_group_hit_first,
        pooltool::ruleset::respot,
        pooltool::ruleset::spot_ball,
    );
}

#[test]
fn objects_all_names() {
    uses!(
        pooltool::objects::Ball,
        pooltool::objects::BallHistory,
        pooltool::objects::BallOrientation,
        pooltool::objects::BallParams,
        pooltool::objects::BallSet,
        pooltool::objects::BallState,
        pooltool::objects::BilliardTableSpecs,
        pooltool::objects::CircularCushionSegment,
        pooltool::objects::Cue,
        pooltool::objects::CueSpecs,
        pooltool::objects::CushionDirection,
        pooltool::objects::CushionSegments,
        pooltool::objects::LinearCushionSegment,
        pooltool::objects::Pocket,
        pooltool::objects::PocketTableSpecs,
        pooltool::objects::PrebuiltBallParams,
        pooltool::objects::PrebuiltCueSpecs,
        pooltool::objects::SnookerTableSpecs,
        pooltool::objects::Table,
        pooltool::objects::TableModelDescr,
        pooltool::objects::TableName,
        pooltool::objects::TableType,
    );
    uses!(
        pooltool::objects::get_ballset,
        pooltool::objects::get_ballset_names,
    );
}

#[test]
fn events_all_names() {
    uses!(
        pooltool::events::Agent,
        pooltool::events::AgentType,
        pooltool::events::Event,
        pooltool::events::EventType,
    );
    uses!(
        pooltool::events::ball_ball_collision,
        pooltool::events::ball_circular_cushion_collision,
        pooltool::events::ball_linear_cushion_collision,
        pooltool::events::ball_off_table_collision,
        pooltool::events::ball_pocket_collision,
        pooltool::events::ball_table_collision,
        pooltool::events::by_ball,
        pooltool::events::by_time,
        pooltool::events::by_type,
        pooltool::events::filter_ball,
        pooltool::events::filter_events,
        pooltool::events::filter_time,
        pooltool::events::filter_type,
        pooltool::events::null_event,
        pooltool::events::rolling_spinning_transition,
        pooltool::events::rolling_stationary_transition,
        pooltool::events::sliding_rolling_transition,
        pooltool::events::spinning_stationary_transition,
        pooltool::events::stick_ball_collision,
    );
}

#[test]
fn evolution_and_detect_all_names() {
    uses!(
        pooltool::evolution::SimulationEngine,
        pooltool::evolution::event_based::detect::EventDetector,
    );
    uses!(
        pooltool::evolution::continuize,
        pooltool::evolution::interpolate_ball_states,
        pooltool::evolution::simulate,
        pooltool::evolution::event_based::detect::get_next_ball_ball_event,
        pooltool::evolution::event_based::detect::get_next_ball_circular_cushion_event,
        pooltool::evolution::event_based::detect::get_next_ball_linear_cushion_event,
        pooltool::evolution::event_based::detect::get_next_ball_off_table_event,
        pooltool::evolution::event_based::detect::get_next_ball_pocket_event,
        pooltool::evolution::event_based::detect::get_next_ball_table_event,
        pooltool::evolution::event_based::detect::get_next_stick_ball_event,
    );
}

#[test]
fn physics_all_names() {
    uses!(
        pooltool::physics::BallBallFrictionModel,
        pooltool::physics::BallBallModel,
        pooltool::physics::BallCCushionModel,
        pooltool::physics::BallLCushionModel,
        pooltool::physics::BallOffTableModel,
        pooltool::physics::BallPocketModel,
        pooltool::physics::BallTableModel,
        pooltool::physics::BallTransitionModel,
        pooltool::physics::Resolver,
        pooltool::physics::StickBallModel,
    );
    uses!(
        pooltool::physics::resolver_3d_path,
        pooltool::physics::resolver_path,
        pooltool::physics::ball_ball_friction_models,
        pooltool::physics::ball_ball_models,
        pooltool::physics::ball_ccushion_models,
        pooltool::physics::ball_lcushion_models,
        pooltool::physics::ball_off_table_models,
        pooltool::physics::ball_pocket_models,
        pooltool::physics::ball_table_models,
        pooltool::physics::ball_transition_models,
        pooltool::physics::display_models,
        pooltool::physics::evolve_ball_motion,
        pooltool::physics::get_airborne_time,
        pooltool::physics::get_ball_energy,
        pooltool::physics::get_roll_time,
        pooltool::physics::get_slide_time,
        pooltool::physics::get_spin_time,
        pooltool::physics::get_u_vec,
        pooltool::physics::rel_velocity,
        pooltool::physics::stick_ball_models,
        pooltool::physics::surface_velocity,
        pooltool::physics::surface_velocity_vw,
    );
}

#[test]
fn system_all_names() {
    uses!(pooltool::system::MultiSystem, pooltool::system::System);
}

fn players() -> Vec<Player> {
    vec![Player::new("a"), Player::new("b")]
}

/// A fingerprint of a ruleset's behavior that tells the games apart: the
/// constraints of the first shot.
fn first_constraints(r: &dyn Ruleset) -> String {
    let c: ShotConstraints = r.initial_shot_constraints();
    format!("{c:?}")
}

#[test]
fn get_ruleset_all_games_enforced_and_not() {
    let reference = |game: GameType, enforce: bool| {
        let r = get_ruleset(game, enforce)(None);
        first_constraints(&*r)
    };
    let ruleless = reference(GameType::NINEBALL, false);
    let mut seen = Vec::new();
    for game in GameType::ALL {
        // Without enforcement every game gives ruleless mode.
        assert_eq!(reference(*game, false), ruleless, "{game}");
        let factory = get_ruleset(*game, true);
        let same = ruleset_classes(*game);
        let r = factory(Some(players()));
        assert_eq!(r.base().players.len(), 2);
        assert_eq!(first_constraints(&*r), first_constraints(&*same(None)));
        assert_eq!(r.base().active_idx, 0);
        seen.push(first_constraints(&*r));
    }
    // Enforced games are not all the ruleless mode.
    assert!(seen.iter().any(|s| *s != ruleless));
}

#[test]
fn get_ruleset_without_players_has_no_players() {
    for game in GameType::ALL {
        for enforce in [true, false] {
            let r = get_ruleset(*game, enforce)(None);
            // Python: `players=None` -> `[]`.
            assert!(r.base().players.is_empty(), "{game} {enforce}");
        }
    }
}
