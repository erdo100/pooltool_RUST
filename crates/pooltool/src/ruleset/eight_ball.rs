//! Port of pooltool/ruleset/eight_ball.py
//!
//! Work package C25 (see `port/packages.md`).
//!
//! 8-ball under the UPA rules. The rules follow the United States Professional
//! Poolplayers Association's *Official UPA Rulebook for Amateur 8-Ball*, 2026
//! edition; section numbers in comments refer to that document.
//!
//! Where the rulebook relies on the players, the simulation takes the strict
//! reading: every shot after the break must be called (6.0 lets obvious shots go
//! uncalled), and a shooter whose turn would continue cannot declare a safety
//! (9.9). The three-consecutive-fouls rule (8.2) is marked pro-only by the UPA; it
//! is on by default and the log carries the required warning after the second
//! foul.
//!
//! The Python class `_EightBall` is [`EightBall`] (with the alias [`_EightBall`]);
//! `super().process_shot(shot)` is [`process_shot_base`]. Upstream quirks ported
//! as they are (inventory `rules.md`, section 5): Q-E1 (`rerack` draws from the
//! unseeded global generators), Q-E2 (`get_score` reads the previous shot's
//! `ShotInfo.legal`), Q-E3 (`BallGroup::get` needs one of the four exact
//! tuples), Q-E4 (`next_shot_constraints` clears `breaking`), Q-E5 (an 8-ball on
//! a legal break wins), Q-E6 (`decide_winner` takes `last_player` as the
//! opponent), Q-E7 (the pocket id of the first 8-ball pocket event), Q-E8 (the
//! assertion in `is_turn_over`), Q-E11 (the `num_solids == 7` heuristic).

use crate::compat::python::Counter;
use crate::error::{Error, Result};
use crate::events::datatypes::EventType;
use crate::events::filter::{by_ball, by_time, by_type, filter_events};
use crate::game::datatypes::GameType;
use crate::layouts::{DEFAULT_SPACING_FACTOR, get_rack};
use crate::ruleset::datatypes::{
    BallInHandOptions, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo, process_shot_base,
};
use crate::ruleset::utils::{
    balls_that_hit_cushion, get_id_of_first_ball_hit, get_off_table_ball_ids_during_shot,
    get_out_of_play_ball_ids, get_pocketed_ball_ids_during_shot, head_spot, is_ball_hit,
    is_ball_off_table, is_ball_pocketed, is_ball_pocketed_in_pocket,
    is_beyond_head_string_at_start, is_numbered_ball_pocketed, is_shot_called_if_required,
    is_target_group_hit_first, respot, spot_ball,
};
use crate::str_enum;
use crate::system::datatypes::System;

str_enum! {
    /// Why a shot was or was not legal. The values are the user-visible strings
    /// (`ShotInfo.reason`).
    pub enum Reason {
        NONE = "",
        ILLEGAL_BREAK = "Illegal break: no ball pocketed and fewer than 4 balls to a rail",
        SCRATCH = "Cue ball scratched!",
        NO_BALL_HIT = "No ball contacted",
        BAD_HIT = "First contact wasn't made with target balls",
        BALL_IN_KITCHEN = "Object ball behind the head string after a break foul",
        NO_RAIL = "Cushion not contacted after first contact",
        BALL_OFF_TABLE = "Ball driven off the table",
        NOT_CALLED = "Shot not called, but it was required!",
        EIGHT_BALL_FOUL = "8-ball sunk illegally (out of turn, wrong pocket or on a foul)!",
        EIGHT_BALL_OFF_TABLE = "8-ball driven off the table!",
        THREE_FOULS = "Three consecutive fouls!",
    }
}

/// Whether a numbered ball was pocketed or four were driven to a rail (3.0).
pub fn is_break_requirement_met(shot: &System) -> Result<bool> {
    let numbered_pocketed = !get_pocketed_ball_ids_during_shot(shot, Some(&["cue"]))?.is_empty();
    let enough_cushions = balls_that_hit_cushion(shot, Some(&["cue"]))?.len() >= 4;
    Ok(numbered_pocketed || enough_cushions)
}

