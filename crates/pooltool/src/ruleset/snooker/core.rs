//! Port of pooltool/ruleset/snooker/core.py
//!
//! Work package C26 (see `port/packages.md`).
//!
//! Snooker under the WPBSA Official Rules of the Games of Snooker and English
//! Billiards.
//!
//! The rules follow the World Professional Billiards and Snooker Association's
//! rulebook, 2024-25 edition (<https://wpbsa.com/rules/>). Rule numbers in this
//! package refer to Section 3, Snooker, unless another section is named.
//!
//! Decisions the rules leave to the players or the referee have no counterpart in
//! the simulation: the non-offender's option to make the offender play again
//! after a foul (Rule 10(h)), free balls after a foul (Rule 12), a foul and a miss
//! (Rule 14), and concessions. A foul on the final black ends the frame and a tie
//! is declared a tie, where the rules would re-spot the black.
//!
//! `_Snooker` is [`Snooker`] (the Python name is the alias [`_Snooker`]). Its
//! `Ruleset` plumbing follows `ruleset/datatypes.rs`; the aliasing of
//! `Ruleset.score` and `ShotInfo.score` (quirk Q-D2) is kept by [`Snooker::add_points`].

use crate::compat::python::Counter;
use crate::error::{Error, Result};
use crate::ruleset::datatypes::{
    BallInHandOptions, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo, process_shot_base,
};
use crate::ruleset::snooker::balls::{BallGroup, ball_info};
use crate::ruleset::snooker::utils::{
    GamePhase, Reason, game_phase, get_color_balls_to_be_potted, get_continued_player_ball_group,
    get_foul_points, get_lowest_pottable, get_next_player_ball_group, is_cue_ball_out_of_play,
    is_off_ball_hit_first, is_off_ball_pocketed, on_final_black, spot_colours, spot_cue_ball,
};
use crate::ruleset::utils::{
    get_ball_ids_on_table, get_id_of_first_ball_hit, get_off_table_ball_ids_during_shot,
    get_pocketed_ball_ids_during_shot, is_ball_hit, is_ball_off_table, is_ball_pocketed,
};
use crate::system::datatypes::System;

/// Was it a legal shot?
///
/// The fouls of Rule 11 that a simulation can judge: the cue ball pocketed or forced
/// off the table (11(a)(vii), 11(b)(x)), no object ball contacted (11(a)(vi)), a ball
/// not on hit first (11(b)(iv)), a ball not on pocketed (11(b)(iii)) and a ball forced
/// off the table (11(b)(x)). The penalty is settled separately from the balls involved
/// (Rule 10(g)), so only the first foul found is named here.
///
/// Not Implemented:
/// - (1) Cueing a ball that isn't the cue
/// - (2) Touching cue ball with anything other than tip of cue
/// - (3) Playing a push shot (contacting ball moves when cue ball is struck)
/// - (4) Playing a jump shot
/// - (5) Playing a shot with both feet off the ground
pub fn is_legal(shot: &System, constraints: &ShotConstraints) -> Result<(bool, Reason)> {
    if is_ball_pocketed(shot, "white")? {
        return Ok((false, Reason::CUE_POCKETED));
    } else if is_ball_off_table(shot, "white")? {
        return Ok((false, Reason::CUE_OFF_TABLE));
    } else if !is_ball_hit(shot) {
        return Ok((false, Reason::NO_BALL_HIT));
    } else if is_off_ball_hit_first(shot, constraints)? {
        return Ok((false, Reason::OFF_BALL_HIT_FIRST));
    } else if is_off_ball_pocketed(shot, constraints)? {
        return Ok((false, Reason::OFF_BALL_POCKETED));
    } else if !get_off_table_ball_ids_during_shot(shot, None)?.is_empty() {
        return Ok((false, Reason::BALL_OFF_TABLE));
    }

    Ok((true, Reason::NONE))
}

/// Is the player's turn over?
///
/// Not implemented:
/// - (1) Hit and a miss. Currently, this always leads to end-of-turn
pub fn is_turn_over(shot: &System, constraints: &ShotConstraints, legal: bool) -> Result<bool> {
    if !legal {
        return Ok(true);
    }

    // Get the pocketed on-ball IDs
    let pocketed_on_balls = get_pocketed_ball_ids_during_shot(shot, None)?;

    let num_pocketed = pocketed_on_balls.len();
    if num_pocketed == 0 {
        return Ok(true);
    }

    // Assert cue is not pocketed
    if pocketed_on_balls.iter().any(|ball_id| ball_id == "white") {
        return Err(Error::Assertion("Legal shot has cue in pocket?".to_owned()));
    }

    // Assert no off-balls are pocketed
    if is_off_ball_pocketed(shot, constraints)? {
        return Err(Error::Assertion(
            "Legal shot w/ off-ball pocketed?".to_owned(),
        ));
    }

    // Assert only one ball pocketed if on COLORS
    if BallGroup::get(&constraints.hittable)? == BallGroup::COLORS && num_pocketed != 1 {
        return Err(Error::Assertion(
            "Legal shot has multi colors sank?".to_owned(),
        ));
    }

    Ok(false)
}

