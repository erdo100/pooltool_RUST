//! Port of pooltool/ruleset/datatypes.py
//!
//! Work package C23 (see `port/packages.md`).
//!
//! The abstract base class `Ruleset` becomes the trait [`Ruleset`] plus the
//! struct [`RulesetBase`] that holds the attributes every ruleset shares
//! (`port/types.md` C.11). A concrete game owns a `RulesetBase`, returns it from
//! `base()` / `base_mut()`, and implements the five abstract methods. Where a
//! Python subclass calls `super().process_shot(shot)` or `super().advance(shot)`
//! the Rust override calls [`process_shot_base`] or [`advance_base`].
//!
//! Quirk Q-D2 (`Counter` aliasing): Python's `process_shot` stores the very same
//! `Counter` object in `ShotInfo.score` and `Ruleset.score`. Here
//! [`process_shot_base`] stores a copy in `Ruleset.score`; a game that mutates
//! `self.score` in place and wants the old `ShotInfo` to change with it (the
//! three-cushion, sum-to-three and snooker rulesets) has to write the mutation
//! to `shot_info.score` as well, at the place where it is observable.

use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;

use crate::ai::action::Action;
use crate::compat::IndexMap;
use crate::compat::python::{Counter, int_mod};
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::str_enum;
use crate::system::datatypes::System;
use crate::utils::Timer;

/// `AIPlayer` (a `Protocol`): an automatic player.
pub trait AIPlayer: Send + Sync {
    /// Decide on an action. `callback` receives intermediate actions.
    fn decide(
        &self,
        system: &System,
        game: &dyn Ruleset,
        callback: Option<&mut dyn FnMut(&Action)>,
    ) -> Action;

    /// Apply an action to the system.
    fn apply(&self, system: &mut System, action: &Action);
}

/// A player.
///
/// Attributes:
/// - `name`: Player's name.
/// - `ai`: Not implemented yet...
#[derive(Clone)]
pub struct Player {
    /// Player's name.
    pub name: String,
    /// The automatic player, if any (`None` by default).
    pub ai: Option<Arc<dyn AIPlayer>>,
}

impl Player {
    /// `Player(name)`: `ai = None`.
    pub fn new(name: impl Into<String>) -> Player {
        Player {
            name: name.into(),
            ai: None,
        }
    }

    /// `Player(name, ai)`.
    pub fn with_ai(name: impl Into<String>, ai: Arc<dyn AIPlayer>) -> Player {
        Player {
            name: name.into(),
            ai: Some(ai),
        }
    }

    /// `is_ai`: `ai is not None`.
    pub fn is_ai(&self) -> bool {
        self.ai.is_some()
    }
}

impl fmt::Debug for Player {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Player")
            .field("name", &self.name)
            .field("ai", &self.ai.as_ref().map(|_| "<AIPlayer>"))
            .finish()
    }
}

impl PartialEq for Player {
    /// attrs `==`: the names and the `ai` objects (identity, as Python's default
    /// object equality).
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && match (&self.ai, &other.ai) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
}

/// One entry of [`Log::msgs`] (Python: a `dict` with exactly these keys).
#[derive(Debug, Clone, PartialEq)]
pub struct LogMsg {
    /// `timer.timestamp()`.
    pub time: SystemTime,
    /// `timer.time_elapsed()`, `"HH:MM:SS"`.
    pub elapsed: String,
    /// The message text.
    pub msg: String,
    /// Whether the message is quiet (does not set [`Log::update`]).
    pub quiet: bool,
    /// `"neutral"`, `"good"` or `"bad"`.
    pub sentiment: String,
    /// Always `False` when created.
    pub broadcast: bool,
}

/// The message log of a game.
#[derive(Debug, Clone)]
pub struct Log {
    /// The messages, oldest first.
    pub msgs: Vec<LogMsg>,
    /// Measures `elapsed` (`Timer.factory`).
    pub timer: Timer,
    /// Set when a non-quiet message is added (`False` by default).
    pub update: bool,
}