/// Cue ball pocketed or driven off the table (7.2).
fn _is_scratch(shot: &System) -> Result<bool> {
    Ok(is_ball_pocketed(shot, "cue")? || is_ball_off_table(shot, "cue")?)
}

/// Legality of the break (3.0).
///
/// An unmet break requirement is an illegal break, which is re-racked rather than
/// penalized with ball in hand. A break that meets the requirement can still carry
/// a break foul: a scratch, or a numbered ball leaving the table.
fn _is_legal_break(shot: &System) -> Result<(bool, Reason)> {
    if !is_break_requirement_met(shot)? {
        return Ok((false, Reason::ILLEGAL_BREAK));
    }
    if _is_scratch(shot)? {
        return Ok((false, Reason::SCRATCH));
    }
    if !get_off_table_ball_ids_during_shot(shot, Some(&["cue"]))?.is_empty() {
        return Ok((false, Reason::BALL_OFF_TABLE));
    }
    Ok((true, Reason::NONE))
}

fn _is_cushion_hit_after_first_contact(shot: &System) -> Result<bool> {
    let first_contact_events = filter_events(
        &shot.events,
        vec![by_ball("cue", false), by_type(EventType::BALL_BALL)],
    )?;

    let Some(first_contact_event) = first_contact_events.first() else {
        return Ok(false);
    };

    let post_first_contact_cushion_hits = filter_events(
        &shot.events,
        vec![
            by_time(first_contact_event.time, true),
            by_type([
                EventType::BALL_LINEAR_CUSHION,
                EventType::BALL_CIRCULAR_CUSHION,
            ]),
        ],
    )?;

    Ok(!post_first_contact_cushion_hits.is_empty())
}

/// Whether a shot from behind the head string hit a ball that was also behind it.
///
/// After a break foul the incoming player has ball in hand behind the head string
/// and must shoot an object ball beyond it (3.0, Foul On Break).
fn _is_first_contact_in_kitchen(shot: &System, constraints: &ShotConstraints) -> Result<bool> {
    if constraints.ball_in_hand != BallInHandOptions::BEHIND_LINE {
        return Ok(false);
    }

    let Some(first_hit) = get_id_of_first_ball_hit(shot, "cue")? else {
        return Ok(false);
    };

    Ok(!is_beyond_head_string_at_start(shot, &first_hit)?)
}

/// Whether the 8-ball was pocketed out of turn or in the wrong pocket (8.0).
fn _is_8_ball_pocketed_incorrectly(shot: &System, constraints: &ShotConstraints) -> Result<bool> {
    if !is_ball_pocketed(shot, "8")? {
        return Ok(false);
    }

    if !constraints.hittable.iter().any(|id| id == "8") {
        return Ok(true);
    }

    let pocket_events = filter_events(
        &shot.events,
        vec![by_type(EventType::BALL_POCKET), by_ball("8", false)],
    )?;
    // `ball_id, pocket_id = filter_events(...)[0].ids`
    let first = pocket_events
        .first()
        .ok_or_else(|| Error::Index("list index out of range".to_owned()))?;
    let ids = first.ids();
    let [ball_id, pocket_id] = <[String; 2]>::try_from(ids).map_err(|ids| {
        if ids.len() < 2 {
            Error::Value(format!(
                "not enough values to unpack (expected 2, got {})",
                ids.len()
            ))
        } else {
            Error::Value(format!(
                "too many values to unpack (expected 2, got {})",
                ids.len()
            ))
        }
    })?;

    if ball_id != "8" {
        return Err(Error::Assertion(String::new()));
    }

    Ok(Some(&pocket_id) != constraints.pocket_call.as_ref())
}

/// The balls the next shot must hit first: the opponent's group after a turn
/// over, else this player's group after `ball_call`.
pub fn get_next_hittable_balls(
    shot: &System,
    constraints: &ShotConstraints,
    info: &ShotInfo,
) -> Result<Vec<String>> {
    let turn_over = info.turn_over;
    let curr_group = BallGroup::get(&constraints.hittable)?;
    let ball_call = constraints.ball_call.as_deref();

    if turn_over {
        return Ok(curr_group.next(shot)?.balls());
    }

    Ok(curr_group.cont(shot, ball_call)?.balls())
}

