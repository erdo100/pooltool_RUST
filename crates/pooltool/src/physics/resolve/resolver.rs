//! Port of pooltool/physics/resolve/resolver.py
//!
//! Work package C21 (see `port/packages.md`).
//!
//! Resolve collisions and transitions.
//!
//! [`Resolver`] holds one strategy per event type (the eight slot enums of the
//! `resolve` subpackage, CONTRACT.md 2.7) and dispatches an [`Event`] to the
//! right one. It is also what users edit: [`Resolver::default`] loads the
//! resolver YAML of the config directory (`physics/resolver.yaml` for the 2D
//! engine, `physics/resolver_3d.yaml` for the 3D engine) and writes a default
//! one when the file is missing, malformed or out of date.
//!
//! Mutation: Python's `resolve(..., inplace=True)` of every strategy is the
//! only form the resolver uses, so the strategies here take `&mut` and change
//! the balls, pockets and cushions of the system in place (CONTRACT.md 2.8).

use std::path::{Path, PathBuf};

use crate::compat::python::float_repr;
use crate::config::paths;
use crate::constants;
use crate::error::{Error, Result};
use crate::events::datatypes::{AgentType, Event, EventType};
use crate::objects::ball::datatypes::Ball;
use crate::physics::resolve::ball_ball::friction::{
    AlciatoreBallBallFriction, BallBallFrictionStrategy,
};
use crate::physics::resolve::ball_ball::{
    BallBallCollisionStrategy, BallBallStrategy, FrictionalInelastic2D, FrictionalInelastic3D,
};
use crate::physics::resolve::ball_cushion::{
    BallCCushionStrategy, BallLCushionStrategy, StrongeCompliantCircular2D,
    StrongeCompliantCircular3D, StrongeCompliantLinear2D, StrongeCompliantLinear3D,
};
use crate::physics::resolve::ball_off_table::{BallOffTableStrategy, FreezeOffTable};
use crate::physics::resolve::ball_pocket::{BallPocketStrategy, CanonicalBallPocket};
use crate::physics::resolve::ball_table::{BallTableStrategy, FrictionalInelasticTable};
use crate::physics::resolve::serialize::register_serialize_hooks;
use crate::physics::resolve::stick_ball::{
    InstantaneousPoint2D, InstantaneousPoint3D, StickBallStrategy,
};
use crate::physics::resolve::transition::{BallTransitionStrategy, CanonicalTransition};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value, conversion};
use crate::system::datatypes::System;
use crate::utils::Run;

/// `RESOLVER_PATH`: the location of the 2D resolver YAML
/// (`<config dir>/physics/resolver.yaml`).
///
/// A function, because the config directory is found (and created) on first
/// use and not at import (CONTRACT.md 2.11, D2).
pub fn resolver_path() -> PathBuf {
    paths::physics_dir().join("resolver.yaml")
}

/// `RESOLVER_3D_PATH`: the location of the 3D resolver YAML
/// (`<config dir>/physics/resolver_3d.yaml`); see [`resolver_path`].
pub fn resolver_3d_path() -> PathBuf {
    paths::physics_dir().join("resolver_3d.yaml")
}

/// `VERSION`: the version of the resolver YAML. A file with another version is
/// replaced by the default.
pub const VERSION: i64 = 14;