impl Default for Log {
    fn default() -> Self {
        Log::new()
    }
}

impl Log {
    /// `Log()`.
    pub fn new() -> Log {
        Log {
            msgs: Vec::new(),
            timer: Timer::factory(),
            update: false,
        }
    }

    /// `add_msg(msg, sentiment, quiet)`; Python's defaults are
    /// `sentiment="neutral"` and `quiet=False`.
    pub fn add_msg(&mut self, msg: impl Into<String>, sentiment: &str, quiet: bool) {
        self.msgs.push(LogMsg {
            time: Timer::timestamp(),
            elapsed: self.timer.time_elapsed(),
            msg: msg.into(),
            quiet,
            sentiment: sentiment.to_owned(),
            broadcast: false,
        });

        if !quiet {
            self.update = true;
        }
    }

    /// `copy()`: `attrs.evolve` with a deep-copied timer and messages (`update`
    /// is kept).
    pub fn copy(&self) -> Log {
        self.clone()
    }
}

str_enum! {
    /// Whether and where the player may place the cue ball by hand.
    pub enum BallInHandOptions {
        NONE = "none",
        ANYWHERE = "anywhere",
        BEHIND_LINE = "behind_line",
        SEMICIRCLE = "semicircle",
    }
}

/// Constraints for a player's upcoming shot.
///
/// Attributes:
/// - `ball_in_hand`: If and how the player can place the cue ball by hand.
/// - `movable`: Identifiers of balls the player may move before the shot. `None`:
///   all balls are movable.
/// - `cueable`: Identifiers of balls that can be struck by the cue. `None`: all
///   balls are cueable.
/// - `hittable`: Identifiers of balls that must be hit for the shot to be legal
///   (a Python tuple).
/// - `call_shot`: Whether the shot must be called.
/// - `ball_call`: The ball the player has called, if any.
/// - `pocket_call`: The pocket the player has called, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotConstraints {
    /// See the struct docs.
    pub ball_in_hand: BallInHandOptions,
    /// See the struct docs.
    pub movable: Option<Vec<String>>,
    /// See the struct docs.
    pub cueable: Option<Vec<String>>,
    /// See the struct docs.
    pub hittable: Vec<String>,
    /// See the struct docs.
    pub call_shot: bool,
    /// See the struct docs (`None` by default).
    pub ball_call: Option<String>,
    /// See the struct docs (`None` by default).
    pub pocket_call: Option<String>,
}

impl ShotConstraints {
    /// `ShotConstraints(ball_in_hand, movable, cueable, hittable, call_shot)`
    /// with `ball_call = pocket_call = None`.
    pub fn new(
        ball_in_hand: BallInHandOptions,
        movable: Option<Vec<String>>,
        cueable: Option<Vec<String>>,
        hittable: Vec<String>,
        call_shot: bool,
    ) -> ShotConstraints {
        ShotConstraints {
            ball_in_hand,
            movable,
            cueable,
            hittable,
            call_shot,
            ball_call: None,
            pocket_call: None,
        }
    }

    /// `cueball(balls)`: the cue ball id. Without `cueable`: the first of
    /// `"cue"`, `"white"`, `"yellow"` that is among the balls, else the first
    /// ball. `AssertionError` if `balls` is empty (and `cueable` is `None`);
    /// `IndexError` for an empty `cueable` list.
    pub fn cueball(&self, balls: &IndexMap<String, Ball>) -> Result<String> {
        match &self.cueable {
            None => {
                if balls.is_empty() {
                    return Err(Error::Assertion(String::new()));
                }

                for cue in ["cue", "white", "yellow"] {
                    if balls.contains_key(cue) {
                        return Ok(cue.to_owned());
                    }
                }

                // `next(iter(balls))`
                Ok(balls.keys().next().cloned().unwrap_or_default())
            }
            Some(cueable) => cueable
                .first()
                .cloned()
                .ok_or_else(|| Error::Index("list index out of range".to_owned())),
        }
    }