/// Returns whether or not a shot is legal, and the reason.
///
/// Ball in hand fouls are sections 7.2 to 7.5 of the rulebook; only the first one
/// found is reported (7.0). Pocketing the 8-ball on a foul, out of turn or in the
/// wrong pocket, or driving it off the table, loses the game (4.2, 7.5, 8.0).
pub fn is_legal(
    shot: &System,
    constraints: &ShotConstraints,
    break_shot: bool,
) -> Result<(bool, Reason)> {
    if is_ball_off_table(shot, "8")? {
        return Ok((false, Reason::EIGHT_BALL_OFF_TABLE));
    }

    if break_shot {
        return _is_legal_break(shot);
    }

    let cushion_after_contact = _is_cushion_hit_after_first_contact(shot)?;
    let ball_pocketed = is_numbered_ball_pocketed(shot)?;

    let mut reason = Reason::NONE;
    let mut legal = true;
    if _is_scratch(shot)? {
        legal = false;
        reason = Reason::SCRATCH;
    } else if !is_ball_hit(shot) {
        legal = false;
        reason = Reason::NO_BALL_HIT;
    } else if !is_target_group_hit_first(shot, &constraints.hittable, "cue")? {
        legal = false;
        reason = Reason::BAD_HIT;
    } else if _is_first_contact_in_kitchen(shot, constraints)? {
        legal = false;
        reason = Reason::BALL_IN_KITCHEN;
    } else if !cushion_after_contact && !ball_pocketed {
        legal = false;
        reason = Reason::NO_RAIL;
    } else if !get_off_table_ball_ids_during_shot(shot, Some(&["cue"]))?.is_empty() {
        legal = false;
        reason = Reason::BALL_OFF_TABLE;
    } else if !is_shot_called_if_required(constraints) {
        legal = false;
        reason = Reason::NOT_CALLED;
    }

    if _is_8_ball_pocketed_incorrectly(shot, constraints)? {
        legal = false;
        reason = Reason::EIGHT_BALL_FOUL;
    }

    Ok((legal, reason))
}

/// Whether the turn is over after the shot (`AssertionError` for a legal shot that
/// pocketed the cue ball, or for a missing call, as upstream's `assert`s).
pub fn is_turn_over(shot: &System, constraints: &ShotConstraints, legal: bool) -> Result<bool> {
    if !legal {
        return Ok(true);
    }

    let ids = get_pocketed_ball_ids_during_shot(shot, None)?;
    if ids.iter().any(|id| id == "cue") {
        return Err(Error::Assertion("Legal shot has cue in pocket?".to_owned()));
    }

    if !constraints.call_shot {
        return Ok(!ids.iter().any(|id| constraints.hittable.contains(id)));
    }

    let Some(ball_call) = constraints.ball_call.as_deref() else {
        return Err(Error::Assertion(String::new()));
    };
    let Some(pocket_call) = constraints.pocket_call.as_deref() else {
        return Err(Error::Assertion(String::new()));
    };

    Ok(!is_ball_pocketed_in_pocket(shot, ball_call, pocket_call)?)
}

/// Whether the 8-ball left play, by pocket or over the rail (4.0, 7.5, 8.0).
pub fn is_game_over(shot: &System) -> Result<bool> {
    Ok(is_ball_pocketed(shot, "8")? || is_ball_off_table(shot, "8")?)
}

/// The winner: `None` while the game goes on, else the active player after a legal
/// shot and the other player after an illegal one (quirk Q-E6: `other` is the last
/// player, which is only the opponent in a two-player game).
pub fn decide_winner(
    game_over: bool,
    legal: bool,
    active: &Player,
    other: &Player,
) -> Option<Player> {
    if !game_over {
        return None;
    }

    Some(if legal { active.clone() } else { other.clone() })
}