/// The default 2D resolver.
///
/// This default resolver will be used and written to the resolver YAML if:
///
/// 1. There is no resolver YAML
/// 2. The resolver YAML is corrupt
/// 3. The resolver YAML version doesn't match [`VERSION`]
///
/// The resolver YAML is found at [`resolver_path`].
pub fn default_resolver() -> Resolver {
    Resolver {
        ball_ball: BallBallStrategy::FrictionalInelastic2D(FrictionalInelastic2D {
            friction: BallBallFrictionStrategy::Alciatore(AlciatoreBallBallFriction {
                a: 0.009951,
                b: 0.108,
                c: 1.088,
            }),
        }),
        ball_linear_cushion: BallLCushionStrategy::StrongeCompliantLinear2D(
            StrongeCompliantLinear2D { omega_ratio: 1.8 },
        ),
        ball_circular_cushion: BallCCushionStrategy::StrongeCompliantCircular2D(
            StrongeCompliantCircular2D { omega_ratio: 1.8 },
        ),
        ball_pocket: BallPocketStrategy::Canonical(CanonicalBallPocket::new()),
        stick_ball: StickBallStrategy::InstantaneousPoint2D(InstantaneousPoint2D {
            english_throttle: 1.0,
            squirt_throttle: 1.0,
        }),
        ball_table: BallTableStrategy::FrictionalInelastic(FrictionalInelasticTable::new(0.005)),
        ball_off_table: BallOffTableStrategy::Freeze(FreezeOffTable::new()),
        transition: BallTransitionStrategy::Canonical(CanonicalTransition::new()),
        version: Some(VERSION),
    }
}

/// The default 3D resolver.
///
/// The 3D counterpart of [`default_resolver`], with the same parameters but
/// strategies that keep vertical motion. It is written to
/// [`resolver_3d_path`] under the same conditions.
pub fn default_resolver_3d() -> Resolver {
    Resolver {
        ball_ball: BallBallStrategy::FrictionalInelastic3D(FrictionalInelastic3D {
            friction: BallBallFrictionStrategy::Alciatore(AlciatoreBallBallFriction {
                a: 0.009951,
                b: 0.108,
                c: 1.088,
            }),
        }),
        ball_linear_cushion: BallLCushionStrategy::StrongeCompliantLinear3D(
            StrongeCompliantLinear3D { omega_ratio: 1.8 },
        ),
        ball_circular_cushion: BallCCushionStrategy::StrongeCompliantCircular3D(
            StrongeCompliantCircular3D { omega_ratio: 1.8 },
        ),
        ball_pocket: BallPocketStrategy::Canonical(CanonicalBallPocket::new()),
        stick_ball: StickBallStrategy::InstantaneousPoint3D(InstantaneousPoint3D {
            english_throttle: 1.0,
            squirt_throttle: 1.0,
        }),
        ball_table: BallTableStrategy::FrictionalInelastic(FrictionalInelasticTable::new(0.005)),
        ball_off_table: BallOffTableStrategy::Freeze(FreezeOffTable::new()),
        transition: BallTransitionStrategy::Canonical(CanonicalTransition::new()),
        version: Some(VERSION),
    }
}

/// A physics engine component that characterizes event resolution.
///
/// Important: for everything you need to know about this class, see the
/// "Modular Physics" page of the pooltool documentation.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolver {
    pub ball_ball: BallBallStrategy,
    pub ball_linear_cushion: BallLCushionStrategy,
    pub ball_circular_cushion: BallCCushionStrategy,
    pub ball_pocket: BallPocketStrategy,
    pub stick_ball: StickBallStrategy,
    pub ball_table: BallTableStrategy,
    pub ball_off_table: BallOffTableStrategy,
    pub transition: BallTransitionStrategy,
    /// `version: int | None = None`.
    pub version: Option<i64>,
}

/// The `KeyError` of `mapping[key]`: the message is the repr of the key.
fn key_error(key: &str) -> Error {
    Error::Key(format!("'{key}'"))
}

/// `ids[i]`: `IndexError` when the event has too few agents.
fn nth_id(ids: &[String], i: usize) -> Result<&str> {
    ids.get(i)
        .map(String::as_str)
        .ok_or_else(|| Error::Index("list index out of range".into()))
}

/// `shot.balls[id]`.
fn ball_mut<'a>(shot: &'a mut System, id: &str) -> Result<&'a mut Ball> {
    shot.balls.get_mut(id).ok_or_else(|| key_error(id))
}

