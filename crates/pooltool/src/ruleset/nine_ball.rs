//! Port of pooltool/ruleset/nine_ball.py
//!
//! Work package C24 (see `port/packages.md`).
//!
//! 9-ball under the WPA Rules of Play. The rules follow chapter 5 of the World
//! Pool-Billiards Association's *Rules of Play*; section numbers in the Python
//! comments refer to that document. The optional three-point break regulation and the
//! push out are not implemented upstream either. Scoring is an APA-style points
//! tally and has no bearing on who wins the rack.
//!
//! Python's `_NineBall(Ruleset)` is [`NineBall`] (alias [`_NineBall`]): a
//! [`RulesetBase`] plus the `consecutive_fouls` counter.

use crate::compat::python::Counter;
use crate::error::{Error, Result};
use crate::events::datatypes::EventType;
use crate::events::filter::{by_ball, by_time, by_type, filter_events};
use crate::ruleset::datatypes::{
    BallInHandOptions, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo, process_shot_base,
};
use crate::ruleset::utils::{
    StateProbe, balls_that_hit_cushion, foot_spot, get_lowest_ball,
    get_off_table_ball_ids_during_shot, get_pocketed_ball_ids_during_shot, head_spot, is_ball_hit,
    is_ball_off_table, is_ball_pocketed, is_lowest_hit_first, is_numbered_ball_pocketed, spot_ball,
};
use crate::str_enum;
use crate::system::datatypes::System;

str_enum! {
    /// Why a shot was not legal (`Reason(StrEnum)`).
    pub enum Reason {
        NONE = "",
        SCRATCH = "Cue ball scratched!",
        NO_BALL_HIT = "No ball contacted",
        WRONG_BALL_FIRST = "Lowest ball not hit first",
        ILLEGAL_BREAK = "No ball pocketed and fewer than 4 balls driven to a rail",
        NO_RAIL = "Cushion not contacted after first contact",
        BALL_OFF_TABLE = "Ball driven off the table",
        THREE_FOULS = "Three consecutive fouls!",
    }
}

/// Cue ball pocketed or driven off the table (3.1).
fn _is_scratch(shot: &System) -> Result<bool> {
    Ok(is_ball_pocketed(shot, "cue")? || is_ball_off_table(shot, "cue")?)
}

/// A ball pocketed, or at least four object balls driven to a rail (5.3(b)).
pub fn is_break_requirement_met(shot: &System) -> Result<bool> {
    let ball_pocketed = !get_pocketed_ball_ids_during_shot(shot, Some(&["cue"]))?.is_empty();
    let enough_cushions = balls_that_hit_cushion(shot, Some(&["cue"]))?.len() >= 4;
    Ok(ball_pocketed || enough_cushions)
}