/// 8-ball under the UPA rules.
///
/// Args:
/// - `players`: The players, in shooting order.
/// - `three_foul_rule`: Whether three consecutive fouls by a player lose the game
///   (8.2). The UPA applies this in pro play only.
#[derive(Debug, Clone)]
pub struct EightBall {
    base: RulesetBase,
    /// Whether the next shot is the break (`True` until the first shot has been
    /// advanced; quirk Q-E4: cleared inside `next_shot_constraints`).
    pub breaking: bool,
    /// Whether three consecutive fouls lose the game.
    pub three_foul_rule: bool,
    /// Consecutive fouls per player name (8.2).
    pub consecutive_fouls: Counter,
}

/// The Python class name.
#[allow(non_camel_case_types)]
pub type _EightBall = EightBall;

impl EightBall {
    /// `_EightBall(players, three_foul_rule)`; Python's default for
    /// `three_foul_rule` is `True`.
    pub fn new(players: Option<Vec<Player>>, three_foul_rule: bool) -> EightBall {
        EightBall {
            base: RulesetBase::new(players, Self::initial_constraints()),
            breaking: true,
            three_foul_rule,
            consecutive_fouls: Counter::new(),
        }
    }

    fn initial_constraints() -> ShotConstraints {
        ShotConstraints::new(
            BallInHandOptions::BEHIND_LINE,
            Some(vec!["cue".to_owned()]),
            Some(vec!["cue".to_owned()]),
            BallGroup::UNDECIDED.balls(),
            false,
        )
    }

    /// `active_group`: the group of the balls the active player must hit.
    pub fn active_group(&self) -> Result<BallGroup> {
        BallGroup::get(&self.base.shot_constraints.hittable)
    }

    /// Track consecutive fouls for the three-foul rule (8.2).
    ///
    /// The rulebook requires the opponent to warn the shooter after the second
    /// foul; the warning is given through the log.
    fn _count_foul(&mut self) -> Result<()> {
        let name = self.active_player()?.name.clone();
        if self.base.shot_info()?.legal {
            self.consecutive_fouls.set(name, 0);
            return Ok(());
        }

        self.consecutive_fouls.add_count(name.clone(), 1);
        if self.three_foul_rule && self.consecutive_fouls.get(&name) == 2 {
            self.base.log.add_msg(
                format!("Warning: {name} is on two fouls. A third loses the game."),
                "bad",
                false,
            );
        }
        Ok(())
    }

    fn _is_third_foul(&self, legal: bool) -> Result<bool> {
        Ok(self.three_foul_rule
            && !legal
            && self.consecutive_fouls.get(&self.active_player()?.name) == 2)
    }

    /// How many stripes/solids are down?
    ///
    /// Balls driven off the table count as pocketed (7.5). Quirk Q-E2: the
    /// 8-ball bonus reads the previous shot's `ShotInfo.legal`.
    pub fn get_score(&self, shot: &System) -> Result<Counter> {
        let active_group = self.active_group()?;
        let other_group = active_group.next(shot)?;

        if active_group == BallGroup::UNDECIDED {
            // No points before solids/stripes is determined
            if other_group != BallGroup::UNDECIDED {
                return Err(Error::Assertion(String::new()));
            }
            return Ok(Counter::new());
        }

        let out_of_play = get_out_of_play_ball_ids(shot);
        let num_stripes = count_out_of_play(&out_of_play, BallGroup::STRIPES) as i64;
        let num_solids = count_out_of_play(&out_of_play, BallGroup::SOLIDS) as i64;

        let active_name = self.active_player()?.name.clone();
        let last_name = self.last_player()?.name.clone();

        match active_group {
            BallGroup::SOLIDS => Ok(Counter::from_pairs([
                (active_name, num_solids),
                (last_name, num_stripes),
            ])),
            BallGroup::STRIPES => Ok(Counter::from_pairs([
                (active_name, num_stripes),
                (last_name, num_solids),
            ])),
            BallGroup::EIGHT => {
                let (mut num_active, num_other) = if num_solids == 7 {
                    (num_solids, num_stripes)
                } else {
                    (num_stripes, num_solids)
                };

                let constraints = &self.base.shot_constraints;
                if constraints.ball_call.as_deref() != Some("8") {
                    return Err(Error::Assertion(String::new()));
                }
                let ball_call = constraints.ball_call.as_deref().unwrap_or_default();
                let Some(pocket_call) = constraints.pocket_call.as_deref() else {
                    return Err(Error::Assertion(String::new()));
                };

                if is_ball_pocketed_in_pocket(shot, ball_call, pocket_call)?
                    && self.base.shot_info()?.legal
                {
                    num_active += 1;
                }

                Ok(Counter::from_pairs([
                    (active_name, num_active),
                    (last_name, num_other),
                ]))
            }
            // `else: raise NotImplementedError(f"Unknown: {self.active_group}")`
            other => Err(Error::NotImplemented(format!("Unknown: {other}"))),
        }
    }
}

