//! Port of pooltool/ruleset/three_cushion.py
//!
//! Work package C24 (see `port/packages.md`).
//!
//! Three-cushion billiards under the UMB World Rules of Carom Billiard. Article
//! numbers in the comments refer to that document.
//!
//! Quirk Q-D2 (`Counter` aliasing, see `ruleset/datatypes.rs`): Python's
//! `get_score` increments `self.score` in place, and `ShotInfo.score` is the same
//! object. [`ThreeCushion::get_score`] mutates `base.score` and writes the same
//! value to the previous `shot_info.score` (which is aliased with it in Python
//! after every `process_shot`); the new `ShotInfo` gets a copy.

use std::collections::HashSet;

use crate::compat::IndexMap;
use crate::compat::python::Counter;
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::filter::{by_ball, by_time, by_type, filter_events};
use crate::ruleset::datatypes::{
    BallInHandOptions, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo, process_shot_base,
};
use crate::ruleset::utils::{
    center_spot, foot_spot, get_id_of_first_ball_hit, get_off_table_ball_ids_during_shot,
    head_spot, is_ball_occupying, respot,
};
use crate::str_enum;
use crate::system::datatypes::System;

/// The id of the red ball.
pub const RED: &str = "red";

str_enum! {
    /// Why a stroke was a foul (`Reason(StrEnum)`).
    pub enum Reason {
        NONE = "",
        BALLS_OUTSIDE = "Ball(s) off the table",
        RED_NOT_FIRST = "The opening stroke must be played directly on the red",
    }
}

/// The first id of the event that is not `cue`; `ValueError` if there is none.
fn _other(cue: &str, event: &Event) -> Result<String> {
    for id in event.ids() {
        if id != cue {
            return Ok(id);
        }
    }

    Err(Error::Value(format!(
        "Event {event:?} does not involve a ball other than '{cue}'"
    )))
}

/// Whether the stroke made a cannon with three cushions (Articles 24 and 83).
///
/// The cue ball must contact both other balls, with at least three cushion contacts
/// before it first touches the second of them. Contacts with the same cushion count
/// separately.
pub fn is_point(shot: &System) -> Result<bool> {
    let cue_id = shot.cue.cue_ball_id.as_str();

    // Get collisions of the cue ball with the object balls.
    let cb_ob_collisions = filter_events(
        &shot.events,
        vec![by_type(EventType::BALL_BALL), by_ball(cue_id, false)],
    )?;

    let mut hit_ob_ids: HashSet<String> = HashSet::new();
    let mut second_ob_collision: Option<&Event> = None;
    for event in &cb_ob_collisions {
        hit_ob_ids.insert(_other(cue_id, event)?);

        if hit_ob_ids.len() == 2 {
            // This is the first (and perhaps only) instance of the cue ball hitting
            // the second object ball.
            second_ob_collision = Some(event);
            break;
        }
    }
    let Some(second_ob_collision) = second_ob_collision else {
        // Both object balls were not contacted by the cue ball. No point.
        return Ok(false);
    };

    // Both balls have been hit by the object ball. But were at least 3 cushions
    // contacted before the second object ball was first hit? If yes, point,
    // otherwise no.
    let cushion_hits = filter_events(
        &shot.events,
        vec![
            by_type([
                EventType::BALL_LINEAR_CUSHION,
                EventType::BALL_CIRCULAR_CUSHION,
            ]),
            by_ball(cue_id, false),
            by_time(second_ob_collision.time, false),
        ],
    )?;

    Ok(cushion_hits.len() >= 3)
}

/// Returns whether the stroke was a foul, and why.
///
/// A ball leaving the table is a foul (Article 41.1). The opening stroke must be
/// played directly on the red (Article 23.3).
pub fn is_legal(shot: &System, opening: bool) -> Result<(bool, Reason)> {
    if !get_off_table_ball_ids_during_shot(shot, None)?.is_empty() {
        return Ok((false, Reason::BALLS_OUTSIDE));
    }

    if opening && get_id_of_first_ball_hit(shot, &shot.cue.cue_ball_id)?.as_deref() != Some(RED) {
        return Ok((false, Reason::RED_NOT_FIRST));
    }

    Ok((true, Reason::NONE))
}

