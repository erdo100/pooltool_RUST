//! Port of pooltool/ruleset/sandbox.py
//!
//! Work package C23 (see `port/packages.md`).

use crate::compat::python::Counter;
use crate::constants::is_out_of_play;
use crate::error::{Error, Result};
use crate::ruleset::datatypes::{
    BallInHandOptions, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo, process_shot_base,
};
use crate::ruleset::utils::{get_pocketed_ball_ids_during_shot, respot};
use crate::system::datatypes::System;

/// The ruleset without rules (`get_ruleset(game, enforce_rules=False)`): every
/// shot is legal, the turn never changes, nobody scores and the game never ends.
#[derive(Debug, Clone)]
pub struct RulelessMode {
    base: RulesetBase,
}

/// The Python class name.
#[allow(non_camel_case_types)]
pub type _RulelessMode = RulelessMode;

impl RulelessMode {
    /// `_RulelessMode(players)`.
    pub fn new(players: Option<Vec<Player>>) -> RulelessMode {
        RulelessMode {
            base: RulesetBase::new(players, Self::constraints()),
        }
    }

    fn constraints() -> ShotConstraints {
        ShotConstraints::new(BallInHandOptions::ANYWHERE, None, None, Vec::new(), false)
    }
}

impl Default for RulelessMode {
    fn default() -> Self {
        RulelessMode::new(None)
    }
}

impl Ruleset for RulelessMode {
    fn base(&self) -> &RulesetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }

    fn build_shot_info(&mut self, _shot: &System) -> Result<ShotInfo> {
        Ok(ShotInfo {
            player: self.active_player()?.clone(),
            legal: true,
            reason: String::new(),
            turn_over: false,
            game_over: false,
            winner: None,
            score: Counter::new(),
            rerack: false,
        })
    }

    fn initial_shot_constraints(&self) -> ShotConstraints {
        Self::constraints()
    }

    fn next_shot_constraints(&mut self, _shot: &System) -> Result<ShotConstraints> {
        Ok(self.initial_shot_constraints())
    }

    /// Only the cue ball is respotted, on the head spot, when it is out of play
    /// (quirk Q-S1: any other ball that left stays gone).
    fn respot_balls(&mut self, shot: &mut System) -> Result<()> {
        let ids: Vec<String> = shot.balls.keys().cloned().collect();
        for ball_id in ids {
            if ball_id == shot.cue.cue_ball_id && is_out_of_play(shot.balls[&ball_id].state.s) {
                let (w, l) = (shot.table.w()?, shot.table.l()?);
                respot(shot, &ball_id, w / 2.0, l * 1.0 / 4.0, None)?;
            }
        }
        Ok(())
    }

    /// Override of `process_shot` that adds the log message for potted balls.
    fn process_shot(&mut self, shot: &mut System) -> Result<()> {
        process_shot_base(self, shot)?;

        let ball_ids = get_pocketed_ball_ids_during_shot(shot, None)?;
        if !ball_ids.is_empty() {
            self.base.log.add_msg(
                format!("Ball(s) potted: {}", ball_ids.join(", ")),
                "neutral",
                false,
            );
        }
        Ok(())
    }

    fn copy(&self) -> Result<Box<dyn Ruleset>> {
        Err(Error::NotImplemented(
            "RulelessMode copy needs to be implemented".to_owned(),
        ))
    }
}