impl Default for EightBall {
    /// `_EightBall()`.
    fn default() -> Self {
        EightBall::new(None, true)
    }
}

impl Ruleset for EightBall {
    fn base(&self) -> &RulesetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }

    /// Override of `process_shot` that tracks fouls and adds log messages.
    fn process_shot(&mut self, shot: &mut System) -> Result<()> {
        process_shot_base(self, shot)?;

        if self.base.shot_info()?.rerack {
            let msg = format!(
                "{}. Re-rack, {} breaks.",
                self.base.shot_info()?.reason,
                self.last_player()?.name
            );
            self.base.log.add_msg(msg, "bad", false);
            return Ok(());
        }

        self._count_foul()?;

        let ball_ids = get_pocketed_ball_ids_during_shot(shot, Some(&["cue"]))?;
        if !ball_ids.is_empty() {
            let sentiment = if self.base.shot_info()?.turn_over {
                "neutral"
            } else {
                "good"
            };
            self.base.log.add_msg(
                format!("Ball(s) potted: {}", ball_ids.join(", ")),
                sentiment,
                false,
            );
        }

        let ball_ids = get_off_table_ball_ids_during_shot(shot, Some(&["cue"]))?;
        if !ball_ids.is_empty() {
            self.base.log.add_msg(
                format!("Ball(s) off the table: {}", ball_ids.join(", ")),
                "bad",
                false,
            );
        }

        if !self.base.shot_info()?.legal {
            let msg = format!("Illegal shot! {}", self.base.shot_info()?.reason);
            self.base.log.add_msg(msg, "bad", false);
        }

        let (turn_over, game_over) = {
            let info = self.base.shot_info()?;
            (info.turn_over, info.game_over)
        };
        if turn_over && !game_over {
            let shooting = self.active_group()?.next(shot)?;
            let msg = format!(
                "{} is up! Aiming at: {}",
                self.last_player()?.name,
                shooting
            );
            self.base.log.add_msg(msg, "good", false);
        }

        Ok(())
    }

    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo> {
        let (legal, mut reason) = is_legal(shot, &self.base.shot_constraints, self.breaking)?;
        let rerack = self.breaking && !is_break_requirement_met(shot)?;
        let mut game_over = is_game_over(shot)?;

        if !rerack && !game_over && self._is_third_foul(legal)? {
            game_over = true;
            reason = Reason::THREE_FOULS;
        }

        let turn_over = is_turn_over(shot, &self.base.shot_constraints, legal)?;
        let winner = decide_winner(game_over, legal, self.active_player()?, self.last_player()?);
        let score = self.get_score(shot)?;

        Ok(ShotInfo {
            player: self.active_player()?.clone(),
            legal,
            reason: reason.value().to_owned(),
            turn_over,
            game_over,
            winner,
            score,
            rerack: rerack && !game_over,
        })
    }

    fn initial_shot_constraints(&self) -> ShotConstraints {
        Self::initial_constraints()
    }

    /// Constraints for the next shot.
    ///
    /// After an illegal break the opponent breaks a fresh rack. A foul on a legal
    /// break gives ball in hand behind the head string (3.0); any later foul gives
    /// ball in hand anywhere (7.0).
    fn next_shot_constraints(&mut self, shot: &System) -> Result<ShotConstraints> {
        if self.base.shot_info()?.rerack {
            return Ok(self.initial_shot_constraints());
        }

        let was_break = self.breaking;
        self.breaking = false;

        let (ball_in_hand, movable) = if self.base.shot_info()?.legal {
            (BallInHandOptions::NONE, Vec::new())
        } else if was_break {
            (BallInHandOptions::BEHIND_LINE, vec!["cue".to_owned()])
        } else {
            (BallInHandOptions::ANYWHERE, vec!["cue".to_owned()])
        };

        let hittable =
            get_next_hittable_balls(shot, &self.base.shot_constraints, self.base.shot_info()?)?;

        Ok(ShotConstraints::new(
            ball_in_hand,
            Some(movable),
            Some(vec!["cue".to_owned()]),
            hittable,
            true,
        ))
    }

    /// Re-rack after an illegal break, otherwise respot the cue after a foul.
    ///
    /// The cue goes on the head spot, or the nearest free spot toward the head
    /// rail, which keeps it in the kitchen after a break foul. No object ball is
    /// ever spotted: a ball driven off the table stays out of play (7.5).
    fn respot_balls(&mut self, shot: &mut System) -> Result<()> {
        if self.base.shot_info()?.rerack {
            return rerack(shot);
        }

        if !self.base.shot_info()?.legal {
            let spot = head_spot(shot)?;
            spot_ball(shot, "cue", spot, false)?;
        }
        Ok(())
    }

    fn copy(&self) -> Result<Box<dyn Ruleset>> {
        Err(Error::NotImplemented(
            "EightBall copy needs to be implemented".to_owned(),
        ))
    }
}