/// Is the game over?
///
/// Implemented:
/// - (1) final black ball is potted
/// - (2) foul on black when black is last
/// - (3) If it's a tie after black is sunk or scratched on, the game is declared a
///   tie. This is NOT a real snooker rule. In real snooker, the black is spotted,
///   and a coin toss determines who gets in hand.
///
/// Not implemented:
/// - (1) Concession of the frame (by losing player)
/// - (2) Claiming the win (by winning player when on black >7 points ahead)
/// - (3) Failure to hit 3X in a row (when un-snookered)
pub fn is_game_over(shot: &System, legal: bool) -> Result<bool> {
    if !on_final_black(shot)? {
        return Ok(false);
    }

    if !legal {
        // Foul on black at this stage is an end of frame
        return Ok(true);
    }

    Ok(get_pocketed_ball_ids_during_shot(shot, Some(&["white"]))?
        .iter()
        .any(|ball_id| ball_id == "black"))
}

/// The player with the most points; `None` unless the game is over and the top
/// score is not shared (a tie).
///
/// `ValueError` for an empty score (`max()` of nothing) and for a top scorer
/// without a matching `Player`.
pub fn decide_winner(
    players: &[Player],
    points: &Counter,
    game_over: bool,
) -> Result<Option<Player>> {
    if !game_over {
        return Ok(None);
    }

    let max_points = points
        .values()
        .max()
        .ok_or_else(|| Error::Value("max() iterable argument is empty".to_owned()))?;
    let top_players: Vec<&str> = points
        .items()
        .filter(|(_, point)| *point == max_points)
        .map(|(name, _)| name)
        .collect();

    if top_players.len() > 1 {
        // More than one player with the highest score indicates a tie
        return Ok(None);
    }

    let player_name = top_players[0];
    for player in players {
        if player.name == player_name {
            return Ok(Some(player.clone()));
        }
    }

    Err(Error::Value(format!(
        "points key '{player_name}' doesn't match passed Player names"
    )))
}

/// The snooker ruleset (Python `_Snooker`).
#[derive(Debug, Clone)]
pub struct Snooker {
    base: RulesetBase,
    /// The phase of the game (`ALTERNATING` until the last red is gone).
    pub phase: GamePhase,
}

/// The Python class name.
pub type _Snooker = Snooker;

impl Snooker {
    /// `_Snooker(players)`.
    pub fn new(players: Option<Vec<Player>>) -> Snooker {
        Snooker {
            base: RulesetBase::new(players, Self::initial_constraints()),
            phase: GamePhase::ALTERNATING,
        }
    }

    fn initial_constraints() -> ShotConstraints {
        ShotConstraints::new(
            BallInHandOptions::SEMICIRCLE,
            Some(vec!["white".to_owned()]),
            Some(vec!["white".to_owned()]),
            BallGroup::REDS.balls_vec(),
            false,
        )
    }

    /// `active_group`: the group of the current constraints' `hittable`.
    pub fn active_group(&self) -> Result<BallGroup> {
        BallGroup::get(&self.base.shot_constraints.hittable)
    }

    /// `self.score[name] += points`. Python keeps one `Counter` for
    /// `Ruleset.score` and the previous `ShotInfo.score`, so both change
    /// (quirk Q-D2).
    fn add_points(&mut self, name: &str, points: i64) {
        self.base.score.add_count(name, points);
        if let Some(info) = self.base.shot_info.as_mut() {
            info.score.add_count(name, points);
        }
    }

    /// The game score after the shot (`get_score`): the points of a legal
    /// stroke for the active player, the foul points for the other player.
    pub fn get_score(&mut self, shot: &System, turn_over: bool, legal: bool) -> Result<Counter> {
        if legal && turn_over {
            return Ok(self.base.score.clone());
        } else if legal && !turn_over {
            let potted_ids = get_pocketed_ball_ids_during_shot(shot, None)?;
            if potted_ids.iter().any(|ball_id| ball_id == "white") {
                return Err(Error::Assertion(
                    "Legal shot with white ball pocketed?".to_owned(),
                ));
            }

            if self.active_group()? == BallGroup::REDS {
                for ball_id in &potted_ids {
                    if !BallGroup::REDS.balls().contains(&ball_id.as_str()) {
                        return Err(Error::Assertion("Legal shot with non-red?".to_owned()));
                    }
                    let name = self.active_player()?.name.clone();
                    self.add_points(&name, ball_info(ball_id)?.points);
                }
            } else {
                if potted_ids.len() != 1 {
                    return Err(Error::Assertion(
                        "Only one ball can be potted on colors".to_owned(),
                    ));
                }
                let ball_id = &potted_ids[0];
                if !BallGroup::COLORS.balls().contains(&ball_id.as_str()) {
                    return Err(Error::Assertion(String::new()));
                }
                let name = self.active_player()?.name.clone();
                self.add_points(&name, ball_info(ball_id)?.points);
            }
        } else {
            let mut offending_balls: Vec<String> = Vec::new();
            let mut add = |ball_id: String| {
                if !offending_balls.contains(&ball_id) {
                    offending_balls.push(ball_id);
                }
            };
            get_pocketed_ball_ids_during_shot(shot, None)?
                .into_iter()
                .for_each(&mut add);
            get_off_table_ball_ids_during_shot(shot, None)?
                .into_iter()
                .for_each(&mut add);
            add("white".to_owned());
            if let Some(first_hit) = get_id_of_first_ball_hit(shot, "white")? {
                add(first_hit);
            }
            if self.base.shot_constraints.call_shot {
                let Some(ball_call) = self.base.shot_constraints.ball_call.clone() else {
                    return Err(Error::Assertion(String::new()));
                };
                add(ball_call);
            }

            let name = self.last_player()?.name.clone();
            self.add_points(&name, get_foul_points(&offending_balls)?);
        }

        Ok(self.base.score.clone())
    }
}