impl Resolver {
    /// `Resolver(ball_ball, ball_linear_cushion, ball_circular_cushion,
    /// ball_pocket, stick_ball, ball_table, ball_off_table, transition,
    /// version=None)`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ball_ball: BallBallStrategy,
        ball_linear_cushion: BallLCushionStrategy,
        ball_circular_cushion: BallCCushionStrategy,
        ball_pocket: BallPocketStrategy,
        stick_ball: StickBallStrategy,
        ball_table: BallTableStrategy,
        ball_off_table: BallOffTableStrategy,
        transition: BallTransitionStrategy,
        version: Option<i64>,
    ) -> Resolver {
        Resolver {
            ball_ball,
            ball_linear_cushion,
            ball_circular_cushion,
            ball_pocket,
            stick_ball,
            ball_table,
            ball_off_table,
            transition,
            version,
        }
    }

    /// Resolve an event for a system.
    ///
    /// The event's agents get their `initial` states before and their `final`
    /// states after the resolution, the colliding balls get `state.t =
    /// event.time` (not the transitioning ball), and every ball agent is
    /// checked with [`_verify_ball_height`] afterwards. A `NONE` event only
    /// records the initial states.
    ///
    /// Errors: `KeyError` for an agent id the system does not have,
    /// `IndexError` for an event with too few agents, `SimulateError` for a
    /// ball below the table or floating above it, and whatever the strategy
    /// raises. As upstream, the system is left changed when an error is
    /// raised half way.
    pub fn resolve(&self, shot: &mut System, event: &mut Event) -> Result<()> {
        _snapshot_initial(shot, event)?;

        let ids = event.ids();

        if event.event_type == EventType::NONE {
            return Ok(());
        } else if event.event_type.is_transition() {
            let ball = ball_mut(shot, nth_id(&ids, 0)?)?;
            self.transition.resolve(ball, event.event_type)?;
        } else if event.event_type == EventType::BALL_BALL {
            let id1 = nth_id(&ids, 0)?;
            if !shot.balls.contains_key(id1) {
                return Err(key_error(id1));
            }
            let id2 = nth_id(&ids, 1)?;
            if !shot.balls.contains_key(id2) {
                return Err(key_error(id2));
            }
            if id1 == id2 {
                // Python hands the one object to the strategy twice; two
                // `&mut` to one ball cannot be written down. The detector
                // never makes such an event (see the handoff of C21).
                return Err(Error::Value(format!(
                    "ball-ball event with the one ball '{id1}' twice"
                )));
            }
            let [ball1, ball2] = shot.balls.get_disjoint_mut([id1, id2]);
            let (ball1, ball2) = (ball1.expect("checked above"), ball2.expect("checked above"));
            BallBallCollisionStrategy::resolve(&self.ball_ball, ball1, ball2)?;
            ball1.state.t = event.time;
            ball2.state.t = event.time;
        } else if event.event_type == EventType::BALL_LINEAR_CUSHION {
            let id_ball = nth_id(&ids, 0)?;
            if !shot.balls.contains_key(id_ball) {
                return Err(key_error(id_ball));
            }
            let id_cushion = nth_id(&ids, 1)?;
            let cushion = shot
                .table
                .cushion_segments
                .linear
                .get(id_cushion)
                .ok_or_else(|| key_error(id_cushion))?;
            let ball = shot.balls.get_mut(id_ball).expect("checked above");
            self.ball_linear_cushion.resolve(ball, cushion)?;
            ball.state.t = event.time;
        } else if event.event_type == EventType::BALL_CIRCULAR_CUSHION {
            let id_ball = nth_id(&ids, 0)?;
            if !shot.balls.contains_key(id_ball) {
                return Err(key_error(id_ball));
            }
            let id_cushion = nth_id(&ids, 1)?;
            let cushion_jaw = shot
                .table
                .cushion_segments
                .circular
                .get(id_cushion)
                .ok_or_else(|| key_error(id_cushion))?;
            let ball = shot.balls.get_mut(id_ball).expect("checked above");
            self.ball_circular_cushion.resolve(ball, cushion_jaw)?;
            ball.state.t = event.time;
        } else if event.event_type == EventType::BALL_POCKET {
            let id_ball = nth_id(&ids, 0)?;
            if !shot.balls.contains_key(id_ball) {
                return Err(key_error(id_ball));
            }
            let id_pocket = nth_id(&ids, 1)?;
            let pocket = shot
                .table
                .pockets
                .get_mut(id_pocket)
                .ok_or_else(|| key_error(id_pocket))?;
            let ball = shot.balls.get_mut(id_ball).expect("checked above");
            self.ball_pocket.resolve(ball, pocket);
            ball.state.t = event.time;
        } else if event.event_type == EventType::STICK_BALL {
            // `ids[0]` is the cue; the ball is `ids[1]`
            let _ = nth_id(&ids, 0)?;
            let id_ball = nth_id(&ids, 1)?;
            let ball = shot
                .balls
                .get_mut(id_ball)
                .ok_or_else(|| key_error(id_ball))?;
            self.stick_ball.resolve(&shot.cue, ball)?;
            ball.state.t = event.time;
        } else if event.event_type == EventType::BALL_TABLE {
            let ball = ball_mut(shot, nth_id(&ids, 0)?)?;
            self.ball_table.resolve(ball)?;
            ball.state.t = event.time;
        } else if event.event_type == EventType::BALL_OFF_TABLE {
            let ball = ball_mut(shot, nth_id(&ids, 0)?)?;
            self.ball_off_table.resolve(ball)?;
            ball.state.t = event.time;
        }

        for agent in &event.agents {
            if agent.agent_type == AgentType::BALL {
                let ball = shot
                    .balls
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                _verify_ball_height(ball, event)?;
            }
        }

        _snapshot_final(shot, event)
    }

    /// `save(path)`: write the resolver (the format follows the suffix of the
    /// path) and return the path.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        let path = path.as_ref().to_path_buf();
        conversion().unstructure_to(self, &path, None)?;
        Ok(path)
    }

    /// `load(path)`: read a resolver (`ClassValidationError` for a file that
    /// does not describe one).
    pub fn load(path: impl AsRef<Path>) -> Result<Resolver> {
        conversion().structure_from(path, None)
    }

    /// Load the resolver YAML for the requested dimensionality, creating it if
    /// absent.
    ///
    /// The 2D resolver lives at [`resolver_path`] and the 3D resolver at
    /// [`resolver_3d_path`]. A missing, malformed, or out-of-date file is
    /// replaced with the corresponding default.
    pub fn default(is_3d: bool) -> Result<Resolver> {
        if is_3d {
            return Resolver::_load_or_reset(&resolver_3d_path(), default_resolver_3d);
        }

        Resolver::_load_or_reset(&resolver_path(), default_resolver)
    }

    /// The loading rule of [`Resolver::default`] for any path and factory.
    ///
    /// * No file: the factory's resolver is written and returned.
    /// * A file that raises a `ClassValidationError` while structuring (also
    ///   the unknown or missing `model` of a slot, which cattrs wraps): a red
    ///   message with the error, the file moved to `.<name>` next to it, the
    ///   factory's resolver written.
    /// * A file whose `version` is not [`VERSION`] (also a missing one): a
    ///   yellow message, the file moved to `.<name>`, the factory's resolver
    ///   written.
    ///
    /// Other errors (a YAML syntax error, a top-level scalar, a file that
    /// cannot be read) are not caught, as upstream.
    pub fn _load_or_reset(path: &Path, factory: fn() -> Resolver) -> Result<Resolver> {
        if !path.exists() {
            let resolver = factory();
            resolver.save(path)?;
            return Ok(resolver);
        }

        let resolver = match Resolver::load(path) {
            Ok(resolver) => resolver,
            Err(e @ Error::Structure(_)) => {
                let dump_path = dump_path_of(path);
                Run::new().info(
                    &format!(
                        "{} is malformed and can't be loaded. It is being replaced with a \
                         default working version. Your version has been moved to {} if you \
                         want to diagnose it. Here is the error:\n{}: {}",
                        path.display(),
                        dump_path.display(),
                        e.python_name(),
                        e.message()
                    ),
                    "red",
                );
                move_file(path, &dump_path)?;
                let resolver = factory();
                resolver.save(path)?;
                resolver
            }
            Err(e) => return Err(e),
        };

        if resolver.version == Some(VERSION) {
            Ok(resolver)
        } else {
            let dump_path = dump_path_of(path);
            let version = match resolver.version {
                Some(v) => v.to_string(),
                None => "None".to_string(),
            };
            Run::new().info(
                &format!(
                    "{} has version {version}, which is not up to date with the most current \
                     version: {VERSION}. It will be replaced with the default. Your version \
                     has been moved to {}.",
                    path.display(),
                    dump_path.display()
                ),
                "yellow",
            );
            move_file(path, &dump_path)?;
            let resolver = factory();
            resolver.save(path)?;
            Ok(resolver)
        }
    }
}