/// Return every ball to a fresh rack, with the cue ball behind the head string.
///
/// Quirk Q-E1: the rack draws from the global (unseeded) generators, so the slot
/// positions and the assignment of ids to slots differ from call to call.
/// Velocity, spin and history of the balls are not touched (Q-U1).
pub fn rerack(shot: &mut System) -> Result<()> {
    let rack = get_rack(
        GameType::EIGHTBALL,
        &shot.table,
        None,
        None,
        DEFAULT_SPACING_FACTOR,
    )?;
    let same_balls =
        rack.len() == shot.balls.len() && rack.keys().all(|id| shot.balls.contains_key(id));
    if !same_balls {
        return Err(Error::Assertion(
            "Shot balls do not match an 8-ball rack".to_owned(),
        ));
    }

    for (ball_id, racked) in &rack {
        respot(
            shot,
            ball_id,
            racked.state.rvw[0][0],
            racked.state.rvw[0][1],
            None,
        )?;
    }
    Ok(())
}

str_enum! {
    /// The balls a player is aiming at: the solids, the stripes, either of them
    /// (before the groups are decided) or the 8-ball.
    pub enum BallGroup {
        SOLIDS = "solids",
        STRIPES = "stripes",
        UNDECIDED = "undecided",
        EIGHT = "eight",
    }
}

const SOLIDS_BALLS: [&str; 7] = ["1", "2", "3", "4", "5", "6", "7"];
const STRIPES_BALLS: [&str; 7] = ["9", "10", "11", "12", "13", "14", "15"];
const UNDECIDED_BALLS: [&str; 14] = [
    "1", "2", "3", "4", "5", "6", "7", "9", "10", "11", "12", "13", "14", "15",
];
const EIGHT_BALLS: [&str; 1] = ["8"];

/// Number of ids of `group` among the balls out of play at the end of the shot.
fn count_out_of_play(out_of_play: &[String], group: BallGroup) -> usize {
    let balls = group.balls_static();
    out_of_play
        .iter()
        .filter(|ball| balls.contains(&ball.as_str()))
        .count()
}

/// Python's `repr` of a tuple of strings (the text of the `KeyError`).
fn tuple_repr(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
    match inner.len() {
        1 => format!("({},)", inner[0]),
        _ => format!("({})", inner.join(", ")),
    }
}