/// A cannon counts only without a foul (Article 24.3); otherwise the player quits.
pub fn is_turn_over(shot: &System, legal: bool) -> Result<bool> {
    Ok(!legal || !is_point(shot)?)
}

/// Whether the active player reached `win_condition` (equality, not `>=`).
pub fn is_game_over(score: &Counter, active: &Player, turn_over: bool, win_condition: i64) -> bool {
    if turn_over {
        return false;
    }

    score[active.name.as_str()] == win_condition
}

/// The ball that shoots after `current_cue`. `AssertionError` for an unknown cue
/// ball or a number of players other than two or three.
pub fn next_cue(current_cue: &str, num_players: usize) -> Result<String> {
    if !["white", "yellow", "red"].contains(&current_cue) {
        return Err(Error::Assertion(String::new()));
    }
    if ![2, 3].contains(&num_players) {
        return Err(Error::Assertion(String::new()));
    }

    if num_players == 3 {
        return Ok(match current_cue {
            "white" => "yellow",
            "yellow" => "red",
            _ => "white",
        }
        .to_owned());
    }

    Ok(if current_cue == "yellow" {
        "white"
    } else {
        "yellow"
    }
    .to_owned())
}

/// Each ball's spot for the shooter at the table (Article 27.3 b), in the order of
/// the Python dict: the red goes on the top spot, the shooter's ball on the central
/// spot of the starting line and the opponent's ball on the spot in the middle of
/// the table. `ValueError` unless exactly one ball is neither the red nor the
/// shooter's.
pub fn spots(shot: &System) -> Result<IndexMap<String, (f64, f64)>> {
    let shooter = shot.cue.cue_ball_id.as_str();
    let others: Vec<&String> = shot
        .balls
        .keys()
        .filter(|ball_id| ball_id.as_str() != RED && ball_id.as_str() != shooter)
        .collect();
    let opponent = match others.as_slice() {
        [one] => (*one).clone(),
        [] => {
            return Err(Error::Value(
                "not enough values to unpack (expected 1, got 0)".to_owned(),
            ));
        }
        _ => {
            return Err(Error::Value(
                "too many values to unpack (expected 1)".to_owned(),
            ));
        }
    };

    let mut ball_spots = IndexMap::new();
    ball_spots.insert(RED.to_owned(), foot_spot(shot)?);
    ball_spots.insert(shooter.to_owned(), head_spot(shot)?);
    ball_spots.insert(opponent, center_spot(shot)?);
    Ok(ball_spots)
}

/// Return balls that left the table to their spots (Articles 27.3 b and 28.1 b).
///
/// Only the balls that left the table are spotted. When a ball's spot is occupied or
/// hidden by another ball, it takes the spot belonging to that ball.
pub fn spot_jumped_balls(shot: &mut System, ball_ids: &[String]) -> Result<()> {
    let ball_spots = spots(shot)?;

    // `sorted(ball_ids, key=list(ball_spots).index)`: stable, `ValueError` for an
    // id without a spot.
    let mut keyed: Vec<(usize, &String)> = Vec::with_capacity(ball_ids.len());
    for ball_id in ball_ids {
        let index = ball_spots
            .keys()
            .position(|k| k == ball_id)
            .ok_or_else(|| Error::Value(format!("'{ball_id}' is not in list")))?;
        keyed.push((index, ball_id));
    }
    keyed.sort_by_key(|(index, _)| *index);

    for (_, ball_id) in keyed {
        let mut target = ball_id.clone();
        let mut tried: HashSet<String> = HashSet::new();
        loop {
            let (x, y) = *ball_spots
                .get(&target)
                .ok_or_else(|| Error::Key(format!("'{target}'")))?;
            let occupant = is_ball_occupying(shot, ball_id, x, y)?;
            match occupant {
                None => {
                    respot(shot, ball_id, x, y, None)?;
                    break;
                }
                Some(occupant) => {
                    if tried.contains(&occupant) {
                        return Err(Error::Assertion("Every spot is occupied".to_owned()));
                    }
                    tried.insert(occupant.clone());
                    target = occupant;
                }
            }
        }
    }
    Ok(())
}

/// The three-cushion ruleset (Python `_ThreeCushion`).
#[derive(Debug, Clone)]
pub struct ThreeCushion {
    base: RulesetBase,
    /// The score the active player has to reach (default 10).
    pub win_condition: i64,
}

