//! Port of pooltool/ruleset/snooker/utils.py
//!
//! Work package C26 (see `port/packages.md`).
//!
//! Python's `Iterable[str]` parameters become slices, `tuple[str, ...]`
//! constraints become `&[String]`; `AssertionError`/`KeyError`/`ValueError` are
//! the matching [`Error`] variants.

use crate::error::{Error, Result};
use crate::ruleset::datatypes::ShotConstraints;
use crate::ruleset::snooker::balls::{BallGroup, BallInfo, ball_info, ball_infos, ball_infos_dict};
use crate::ruleset::utils::{
    get_ball_ids_on_table, get_out_of_play_ball_ids, get_pocketed_ball_ids_during_shot,
    is_ball_occupying, is_ball_off_table, is_ball_pocketed, is_target_group_hit_first, respot,
    spot_ball,
};
use crate::str_enum;
use crate::system::datatypes::System;

str_enum! {
    /// Why a stroke was a foul (`Reason`; `""` for none).
    pub enum Reason {
        NONE = "",
        CUE_POCKETED = "Cue ball in pocket!",
        CUE_OFF_TABLE = "Cue ball forced off the table!",
        NO_BALL_HIT = "No ball contacted!",
        OFF_BALL_HIT_FIRST = "First contact made with a ball that's not on!",
        OFF_BALL_POCKETED = "Pocketed a ball that's not on!",
        BALL_OFF_TABLE = "Forced a ball off the table!",
    }
}

/// Whether the cue ball was pocketed or forced off the table (Section 2 Rule 9).
pub fn is_cue_ball_out_of_play(shot: &System) -> Result<bool> {
    Ok(is_ball_pocketed(shot, "white")? || is_ball_off_table(shot, "white")?)
}

/// The spot a colour, or the cue ball, starts the frame on.
///
/// `AssertionError` for a ball without a spot (the reds), `KeyError` for an
/// unknown id.
pub fn spot_of(shot: &System, ball_id: &str) -> Result<(f64, f64)> {
    let relative = ball_info(ball_id)?.respot;
    let Some(relative) = relative else {
        return Err(Error::Assertion(format!("'{ball_id}' has no spot")));
    };
    Ok((relative.0 * shot.table.w()?, relative.1 * shot.table.l()?))
}

/// Spot a colour (Section 3 Rule 7).
///
/// The colour goes on its own spot, or if that is occupied on the highest value spot
/// available (7(e)). If every spot is occupied it goes as near to its own spot as
/// possible toward the top cushion (7(g)), or, failing room there, on the centre line
/// below its spot (7(h)). It must not touch another ball (7(i)).
pub fn spot_colour(shot: &mut System, ball_id: &str) -> Result<()> {
    let own = spot_of(shot, ball_id)?;
    if is_ball_occupying(shot, ball_id, own.0, own.1)?.is_none() {
        return respot(shot, ball_id, own.0, own.1, None);
    }

    // `sorted(COLORS.balls, key=lambda c: -points)` (stable)
    let mut others: Vec<(i64, &str)> = Vec::new();
    for other in BallGroup::COLORS.balls() {
        others.push((-ball_info(other)?.points, other));
    }
    others.sort_by_key(|(key, _)| *key);

    for (_, other) in others {
        let (x, y) = spot_of(shot, other)?;
        if is_ball_occupying(shot, ball_id, x, y)?.is_none() {
            return respot(shot, ball_id, x, y, None);
        }
    }

    spot_ball(shot, ball_id, own, true)
}

/// Spot several colours, the highest value first (Section 3 Rule 7(f)).
pub fn spot_colours<S: AsRef<str>>(shot: &mut System, ball_ids: &[S]) -> Result<()> {
    let mut keyed: Vec<(i64, &str)> = Vec::with_capacity(ball_ids.len());
    for ball_id in ball_ids {
        keyed.push((-ball_info(ball_id.as_ref())?.points, ball_id.as_ref()));
    }
    keyed.sort_by_key(|(key, _)| *key);

    for (_, ball_id) in keyed {
        spot_colour(shot, ball_id)?;
    }
    Ok(())
}