/// `path.parent / f".{path.name}"`.
fn dump_path_of(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
        .join(format!(".{name}"))
}

/// `shutil.move(path, dump_path)`: a rename that replaces an existing target,
/// a copy and delete when the rename is not possible.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)
        .and_then(|_| std::fs::remove_file(from))
        .map_err(|e| Error::Io(format!("{e}: '{}'", from.display())))
}

/// Validate a ball's height after event resolution.
///
/// Balls that are neither pocketed nor off the table must sit at or above the
/// table plane.
///
/// Errors: `SimulateError` if the ball intersects with the playing surface, or
/// if a ball in an on-table motion state is floating above the table plane.
#[doc(hidden)]
pub fn _verify_ball_height(ball: &Ball, event: &Event) -> Result<()> {
    if constants::is_out_of_play(ball.state.s) {
        return Ok(());
    }

    let R = ball.params.R;
    let z = ball.state.rvw[0][2];

    if z < R {
        return Err(Error::Simulate(format!(
            "Ball '{}' is underground (z={}, R={}) after resolving {}",
            ball.id,
            float_repr(z),
            float_repr(R),
            event.repr()
        )));
    }

    if ball.state.s != constants::AIRBORNE && z > R {
        let state = constants::state_name(ball.state.s)
            .ok_or_else(|| Error::Key(ball.state.s.to_string()))?;
        return Err(Error::Simulate(format!(
            "Ball '{}' is floating (z={}, R={}) despite motion state '{state}' after \
             resolving {}",
            ball.id,
            float_repr(z),
            float_repr(R),
            event.repr()
        )));
    }

    Ok(())
}