    /// `can_shoot()`: `call_shot and ball_call is not None and pocket_call is not
    /// None or not call_shot`.
    pub fn can_shoot(&self) -> bool {
        self.call_shot && self.ball_call.is_some() && self.pocket_call.is_some() || !self.call_shot
    }
}

/// Info about a played shot (frozen in Python).
///
/// Attributes:
/// - `player`: The player who played the shot.
/// - `legal`: Whether the shot was legal.
/// - `reason`: Why the shot was or was not legal.
/// - `turn_over`: Whether the player's turn is over.
/// - `game_over`: Whether the game is over as a result of the shot.
/// - `winner`: The winner; `None` if `game_over` is false.
/// - `score`: The total game score (tallied after the shot).
/// - `rerack`: Whether the balls are re-racked before the next shot.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotInfo {
    /// See the struct docs.
    pub player: Player,
    /// See the struct docs.
    pub legal: bool,
    /// See the struct docs (`""` for none).
    pub reason: String,
    /// See the struct docs.
    pub turn_over: bool,
    /// See the struct docs.
    pub game_over: bool,
    /// See the struct docs.
    pub winner: Option<Player>,
    /// See the struct docs.
    pub score: Counter,
    /// See the struct docs (`false` by default).
    pub rerack: bool,
}

/// The attributes every ruleset has (set in `Ruleset.__init__`).
#[derive(Debug, Clone)]
pub struct RulesetBase {
    /// The players, in seating order.
    pub players: Vec<Player>,
    /// Index of the active player.
    pub active_idx: usize,
    /// The game score.
    pub score: Counter,
    /// Number of shots played.
    pub shot_number: i64,
    /// Number of turns played.
    pub turn_number: i64,
    /// The constraints for the upcoming shot.
    pub shot_constraints: ShotConstraints,
    /// Python annotates `shot_info` without assigning it: `None` until the first
    /// `process_shot` (reading it earlier is an `AttributeError`).
    pub shot_info: Option<ShotInfo>,
    /// The message log.
    pub log: Log,
}

impl RulesetBase {
    /// `Ruleset.__init__(players)`. Python calls `self.initial_shot_constraints()`
    /// here; the game passes the result in `initial_shot_constraints`.
    pub fn new(
        players: Option<Vec<Player>>,
        initial_shot_constraints: ShotConstraints,
    ) -> RulesetBase {
        RulesetBase {
            players: players.unwrap_or_default(),
            active_idx: 0,
            score: Counter::new(),
            shot_number: 0,
            turn_number: 0,
            shot_constraints: initial_shot_constraints,
            shot_info: None,
            log: Log::new(),
        }
    }

    /// `self.shot_info` as Python reads it: `AttributeError` before the first shot.
    pub fn shot_info(&self) -> Result<&ShotInfo> {
        self.shot_info.as_ref().ok_or_else(|| {
            Error::Attribute("'Ruleset' object has no attribute 'shot_info'".to_owned())
        })
    }
}

/// Abstract base class for a pool game ruleset.
///
/// Defines the skeleton of a ruleset: player management, score tracking and shot
/// handling. Games implement the abstract methods.
pub trait Ruleset {
    /// The shared attributes.
    fn base(&self) -> &RulesetBase;

    /// The shared attributes, mutable.
    fn base_mut(&mut self) -> &mut RulesetBase;

    /// Construct the `ShotInfo` of the current shot: legality, turn over, game
    /// over and winner.
    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo>;

    /// The constraints of the next shot.
    fn next_shot_constraints(&mut self, shot: &System) -> Result<ShotConstraints>;

    /// The constraints of the first shot of the game.
    fn initial_shot_constraints(&self) -> ShotConstraints;

    /// Decide which balls are respotted, and respot them.
    fn respot_balls(&mut self, shot: &mut System) -> Result<()>;