/// Place the cue ball in the D, ready for the player in-hand to move it.
pub fn spot_cue_ball(shot: &mut System) -> Result<()> {
    let spot = spot_of(shot, "white")?;
    spot_ball(shot, "white", spot, false)
}

/// Get next player's ball-group.
pub fn get_next_player_ball_group(shot: &System) -> Result<BallGroup> {
    if are_reds_done(shot)? {
        return Ok(BallGroup::COLORS);
    }

    Ok(BallGroup::REDS)
}

/// Get the same player's ball-group for next shot.
pub fn get_continued_player_ball_group(
    shot: &System,
    constraints: &ShotConstraints,
) -> Result<BallGroup> {
    if are_reds_done(shot)? {
        return Ok(BallGroup::COLORS);
    }

    let curr_group = BallGroup::get(&constraints.hittable)?;
    Ok(if curr_group == BallGroup::REDS {
        BallGroup::COLORS
    } else {
        BallGroup::REDS
    })
}

/// Have all reds been sunk (by end of shot).
///
/// Better to calculate if reds are on the table, rather than if all reds are in the
/// pocket, since some variants of snooker use less reds.
pub fn are_reds_done(shot: &System) -> Result<bool> {
    let reds = BallGroup::REDS.balls();
    Ok(!get_ball_ids_on_table(shot, false, None)?
        .iter()
        .any(|ball| reds.contains(&ball.as_str())))
}

str_enum! {
    /// Which phase is the game currently in?
    ///
    /// Attributes:
    /// - `ALTERNATING`: There are reds on the table and players alternate between
    ///   potting reds and potting colors.
    /// - `SEQUENTIAL`: Means the colors must be potted in order.
    pub enum GamePhase {
        SEQUENTIAL = "sequential",
        ALTERNATING = "alternating",
    }
}

/// The phase after the shot: `ALTERNATING` while reds are on the table or on the
/// transitional shot, `SEQUENTIAL` after.
pub fn game_phase(shot: &System, legal: bool) -> Result<GamePhase> {
    if !are_reds_done(shot)? {
        return Ok(GamePhase::ALTERNATING);
    }

    Ok(if is_transition_to_sequential_mode(shot, legal)? {
        GamePhase::ALTERNATING
    } else {
        GamePhase::SEQUENTIAL
    })
}

/// Returns whether game is transitioning from alternating phase to sequential phase.
///
/// Inbetween `GamePhase::ALTERNATING` and `GamePhase::SEQUENTIAL`, there is a
/// _potential_ transitional shot, which occurs when the player legally pots the last
/// red, and gets their pick of any color ball before sequential mode begins, even
/// though there are no reds on the table. This function returns whether or not that
/// transitional shot is about to occur by counting the number of reds on the table
/// before and after the shot, as well as wheher or not the player's shot was legal.
pub fn is_transition_to_sequential_mode(shot: &System, legal: bool) -> Result<bool> {
    let red_sunk = get_pocketed_ball_ids_during_shot(shot, None)?
        .iter()
        .any(|ball_id| ball_id.starts_with("red_"));

    Ok(are_reds_done(shot)? && red_sunk && legal)
}

/// Whether only the cue ball and the black were on the table at the start.
pub fn on_final_black(shot: &System) -> Result<bool> {
    let balls_on_table_t0 = get_ball_ids_on_table(shot, true, None)?;
    Ok(balls_on_table_t0.len() == 2
        && balls_on_table_t0.contains("white")
        && balls_on_table_t0.contains("black"))
}