/// The Python class name.
#[allow(non_camel_case_types)]
pub type _ThreeCushion = ThreeCushion;

impl ThreeCushion {
    /// `_ThreeCushion(players)` with `win_condition = 10`.
    pub fn new(players: Option<Vec<Player>>) -> ThreeCushion {
        ThreeCushion::with_win_condition(players, 10)
    }

    /// `_ThreeCushion(players, win_condition=win_condition)`.
    pub fn with_win_condition(players: Option<Vec<Player>>, win_condition: i64) -> ThreeCushion {
        ThreeCushion {
            base: RulesetBase::new(players, Self::constraints()),
            win_condition,
        }
    }

    fn constraints() -> ShotConstraints {
        ShotConstraints::new(
            BallInHandOptions::NONE,
            Some(Vec::new()),
            Some(vec!["white".to_owned()]),
            vec![RED.to_owned()],
            false,
        )
    }

    /// `get_score(self.score, turn_over)`: a continued turn adds a point to the
    /// active player **in place** (quirk Q-D2, see the module docs) and returns the
    /// score.
    pub fn get_score(&mut self, turn_over: bool) -> Result<Counter> {
        if turn_over {
            return Ok(self.base.score.clone());
        }

        let name = self.active_player()?.name.clone();
        self.base.score.add_count(name, 1);
        // The previous `ShotInfo` shares the `Counter` object in Python.
        if let Some(info) = self.base.shot_info.as_mut() {
            info.score = self.base.score.clone();
        }
        Ok(self.base.score.clone())
    }
}

impl Default for ThreeCushion {
    fn default() -> Self {
        ThreeCushion::new(None)
    }
}

impl Ruleset for ThreeCushion {
    fn base(&self) -> &RulesetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }

    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo> {
        let (legal, reason) = is_legal(shot, self.base.shot_number == 0)?;
        let turn_over = is_turn_over(shot, legal)?;
        let score = self.get_score(turn_over)?;
        let game_over = is_game_over(&score, self.active_player()?, turn_over, self.win_condition);

        Ok(ShotInfo {
            player: self.active_player()?.clone(),
            legal,
            reason: reason.value().to_owned(),
            turn_over,
            game_over,
            winner: if game_over {
                Some(self.active_player()?.clone())
            } else {
                None
            },
            score,
            rerack: false,
        })
    }

    fn initial_shot_constraints(&self) -> ShotConstraints {
        Self::constraints()
    }

    fn next_shot_constraints(&mut self, _shot: &System) -> Result<ShotConstraints> {
        let Some(mut cueable) = self.base.shot_constraints.cueable.clone() else {
            return Err(Error::Assertion(String::new()));
        };

        if self.base.shot_info()?.turn_over {
            let current = cueable
                .first()
                .ok_or_else(|| Error::Index("list index out of range".to_owned()))?;
            cueable = vec![next_cue(current, self.base.players.len())?];
        }

        Ok(ShotConstraints::new(
            BallInHandOptions::NONE,
            Some(Vec::new()),
            Some(cueable),
            Vec::new(),
            false,
        ))
    }

    /// Spot the balls that left the table; nothing else ever moves.
    fn respot_balls(&mut self, shot: &mut System) -> Result<()> {
        let jumped = get_off_table_ball_ids_during_shot(shot, None)?;
        if !jumped.is_empty() {
            spot_jumped_balls(shot, &jumped)?;
        }
        Ok(())
    }

    /// Override process_shot to add log messages.
    fn process_shot(&mut self, shot: &mut System) -> Result<()> {
        process_shot_base(self, shot)?;

        let (legal, reason, turn_over) = {
            let info = self.base.shot_info()?;
            (info.legal, info.reason.clone(), info.turn_over)
        };
        if !legal {
            self.base
                .log
                .add_msg(format!("Foul! {reason}"), "bad", false);
        }

        if turn_over {
            let name = self.last_player()?.name.clone();
            self.base
                .log
                .add_msg(format!("{name} is up!"), "good", false);
        }
        Ok(())
    }

    fn copy(&self) -> Result<Box<dyn Ruleset>> {
        Err(Error::NotImplemented(
            "ThreeCushion copy needs to be implemented".to_owned(),
        ))
    }
}