impl BallGroup {
    fn balls_static(self) -> &'static [&'static str] {
        match self {
            BallGroup::SOLIDS => &SOLIDS_BALLS,
            BallGroup::STRIPES => &STRIPES_BALLS,
            BallGroup::UNDECIDED => &UNDECIDED_BALLS,
            BallGroup::EIGHT => &EIGHT_BALLS,
        }
    }

    /// The ball IDs associated to a `BallGroup`.
    pub fn balls(self) -> Vec<String> {
        self.balls_static()
            .iter()
            .map(|id| (*id).to_owned())
            .collect()
    }

    /// Get next player's ball-group.
    #[allow(clippy::should_implement_trait)]
    pub fn next(self, shot: &System) -> Result<BallGroup> {
        if self == BallGroup::UNDECIDED {
            return Ok(BallGroup::UNDECIDED);
        }

        let out_of_play = get_out_of_play_ball_ids(shot);
        let stripes_done = count_out_of_play(&out_of_play, BallGroup::STRIPES) == 7;
        let solids_done = count_out_of_play(&out_of_play, BallGroup::SOLIDS) == 7;

        match self {
            BallGroup::STRIPES => Ok(if !solids_done {
                BallGroup::SOLIDS
            } else {
                BallGroup::EIGHT
            }),
            BallGroup::SOLIDS => Ok(if !stripes_done {
                BallGroup::STRIPES
            } else {
                BallGroup::EIGHT
            }),
            _ => {
                // `BallGroup.EIGHT`
                if stripes_done && solids_done {
                    // Both players on 8-ball
                    Ok(BallGroup::EIGHT)
                } else if stripes_done {
                    Ok(BallGroup::SOLIDS)
                } else if solids_done {
                    Ok(BallGroup::STRIPES)
                } else {
                    Err(Error::Value(
                        "Currently BallGroup.EIGHT, but neither solids nor stripes are done"
                            .to_owned(),
                    ))
                }
            }
        }
    }

    /// Get the same player's ball-group for next shot.
    pub fn cont(self, shot: &System, ball_call: Option<&str>) -> Result<BallGroup> {
        let Some(ball_call) = ball_call else {
            // This is the break shot (it's illegal not to call a ball on every shot
            // except the break). Solids/stripes is yet to be determined.
            if self != BallGroup::UNDECIDED {
                return Err(Error::Assertion(String::new()));
            }
            return Ok(self);
        };

        if self == BallGroup::EIGHT {
            // Player remains on EIGHT until end of game (this clause would never be met
            // under standard circumstances, since when the player is on EIGHT, they
            // either end their turn, or win the game)
            return Ok(self);
        }

        let mut group = if self == BallGroup::UNDECIDED {
            // The player potted a called ball, solidifying stripes/solids
            if STRIPES_BALLS.contains(&ball_call) {
                BallGroup::STRIPES
            } else if SOLIDS_BALLS.contains(&ball_call) {
                BallGroup::SOLIDS
            } else {
                return Err(Error::Value(
                    "Cannot call anything but STRIPES or SOLIDS when UNDECIDED".to_owned(),
                ));
            }
        } else {
            // Player was on stripes/solids and continues to be on stripes/solids
            self
        };

        // Upgrade group to EIGHT if all balls have been potted
        let out_of_play = get_out_of_play_ball_ids(shot);
        if group == BallGroup::STRIPES {
            let stripes_done = count_out_of_play(&out_of_play, BallGroup::STRIPES) == 7;
            group = if stripes_done {
                BallGroup::EIGHT
            } else {
                group
            };
        } else if group == BallGroup::SOLIDS {
            let solids_done = count_out_of_play(&out_of_play, BallGroup::SOLIDS) == 7;
            group = if solids_done { BallGroup::EIGHT } else { group };
        }

        Ok(group)
    }

    /// `BallGroup.get(balls)`: the group whose ball tuple is exactly `balls`
    /// (`KeyError` for any other tuple, quirk Q-E3).
    pub fn get(balls: &[String]) -> Result<BallGroup> {
        for group in BallGroup::ALL {
            let wanted = group.balls_static();
            if wanted.len() == balls.len() && wanted.iter().zip(balls).all(|(a, b)| *a == b) {
                return Ok(*group);
            }
        }
        Err(Error::Key(tuple_repr(balls)))
    }
}