impl Default for Snooker {
    fn default() -> Self {
        Snooker::new(None)
    }
}

impl Ruleset for Snooker {
    fn base(&self) -> &RulesetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }

    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo> {
        let (legal, reason) = is_legal(shot, &self.base.shot_constraints)?;
        let turn_over = is_turn_over(shot, &self.base.shot_constraints, legal)?;
        let game_over = is_game_over(shot, legal)?;
        let score = self.get_score(shot, turn_over, legal)?;
        let winner = decide_winner(&self.base.players, &score, game_over)?;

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
        Self::initial_constraints()
    }

    fn next_shot_constraints(&mut self, shot: &System) -> Result<ShotConstraints> {
        let (legal, turn_over) = {
            let info = self.base.shot_info()?;
            (info.legal, info.turn_over)
        };
        self.phase = game_phase(shot, legal)?;

        let gets_ball_in_hand = is_cue_ball_out_of_play(shot)?;

        let ball_group = if turn_over {
            get_next_player_ball_group(shot)?
        } else {
            get_continued_player_ball_group(shot, &self.base.shot_constraints)?
        };

        let (hittable, call_shot, ball_call);
        if self.phase == GamePhase::ALTERNATING {
            hittable = ball_group.balls_vec();
            call_shot = ball_group == BallGroup::COLORS;
            ball_call = None;
        } else {
            let lowest = get_lowest_pottable(shot)?;
            hittable = vec![lowest.clone()];
            call_shot = true;
            ball_call = Some(lowest);
        }

        // FIXME Currently, the GUI requires calling a pocket in addition to a ball.
        // Ideally, games could be made where a ball is called without a pocket. Until
        // then, just choose any pocket
        let pocket_call = "lb";

        Ok(ShotConstraints {
            ball_in_hand: if gets_ball_in_hand {
                BallInHandOptions::SEMICIRCLE
            } else {
                BallInHandOptions::NONE
            },
            movable: Some(if gets_ball_in_hand {
                vec!["white".to_owned()]
            } else {
                Vec::new()
            }),
            cueable: Some(vec!["white".to_owned()]),
            hittable,
            call_shot,
            ball_call,
            pocket_call: Some(pocket_call.to_owned()),
        })
    }

    /// Spot the colours that left the table, and the cue ball if it did.
    ///
    /// Colours still in the game are spotted under Rule 7, whether potted, pocketed on
    /// a foul or forced off the table. Reds are never replaced (Rule 3(i)). The cue
    /// ball is placed in the D for the player in-hand to position.
    ///
    /// The phase read here is the one of the previous shot: `next_shot_constraints`
    /// updates it after `respot_balls` (as upstream).
    fn respot_balls(&mut self, shot: &mut System) -> Result<()> {
        let colours: Vec<String> = if self.phase == GamePhase::ALTERNATING {
            BallGroup::COLORS.balls_vec()
        } else {
            let Some(ball_call) = self.base.shot_constraints.ball_call.clone() else {
                return Err(Error::Assertion(String::new()));
            };
            get_color_balls_to_be_potted(shot, self.base.shot_info()?.legal, &ball_call)?
        };

        let on_table = get_ball_ids_on_table(shot, false, None)?;
        let to_spot: Vec<String> = colours
            .into_iter()
            .filter(|c| !on_table.contains(c))
            .collect();
        spot_colours(shot, &to_spot)?;
        if !on_table.contains("white") {
            spot_cue_ball(shot)?;
        }
        Ok(())
    }

    /// Override of `process_shot` that adds log messages.
    fn process_shot(&mut self, shot: &mut System) -> Result<()> {
        process_shot_base(self, shot)?;

        let ball_ids = get_pocketed_ball_ids_during_shot(shot, Some(&["white"]))?;
        let (legal, turn_over, reason) = {
            let info = self.base.shot_info()?;
            (info.legal, info.turn_over, info.reason.clone())
        };
        if !ball_ids.is_empty() {
            let sentiment = if turn_over { "neutral" } else { "good" };
            self.base.log.add_msg(
                format!("Ball(s) potted: {}", ball_ids.join(", ")),
                sentiment,
                false,
            );
        }

        if !legal {
            self.base
                .log
                .add_msg(format!("Illegal shot! {reason}"), "bad", false);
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
            "Snooker copy needs to be implemented".to_owned(),
        ))
    }
}
