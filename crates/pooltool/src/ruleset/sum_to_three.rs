//! Port of pooltool/ruleset/sum_to_three.py
//!
//! Work package C24 (see `port/packages.md`).
//!
//! Sum to three, a two-ball carom game of pooltool's own: a cue ball and one object
//! ball on a pocketless table. A stroke scores a point when the cue ball contacts the
//! object ball and the two balls together touch a cushion exactly three times during
//! the stroke. The shooter keeps the table after a point and quits after anything
//! else. A ball that leaves the table is a foul and goes back to its starting spot.
//!
//! Quirk Q-D2 (`Counter` aliasing): see `three_cushion.rs`; [`SumToThree::get_score`]
//! does the same.

use crate::compat::IndexMap;
use crate::compat::python::Counter;
use crate::error::{Error, Result};
use crate::events::datatypes::EventType;
use crate::events::filter::{by_ball, by_type, filter_events, filter_type};
use crate::ruleset::datatypes::{
    BallInHandOptions, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo, process_shot_base,
};
use crate::ruleset::utils::{
    foot_spot, get_off_table_ball_ids_during_shot, head_spot, is_ball_occupying, respot,
};
use crate::str_enum;
use crate::system::datatypes::System;

/// The id of the cue ball.
pub const CUE: &str = "cue";
/// The id of the object ball.
pub const OBJECT: &str = "object";
/// The cushion event types.
pub const CUSHIONS: [EventType; 2] = [
    EventType::BALL_LINEAR_CUSHION,
    EventType::BALL_CIRCULAR_CUSHION,
];

str_enum! {
    /// Why a stroke was a foul (`Reason(StrEnum)`).
    pub enum Reason {
        NONE = "",
        BALLS_OUTSIDE = "Ball(s) off the table",
    }
}

/// The cue ball met the object ball and the balls touched cushions three times.
pub fn is_point(shot: &System) -> Result<bool> {
    let ball_hits = filter_type(&shot.events, EventType::BALL_BALL);
    if ball_hits.is_empty() {
        return Ok(false);
    }

    let cushion_hits = filter_events(
        &shot.events,
        vec![by_type(CUSHIONS), by_ball([CUE, OBJECT], false)],
    )?;

    Ok(cushion_hits.len() == 3)
}

/// A ball leaving the table is the one foul the game has.
pub fn is_legal(shot: &System) -> Result<(bool, Reason)> {
    if !get_off_table_ball_ids_during_shot(shot, None)?.is_empty() {
        return Ok((false, Reason::BALLS_OUTSIDE));
    }

    Ok((true, Reason::NONE))
}

/// `not legal or not is_point`.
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

/// Each ball's starting spot.
pub fn spots(shot: &System) -> Result<IndexMap<String, (f64, f64)>> {
    let mut ball_spots = IndexMap::new();
    ball_spots.insert(CUE.to_owned(), head_spot(shot)?);
    ball_spots.insert(OBJECT.to_owned(), foot_spot(shot)?);
    Ok(ball_spots)
}

/// Return balls that left the table to their spots.
///
/// A ball whose spot is taken by the other ball goes to the other ball's spot.
pub fn spot_jumped_balls(shot: &mut System, ball_ids: &[String]) -> Result<()> {
    let ball_spots = spots(shot)?;
    let spot_of = |id: &str| -> Result<(f64, f64)> {
        ball_spots
            .get(id)
            .copied()
            .ok_or_else(|| Error::Key(format!("'{id}'")))
    };
    for ball_id in ball_ids {
        let (mut x, mut y) = spot_of(ball_id)?;
        let occupant = is_ball_occupying(shot, ball_id, x, y)?;
        if let Some(occupant) = occupant {
            (x, y) = spot_of(&occupant)?;
        }
        respot(shot, ball_id, x, y, None)?;
    }
    Ok(())
}

/// The sum-to-three ruleset (Python `_SumToThree`).
#[derive(Debug, Clone)]
pub struct SumToThree {
    base: RulesetBase,
    /// The score the active player has to reach (default 10).
    pub win_condition: i64,
}

/// The Python class name.
#[allow(non_camel_case_types)]
pub type _SumToThree = SumToThree;

impl SumToThree {
    /// `_SumToThree(players)` with `win_condition = 10`.
    pub fn new(players: Option<Vec<Player>>) -> SumToThree {
        SumToThree::with_win_condition(players, 10)
    }

    /// `_SumToThree(players, win_condition=win_condition)`.
    pub fn with_win_condition(players: Option<Vec<Player>>, win_condition: i64) -> SumToThree {
        SumToThree {
            base: RulesetBase::new(players, Self::constraints()),
            win_condition,
        }
    }

    fn constraints() -> ShotConstraints {
        ShotConstraints::new(
            BallInHandOptions::NONE,
            Some(Vec::new()),
            Some(vec![CUE.to_owned()]),
            vec![OBJECT.to_owned()],
            false,
        )
    }

    /// `get_score(self.score, turn_over)`: a continued turn adds a point to the
    /// active player in place (quirk Q-D2, see `three_cushion.rs`).
    pub fn get_score(&mut self, turn_over: bool) -> Result<Counter> {
        if turn_over {
            return Ok(self.base.score.clone());
        }

        let name = self.active_player()?.name.clone();
        self.base.score.add_count(name, 1);
        if let Some(info) = self.base.shot_info.as_mut() {
            info.score = self.base.score.clone();
        }
        Ok(self.base.score.clone())
    }
}

impl Default for SumToThree {
    fn default() -> Self {
        SumToThree::new(None)
    }
}

impl Ruleset for SumToThree {
    fn base(&self) -> &RulesetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }

    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo> {
        let (legal, reason) = is_legal(shot)?;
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
        Ok(self.base.shot_constraints.clone())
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
            "SumToThree copy needs to be implemented".to_owned(),
        ))
    }
}