/// Get all balls that are 'on'.
///
/// If player is on reds, all reds are on. If player is on colors, the called color is
/// on[1]. Which ball(s) is/are on is different than `constraints.hittable`, which
/// states the group of balls the player _could_ hit, whereas `get_on_balls` says which
/// balls the player has _chosen_ to hit. Sometimes these are the same.
///
/// [1] If the player is shooting in sequential mode, whereby players pot the colored
/// balls in order, there is no need to call the ball because the on ball is the lowest
/// value colored on the table.
pub fn get_on_balls(constraints: &ShotConstraints) -> Result<Vec<String>> {
    if BallGroup::get(&constraints.hittable)? == BallGroup::COLORS && constraints.hittable.len() > 1
    {
        // Player is in alternate mode and on colors, meaning they must elect a ball
        if !constraints.call_shot {
            return Err(Error::Assertion(
                "Call shot must be true in this instance".to_owned(),
            ));
        }
        let Some(ball_call) = &constraints.ball_call else {
            return Err(Error::Assertion(
                "Ball must be called by this point".to_owned(),
            ));
        };
        return Ok(vec![ball_call.clone()]);
    }

    Ok(constraints.hittable.clone())
}

/// Whether a ball that is not on (or the cue ball excepted) was pocketed.
pub fn is_off_ball_pocketed(shot: &System, constraints: &ShotConstraints) -> Result<bool> {
    let on_balls = get_on_balls(constraints)?;
    let mut exclude: Vec<&str> = on_balls.iter().map(String::as_str).collect();
    exclude.push("white");
    Ok(!get_pocketed_ball_ids_during_shot(shot, Some(&exclude))?.is_empty())
}

/// Whether the cue ball first hit a ball that is not on.
pub fn is_off_ball_hit_first(shot: &System, constraints: &ShotConstraints) -> Result<bool> {
    Ok(!is_target_group_hit_first(
        shot,
        &get_on_balls(constraints)?,
        "white",
    )?)
}

/// The lowest colour in play now, after any spotting.
///
/// A colour pocketed on a foul or forced off the table is spotted before the next
/// stroke, so it is still the ball on.
pub fn get_lowest_pottable(shot: &System) -> Result<String> {
    let out_of_play = get_out_of_play_ball_ids(shot);
    let ball_ids: Vec<&String> = shot
        .balls
        .keys()
        .filter(|ball_id| !out_of_play.contains(ball_id))
        .collect();
    let infos = ball_infos(Some(ball_ids.as_slice()))?;

    // `min(..., key=points)` keeps the first of equal keys.
    let mut lowest = None;
    for info in infos.values().filter(|info| info.color) {
        if lowest.is_none_or(|l: &BallInfo| info.points < l.points) {
            lowest = Some(info);
        }
    }
    lowest
        .map(|info| info.id.clone())
        .ok_or_else(|| Error::Value("min() iterable argument is empty".to_owned()))
}

/// Returns all color balls that still need to be potted.
pub fn get_color_balls_to_be_potted(
    shot: &System,
    legal: bool,
    ball_call: &str,
) -> Result<Vec<String>> {
    let mut color_balls_to_be_potted = Vec::new();
    for (ball_id, info) in ball_infos_dict() {
        if info.color && info.points >= ball_info(&get_lowest_pottable(shot)?)?.points {
            color_balls_to_be_potted.push(ball_id.clone());
        }
    }

    if !legal && (is_ball_pocketed(shot, ball_call)? || is_ball_off_table(shot, ball_call)?) {
        // If player potted on-ball illegally, must be re-spotted and re-potted
        color_balls_to_be_potted.push(ball_call.to_owned());
    }

    Ok(color_balls_to_be_potted)
}

/// Return the number of points for the foul: at least 4, else the value of the
/// most valuable ball involved. `ValueError` without balls, `KeyError` for an
/// unknown id.
pub fn get_foul_points<S: AsRef<str>>(offending_balls: &[S]) -> Result<i64> {
    let mut highest: Option<i64> = None;
    for ball_id in offending_balls {
        let points = ball_info(ball_id.as_ref())?.points;
        highest = Some(highest.map_or(points, |h| h.max(points)));
    }
    let highest =
        highest.ok_or_else(|| Error::Value("max() iterable argument is empty".to_owned()))?;
    Ok(4.max(highest))
}