/// Set the initial states of the event agents.
///
/// Errors: `KeyError` for an agent that is not in the system.
#[doc(hidden)]
pub fn _snapshot_initial(shot: &System, event: &mut Event) -> Result<()> {
    for agent in &mut event.agents {
        match agent.agent_type {
            AgentType::CUE => agent.set_initial(&shot.cue)?,
            AgentType::BALL => {
                let ball = shot
                    .balls
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                agent.set_initial(ball)?;
            }
            AgentType::POCKET => {
                let pocket = shot
                    .table
                    .pockets
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                agent.set_initial(pocket)?;
            }
            AgentType::LINEAR_CUSHION_SEGMENT => {
                let cushion = shot
                    .table
                    .cushion_segments
                    .linear
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                agent.set_initial(cushion)?;
            }
            AgentType::CIRCULAR_CUSHION_SEGMENT => {
                let cushion = shot
                    .table
                    .cushion_segments
                    .circular
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                agent.set_initial(cushion)?;
            }
            AgentType::NULL => {}
        }
    }
    Ok(())
}

/// Set the final states of the event agents (balls and pockets only).
///
/// Errors: `KeyError` for an agent that is not in the system.
#[doc(hidden)]
pub fn _snapshot_final(shot: &System, event: &mut Event) -> Result<()> {
    for agent in &mut event.agents {
        match agent.agent_type {
            AgentType::BALL => {
                let ball = shot
                    .balls
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                agent.set_final(ball)?;
            }
            AgentType::POCKET => {
                let pocket = shot
                    .table
                    .pockets
                    .get(&agent.id)
                    .ok_or_else(|| key_error(&agent.id))?;
                agent.set_final(pocket)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The keys `model` and `dim` that cattrs leaves out when no hook writes the
/// `init=False` fields: removed from a slot map and its nested `friction`.
fn strip_init_false(slot: &mut Value) {
    if let Value::Map(map) = slot {
        map.shift_remove("model");
        map.shift_remove("dim");
        if let Some(friction) = map.get_mut("friction") {
            strip_init_false(friction);
        }
    }
}

/// The `Resolver` as an attrs class, with the slot types of the resolver hooks:
///
/// * YAML and JSON: `{ball_ball, ball_linear_cushion, ball_circular_cushion,
///   ball_pocket, stick_ball, ball_table, ball_off_table, transition,
///   version}`, every slot a map with its `model` (see `serialize.rs`);
///   reading dispatches each slot on `model`.
/// * msgpack: the hooks are not registered for it, so cattrs writes the same
///   keys without the `init=False` fields `model` and `dim`, and cannot read
///   the file back: `StructureHandlerNotFoundError`, a cattrs error that is
///   kept as [`Error::Structure`] like the other structuring errors.
impl Structure for Resolver {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        register_serialize_hooks();
        let mut value = MapBuilder::new(fmt)
            .field("ball_ball", &self.ball_ball)
            .field("ball_linear_cushion", &self.ball_linear_cushion)
            .field("ball_circular_cushion", &self.ball_circular_cushion)
            .field("ball_pocket", &self.ball_pocket)
            .field("stick_ball", &self.stick_ball)
            .field("ball_table", &self.ball_table)
            .field("ball_off_table", &self.ball_off_table)
            .field("transition", &self.transition)
            .field("version", &self.version)
            .build();
        if fmt == SerializeFormat::MSGPACK
            && let Value::Map(map) = &mut value
        {
            for (key, slot) in map.iter_mut() {
                if key != "version" {
                    strip_init_false(slot);
                }
            }
        }
        value
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        if fmt == SerializeFormat::MSGPACK {
            return Err(Error::Structure(
                "Unsupported type: <class 'pooltool.physics.resolve.ball_ball.core.\
                 BallBallCollisionStrategy'>. Register a structure hook for it."
                    .into(),
            ));
        }
        // The generated cattrs function tests `'version' in o` before its
        // per-field handlers, so a scalar at the top level escapes them as a
        // plain `TypeError` instead of a `ClassValidationError`.
        if let Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) = v {
            return Err(Error::Type(format!(
                "argument of type '{}' is not iterable",
                v.type_name()
            )));
        }
        let f = Fields::new("Resolver", v, fmt)?;
        Ok(Resolver {
            ball_ball: f.req("ball_ball")?,
            ball_linear_cushion: f.req("ball_linear_cushion")?,
            ball_circular_cushion: f.req("ball_circular_cushion")?,
            ball_pocket: f.req("ball_pocket")?,
            stick_ball: f.req("stick_ball")?,
            ball_table: f.req("ball_table")?,
            ball_off_table: f.req("ball_off_table")?,
            transition: f.req("transition")?,
            version: f.opt("version", || None)?,
        })
    }
}