    /// Copy the game state (`NotImplementedError` for most games).
    fn copy(&self) -> Result<Box<dyn Ruleset>>;

    /// `active_player`: `players[active_idx]` (`IndexError` without players).
    fn active_player(&self) -> Result<&Player> {
        let base = self.base();
        base.players
            .get(base.active_idx)
            .ok_or_else(|| Error::Index("list index out of range".to_owned()))
    }

    /// The last player who played before the active player.
    ///
    /// If no turns have occurred, meaning the active player is the first player to
    /// shoot in the game, this erroneously returns the last player in the player
    /// order (`ZeroDivisionError` without players).
    fn last_player(&self) -> Result<&Player> {
        let base = self.base();
        let n = base.players.len() as i64;
        let last_idx = int_mod(base.active_idx as i64 - 1, n)?;
        Ok(&base.players[last_idx as usize])
    }

    /// Sets the index for the next player: `active_idx = turn_number % len(players)`
    /// (`ZeroDivisionError` without players).
    fn set_next_player(&mut self) -> Result<()> {
        let base = self.base_mut();
        base.active_idx = int_mod(base.turn_number, base.players.len() as i64)? as usize;
        Ok(())
    }

    /// `player_order()`: the players from the current one until the last to play.
    fn player_order(&self) -> Result<Vec<&Player>> {
        let base = self.base();
        let n = base.players.len() as i64;
        let mut order = Vec::with_capacity(base.players.len());
        for i in 0..n {
            let idx = int_mod(base.turn_number + i, n)?;
            order.push(&base.players[idx as usize]);
        }
        Ok(order)
    }

    /// Processes the information of the shot just played. Games that override it
    /// call [`process_shot_base`] where Python calls `super().process_shot`.
    fn process_shot(&mut self, shot: &mut System) -> Result<()> {
        process_shot_base(self, shot)
    }

    /// Advances the game state after a shot has been processed. Games that
    /// override it call [`advance_base`] where Python calls `super().advance`.
    fn advance(&mut self, shot: &mut System) -> Result<()> {
        advance_base(self, shot)
    }

    /// `process_shot` followed by `advance`.
    fn process_and_advance(&mut self, shot: &mut System) -> Result<()> {
        self.process_shot(shot)?;
        self.advance(shot)
    }
}

/// `Ruleset.process_shot`: build the shot info, take its score, respot balls.
pub fn process_shot_base<R: Ruleset + ?Sized>(ruleset: &mut R, shot: &mut System) -> Result<()> {
    let shot_info = ruleset.build_shot_info(shot)?;
    let base = ruleset.base_mut();
    base.score = shot_info.score.clone();
    base.shot_info = Some(shot_info);
    ruleset.respot_balls(shot)
}

/// `Ruleset.advance`: after a game-ending shot only the log message is written;
/// otherwise the counters, the constraints, the cue ball and the active player
/// move on.
pub fn advance_base<R: Ruleset + ?Sized>(ruleset: &mut R, shot: &mut System) -> Result<()> {
    let (game_over, winner_name, turn_over) = {
        let info = ruleset.base().shot_info()?;
        (
            info.game_over,
            info.winner.as_ref().map(|w| w.name.clone()),
            info.turn_over,
        )
    };

    if game_over {
        let log = &mut ruleset.base_mut().log;
        match winner_name {
            Some(name) => log.add_msg(format!("Game over! {name} wins!"), "good", false),
            None => log.add_msg("Game over! Tie game!", "good", false),
        }
        return Ok(());
    }

    if turn_over {
        ruleset.base_mut().turn_number += 1;
    }
    ruleset.base_mut().shot_number += 1;

    let constraints = ruleset.next_shot_constraints(shot)?;
    ruleset.base_mut().shot_constraints = constraints;
    shot.cue.cue_ball_id = ruleset.base().shot_constraints.cueball(&shot.balls)?;
    ruleset.set_next_player()
}