fn _is_cushion_hit_after_first_contact(shot: &System) -> Result<bool> {
    let first_contact_event = filter_events(
        &shot.events,
        vec![by_ball("cue", false), by_type(EventType::BALL_BALL)],
    )?;

    let Some(first_contact_event) = first_contact_event.first() else {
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

/// Returns whether or not a shot is legal, and the reason.
///
/// The standard fouls of 5.7 that a simulation can judge: a scratch (3.1), wrong
/// ball first (3.2), no rail after contact (3.3) and a ball driven off the table
/// (3.5). On the break the rail requirement is four object balls to a rail unless a
/// ball is pocketed (5.3(b)). Only the first foul found is reported.
pub fn is_legal(shot: &System, break_shot: bool) -> Result<(bool, Reason)> {
    if _is_scratch(shot)? {
        return Ok((false, Reason::SCRATCH));
    }
    if !is_ball_hit(shot) {
        return Ok((false, Reason::NO_BALL_HIT));
    }
    if !is_lowest_hit_first(shot)? {
        return Ok((false, Reason::WRONG_BALL_FIRST));
    }
    if break_shot && !is_break_requirement_met(shot)? {
        return Ok((false, Reason::ILLEGAL_BREAK));
    }
    if !break_shot
        && !_is_cushion_hit_after_first_contact(shot)?
        && !is_numbered_ball_pocketed(shot)?
    {
        return Ok((false, Reason::NO_RAIL));
    }
    if !get_off_table_ball_ids_during_shot(shot, Some(&["cue"]))?.is_empty() {
        return Ok((false, Reason::BALL_OFF_TABLE));
    }

    Ok((true, Reason::NONE))
}

/// The shooter stays at the table only after legally pocketing a ball (5.5).
pub fn is_turn_over(shot: &System, legal: bool) -> Result<bool> {
    if !legal {
        return Ok(true);
    }

    let ids = get_pocketed_ball_ids_during_shot(shot, Some(&["cue"]))?;

    Ok(ids.is_empty())
}

/// Legally pocketing the 9-ball on any shot, the break included, wins (5.5).
pub fn is_game_over(shot: &System, legal: bool) -> Result<bool> {
    if !legal {
        return Ok(false);
    }

    is_ball_pocketed(shot, "9")
}

/// Whether the 9-ball was pocketed on a foul or driven off the table (5.6).
pub fn needs_spotting(shot: &System, legal: bool) -> Result<bool> {
    Ok((is_ball_pocketed(shot, "9")? && !legal) || is_ball_off_table(shot, "9")?)
}

/// The 9-ball ruleset (Python `_NineBall`).
#[derive(Debug, Clone)]
pub struct NineBall {
    base: RulesetBase,
    /// The consecutive fouls of every player (`Counter[str]`).
    pub consecutive_fouls: Counter,
}

/// The Python class name.
#[allow(non_camel_case_types)]
pub type _NineBall = NineBall;

impl NineBall {
    /// `_NineBall(players)`.
    pub fn new(players: Option<Vec<Player>>) -> NineBall {
        NineBall {
            base: RulesetBase::new(players, Self::constraints()),
            consecutive_fouls: Counter::new(),
        }
    }

    fn constraints() -> ShotConstraints {
        ShotConstraints::new(
            BallInHandOptions::BEHIND_LINE,
            Some(vec!["cue".to_owned()]),
            Some(vec!["cue".to_owned()]),
            vec!["1".to_owned()],
            false,
        )
    }

    /// Track consecutive fouls within the rack (3.13). The referee must warn a
    /// shooter on two fouls; the warning is given through the log.
    fn _count_foul(&mut self) -> Result<()> {
        let name = self.active_player()?.name.clone();
        if self.base.shot_info()?.legal {
            self.consecutive_fouls.set(name, 0);
            return Ok(());
        }

        self.consecutive_fouls.add_count(name.clone(), 1);
        if self.consecutive_fouls.get(&name) == 2 {
            self.base.log.add_msg(
                format!("Warning: {name} is on two fouls. A third loses the rack."),
                "bad",
                false,
            );
        }
        Ok(())
    }

    fn _is_third_foul(&self, legal: bool) -> Result<bool> {
        Ok(!legal && self.consecutive_fouls.get(&self.active_player()?.name) == 2)
    }

    /// APA-style point awards. This doesn't mean much, because the winner is
    /// determined by who sinks the 9-ball, not who has more points.
    pub fn get_score(&self, shot: &System, legal: bool) -> Result<Counter> {
        if !legal {
            // No points earned for either player on an illegal shot
            return Ok(self.base.score.clone());
        }

        let mut points = 0;
        for ball_id in get_pocketed_ball_ids_during_shot(shot, None)? {
            if ball_id == "cue" {
                return Err(Error::Assertion(
                    "Legal shot has cue ball in pocket?".to_owned(),
                ));
            }
            points += if ball_id == "9" { 2 } else { 1 };
        }

        let points_this_turn = Counter::from_pairs([(self.active_player()?.name.clone(), points)]);
        Ok(self.base.score.add(&points_this_turn))
    }
}

impl Default for NineBall {
    fn default() -> Self {
        NineBall::new(None)
    }
}

impl Ruleset for NineBall {
    fn base(&self) -> &RulesetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }

    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo> {
        let (legal, mut reason) = is_legal(shot, self.base.shot_number == 0)?;
        let mut game_over = is_game_over(shot, legal)?;

        if self._is_third_foul(legal)? {
            game_over = true;
            reason = Reason::THREE_FOULS;
        }

        let turn_over = is_turn_over(shot, legal)?;
        let mut winner = None;
        if game_over {
            winner = Some(if legal {
                self.active_player()?.clone()
            } else {
                self.last_player()?.clone()
            });
        }
        let score = self.get_score(shot, legal)?;

        Ok(ShotInfo {
            player: self.active_player()?.clone(),
            legal,
            reason: reason.value().to_owned(),
            turn_over,
            game_over,
            winner,
            score,
            rerack: false,
        })
    }

    fn initial_shot_constraints(&self) -> ShotConstraints {
        Self::constraints()
    }

    /// Every foul gives ball in hand anywhere on the table (5.7). The hittable ball
    /// is the lowest one on the table after any spotting.
    fn next_shot_constraints(&mut self, shot: &System) -> Result<ShotConstraints> {
        let legal = self.base.shot_info()?.legal;
        Ok(ShotConstraints::new(
            if legal {
                BallInHandOptions::NONE
            } else {
                BallInHandOptions::ANYWHERE
            },
            Some(if legal {
                Vec::new()
            } else {
                vec!["cue".to_owned()]
            }),
            Some(vec!["cue".to_owned()]),
            vec![get_lowest_ball(shot, StateProbe::CURRENT)?.id.clone()],
            false,
        ))
    }

    /// Respot the cue after a foul, and spot the 9-ball if it left play on one. The
    /// 9-ball is the only object ball ever spotted (5.6). A ball driven off the
    /// table otherwise stays out of play (3.5).
    fn respot_balls(&mut self, shot: &mut System) -> Result<()> {
        let legal = self.base.shot_info()?.legal;
        if !legal {
            let spot = head_spot(shot)?;
            spot_ball(shot, "cue", spot, false)?;
        }

        if needs_spotting(shot, legal)? {
            let spot = foot_spot(shot)?;
            spot_ball(shot, "9", spot, true)?;
        }
        Ok(())
    }

    /// Override process_shot to track fouls and add log messages.
    fn process_shot(&mut self, shot: &mut System) -> Result<()> {
        process_shot_base(self, shot)?;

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

        let (legal, reason, turn_over, game_over) = {
            let info = self.base.shot_info()?;
            (
                info.legal,
                info.reason.clone(),
                info.turn_over,
                info.game_over,
            )
        };
        if !legal {
            self.base
                .log
                .add_msg(format!("Illegal shot! {reason}"), "bad", false);
        }

        if turn_over && !game_over {
            let name = self.last_player()?.name.clone();
            self.base
                .log
                .add_msg(format!("{name} is up!"), "good", false);
        }
        Ok(())
    }

    /// Quirk Q-N2: Python checks `hasattr(game, "shot_info")` on the NEW game
    /// (always false), so the copy never carries a `shot_info`. Ported as is. The
    /// players are shared (same `Arc`s), the score, the foul counter, the
    /// constraints and the log are copied.
    fn copy(&self) -> Result<Box<dyn Ruleset>> {
        let mut game = NineBall::new(None);
        game.base.score = self.base.score.clone();
        game.consecutive_fouls = self.consecutive_fouls.clone();
        game.base.shot_number = self.base.shot_number;
        game.base.turn_number = self.base.turn_number;
        game.base.shot_constraints = self.base.shot_constraints.clone();
        game.base.players = self.base.players.clone();
        game.base.active_idx = self.base.active_idx;
        game.base.log = self.base.log.copy();
        Ok(Box::new(game))
    }
}
