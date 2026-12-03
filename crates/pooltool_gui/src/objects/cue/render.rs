//! Port of pooltool/objects/cue/render.py
//!
//! `CueRender` draws the cue stick: the node `cue_stick_focus` (at the cue ball; its
//! heading is the strike direction `phi` plus 180 degrees and its roll the elevation
//! `theta`), below it `cue_stick` (offset by the tip position `a`, `b` on the ball, and
//! moved along its x axis by the stroke) and below that `cue_stick_model`, the glTF
//! model, shifted by the ball radius so that the tip touches the ball. For collision
//! avoidance the model also carries the node `cue_cseg`, a collision segment along the
//! stick (`panda::collide`). The node tree is the one Python builds (the O01 dumps
//! `scene_<game>_aim.json`).
//!
//! # The cue and the ball
//!
//! Python's `CueRender` holds the system's `Cue` (`self._cue`) and the `BallRender` it
//! follows (`self.follow`). Rust cannot share either, so a `CueRender` holds a copy of the
//! cue ([`CueRender::cue`], [`CueRender::cue_mut`], [`CueRender::set_cue`]; the methods
//! that write the render state into the cue write into the copy and the caller reads it
//! back) and, after [`CueRender::init_focus`], what it reads of the ball: the node `pos`,
//! the radius and the id.
//!
//! # Playback
//!
//! Python builds a Panda3D `Sequence` of `LerpPosInterval`s ([`CueRender::get_stroke_sequence`]);
//! the port builds a [`StrokeSequence`], a pure function of the playback time with
//! Panda's timing (every interval is rounded to whole milliseconds, a `Sequence` starts the
//! next one there), like the ball's sequence of G09.
//!
//! # Single precision
//!
//! The nodes hold `f32`; Python reads them back as floats of the same value, which the
//! port does by widening. `get_length` is the difference of two `f32` bounds computed in
//! `f64`, the segment stores it as `f32`.

use std::borrow::Cow;

use bevy::prelude::*;
use pooltool::config::Settings;
use pooltool::error::Error;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::physics::utils::{tip_center_offset, tip_contact_offset};

use super::super::ball::render::{BallRender, lerp_pos};
use super::super::datatypes::{Render, RenderBase, RenderError};
use crate::globals::Global;
use crate::panda::NodePath;
use crate::panda::clock::Clock;
use crate::panda::collide::{
    CTrav, CollisionHandlerQueue, CollisionSegment, attach_collision_segments,
    set_into_collide_mask,
};
use crate::panda::loader::load_model;

/// How much of a recorded stroke, counted back from the strike, is animated.
pub const MAX_STROKE_SECONDS: f64 = 1.0;

/// The window before the strike that the stroke's speed is averaged over.
pub const V0_WINDOW_SECONDS: f64 = 0.1;

/// The ticks per second of a `CMetaInterval` (`_precision`, default 1000).
const TICKS_PER_SECOND: f64 = 1000.0;

/// `double_to_int_time`: `floor(t * 1000 + 0.5)`.
fn to_ticks(t: f64) -> i64 {
    (t * TICKS_PER_SECOND + 0.5).floor() as i64
}

/// The cue stick positions a player traced in stroke mode, with their times.
///
/// Positions are the stick's offset from the cue ball along its axis, positive when
/// drawn back, and the last one is the strike. An empty recording is a shot taken
/// without stroking, which animates as no stroke.
///
/// `positions` and `times` have the same length when they are made by
/// [`CueRender::append_stroke_data`]; the methods read a missing time as 0 where Python
/// would raise an `IndexError`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StrokeRecording {
    pub positions: Vec<f64>,
    pub times: Vec<f64>,
}

/// Python's `list.index(max(list))`: the first index of the largest value.
fn index_of_max(values: &[f64]) -> usize {
    let mut best = 0;
    for (i, v) in values.iter().enumerate() {
        if *v > values[best] {
            best = i;
        }
    }
    best
}

/// Python's `list.index(min(list))`: the first index of the smallest value.
fn index_of_min(values: &[f64]) -> usize {
    let mut best = 0;
    for (i, v) in values.iter().enumerate() {
        if *v < values[best] {
            best = i;
        }
    }
    best
}

impl StrokeRecording {
    /// `StrokeRecording(positions, times)`.
    pub fn new(positions: Vec<f64>, times: Vec<f64>) -> Self {
        Self { positions, times }
    }

    fn time(&self, index: usize) -> f64 {
        self.times.get(index).copied().unwrap_or(0.0)
    }

    /// Times of the start of the backswing, its apex, and the strike.
    ///
    /// All zero for an empty recording.
    pub fn key_times(&self) -> (f64, f64, f64) {
        if self.positions.is_empty() {
            return (0.0, 0.0, 0.0);
        }

        // Find the index of the apex (highest point in the backswing)
        let apex_index = index_of_max(&self.positions);

        // Find the index of the backstroke start (lowest point before the apex)
        let backstroke_index = index_of_min(&self.positions[..=apex_index]);

        // The last position in the list is considered the strike
        (
            self.time(backstroke_index),
            self.time(apex_index),
            self.times.last().copied().unwrap_or(0.0),
        )
    }

    /// Whether the recording is a full stroke rather than an incidental contact.
    pub fn is_shot(&self) -> bool {
        if self.times.len() < 10 {
            // There is only a handful of frames
            return false;
        }

        if !self.positions.iter().any(|x| *x > 0.0) {
            // No backstroke
            return false;
        }

        let (backstroke_time, _, strike_time) = self.key_times();
        strike_time - backstroke_time >= 0.3
    }

    /// The stick's average speed over [`V0_WINDOW_SECONDS`] before the strike.
    ///
    /// Raises `StrokeError` ("Unresolved edge case") when the apex of the backswing is
    /// inside the window, so the average would span the change of direction.
    #[allow(non_snake_case)]
    pub fn V0(&self) -> Result<f64, Error> {
        let (_, apex_time, strike_time) = self.key_times();
        if strike_time - apex_time < V0_WINDOW_SECONDS {
            return Err(Error::Stroke("Unresolved edge case".into()));
        }

        for (position, time) in self.positions.iter().rev().zip(self.times.iter().rev()) {
            if strike_time - time > V0_WINDOW_SECONDS {
                return Ok(position / V0_WINDOW_SECONDS);
            }
        }

        Err(Error::Stroke("Unresolved edge case".into()))
    }

    /// The recording from `seconds` before the strike, or all of it if shorter (then
    /// the same object: `Cow::Borrowed`).
    pub fn trimmed(&self, seconds: f64) -> Cow<'_, StrokeRecording> {
        let (_, _, strike_time) = self.key_times();
        if strike_time <= seconds {
            return Cow::Borrowed(self);
        }

        let cutoff = strike_time - seconds;
        let mut start = 0;
        let mut best = f64::INFINITY;
        for (i, t) in self.times.iter().enumerate() {
            let d = (t - cutoff).abs();
            // `min(..., key=...)` keeps the first of equal keys
            if d < best {
                best = d;
                start = i;
            }
        }
        Cow::Owned(StrokeRecording {
            positions: self.positions.get(start..).unwrap_or(&[]).to_vec(),
            times: self.times.get(start..).unwrap_or(&[]).to_vec(),
        })
    }
}

/// One interval of the stroke sequence: a `LerpPosInterval` of the stick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeSegment {
    /// The duration the interval was made with, seconds.
    pub duration: f64,
    /// Where it ends: `Vec3(xs[i + 1], y, z)`.
    pub end: [f32; 3],
    begin_ticks: i64,
    ticks: i64,
}

/// The result of [`CueRender::get_stroke_sequence`]: Python's `Sequence` of
/// `LerpPosInterval`s as a function of time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StrokeSequence {
    segments: Vec<StrokeSegment>,
    duration_ticks: i64,
}

impl StrokeSequence {
    /// `Sequence()`: nothing happens when it plays.
    pub fn empty() -> Self {
        Self::default()
    }

    /// `getDuration()`: the length in seconds, in whole milliseconds.
    pub fn duration(&self) -> f64 {
        self.duration_ticks as f64 / TICKS_PER_SECOND
    }

    /// An empty `Sequence()`.
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// The intervals, in order.
    pub fn segments(&self) -> &[StrokeSegment] {
        &self.segments
    }

    fn push(&mut self, duration: f64, end: [f32; 3]) {
        let begin_ticks = self.duration_ticks;
        let ticks = to_ticks(duration);
        self.segments.push(StrokeSegment {
            duration,
            end,
            begin_ticks,
            ticks,
        });
        self.duration_ticks += ticks;
    }

    /// What `sequence.setT(t)` leaves on the stick's position (`t` is clamped to the
    /// duration). `start` is where the stick was when the sequence began: the intervals
    /// have no start value, the first begins at the node's position. `None` for an
    /// empty sequence: it changes nothing.
    pub fn sample(&self, t: f64, start: [f32; 3]) -> Option<[f32; 3]> {
        if self.segments.is_empty() {
            return None;
        }
        let t = t.clamp(0.0, self.duration());
        let ticks = to_ticks(t);

        let mut cur = start;
        for seg in &self.segments {
            if ticks < seg.begin_ticks {
                break;
            }
            if ticks >= seg.begin_ticks + seg.ticks {
                cur = seg.end;
                continue;
            }
            let local = (ticks - seg.begin_ticks) as f64 / TICKS_PER_SECOND;
            let d = if local >= seg.duration {
                1.0
            } else {
                local / seg.duration
            };
            cur = lerp_pos(cur, seg.end, d as f32);
            break;
        }
        Some(cur)
    }
}

/// `get_render_state()`: what the nodes say about the cue.
#[derive(Debug, Clone, PartialEq)]
#[allow(non_snake_case)]
pub struct CueRenderState {
    pub V0: f64,
    pub phi: f64,
    pub theta: f64,
    pub a: f64,
    pub b: f64,
    pub ball_id: String,
}

/// What a `CueRender` reads of the ball it follows.
#[derive(Debug, Clone)]
struct Follow {
    /// `follow.get_node("pos")`.
    pos: NodePath,
    /// `follow._ball.params.R`.
    radius: f64,
    /// `follow._ball.id`.
    id: String,
}

/// The renderer of the cue stick.
#[derive(Debug)]
pub struct CueRender {
    base: RenderBase,
    cue: Cue,
    follow: Option<Follow>,
    /// `stroke_clock`: a clock of its own that [`CueRender::track_stroke`] resets.
    pub stroke_clock: Clock,
    /// `has_focus`.
    pub has_focus: bool,
    /// `stroke`.
    pub stroke: StrokeRecording,
}

fn attribute_error(message: &str) -> RenderError {
    RenderError::Core(Error::Attribute(message.into()))
}

impl CueRender {
    /// `CueRender(cue)`.
    pub fn new(cue: &Cue) -> Self {
        Self {
            base: RenderBase::new(),
            cue: cue.clone(),
            follow: None,
            stroke_clock: Clock::new(),
            has_focus: false,
            stroke: StrokeRecording::default(),
        }
    }

    /// `self._cue`.
    pub fn cue(&self) -> &Cue {
        &self.cue
    }

    /// `self._cue`, to change.
    pub fn cue_mut(&mut self) -> &mut Cue {
        &mut self.cue
    }

    /// Replaces the copy of the cue (the scene keeps it current).
    pub fn set_cue(&mut self, cue: &Cue) {
        self.cue = cue.clone();
    }

    fn follow(&self) -> Result<&Follow, RenderError> {
        self.follow
            .as_ref()
            .ok_or_else(|| attribute_error("'CueRender' object has no attribute 'follow'"))
    }

    /// `set_object_state_as_render_state(skip_V0)`: writes the rendered cue into the
    /// copy of the cue (`V0`, `phi`, `theta`, `a`, `b`, `cue_ball_id`; not `V0` with
    /// `skip_V0`).
    pub fn set_object_state_as_render_state(
        &mut self,
        world: &World,
        skip_V0: bool,
    ) -> Result<(), RenderError> {
        let state = self.get_render_state(world)?;
        self.cue.phi = state.phi;
        self.cue.theta = state.theta;
        self.cue.a = state.a;
        self.cue.b = state.b;
        self.cue.cue_ball_id = state.ball_id;

        if !skip_V0 {
            self.cue.V0 = state.V0;
        }
        Ok(())
    }

    /// `set_render_state_as_object_state()`: puts the nodes where the cue's state is.
    pub fn set_render_state_as_object_state(&self, world: &mut World) -> Result<(), RenderError> {
        self.match_ball_position(world)?;

        let cue_stick = self.get_node("cue_stick")?;
        let cue_stick_focus = self.get_node("cue_stick_focus")?;

        cue_stick_focus.set_h(world, (self.cue.phi + 180.0) as f32); // phi
        cue_stick_focus.set_r(world, (-self.cue.theta) as f32); // theta

        let radius = self.follow()?.radius;
        let [tip_offset_a, tip_offset_b] =
            tip_center_offset(&[self.cue.a, self.cue.b], self.cue.specs.tip_radius, radius)?;
        cue_stick.set_y(world, (-tip_offset_a * radius) as f32); // a
        cue_stick.set_z(world, (tip_offset_b * radius) as f32); // b
        Ok(())
    }

    fn render_roots(world: &World) -> Result<NodePath, RenderError> {
        let render = world
            .get_resource::<Global>()
            .ok_or_else(|| RenderError::Setup("no Global: the runtime is missing".into()))?
            .render;
        let table = render.find(world, "scene").find(world, "table");
        if table.is_empty() {
            return Err(RenderError::Setup(
                "render/scene/table does not exist: render the table first".into(),
            ));
        }
        Ok(table)
    }

    /// `init_model()`: the nodes `cue_stick` and `cue_stick_model`.
    pub fn init_model(&mut self, world: &mut World) -> Result<(), RenderError> {
        let name = self
            .cue
            .model_name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "cue".to_string());
        let path = crate::constants::model_dir()
            .join("cue")
            .join(name)
            .join("cue.glb");
        let cue_stick_model = load_model(world, &path)?;
        cue_stick_model.set_name(world, "cue_stick_model");

        let table = Self::render_roots(world)?;
        let cue_stick = table.attach_new_node(world, "cue_stick");
        cue_stick_model.reparent_to(world, cue_stick);

        self.base.nodes.insert("cue_stick".into(), cue_stick);
        self.base
            .nodes
            .insert("cue_stick_model".into(), cue_stick_model);
        Ok(())
    }

    /// `init_focus(ball)`: the stick follows `ball`.
    pub fn init_focus(&mut self, world: &mut World, ball: &BallRender) -> Result<(), RenderError> {
        self.follow = Some(Follow {
            pos: ball.get_node("pos")?,
            radius: ball.ball().params.R,
            id: ball.ball().id.clone(),
        });
        let radius = self.follow()?.radius;

        self.get_node("cue_stick_model")?
            .set_pos(world, Vec3::new(radius as f32, 0.0, 0.0));

        let table = Self::render_roots(world)?;
        let cue_stick_focus = table.attach_new_node(world, "cue_stick_focus");
        self.base
            .nodes
            .insert("cue_stick_focus".into(), cue_stick_focus);

        self.match_ball_position(world)?;
        self.get_node("cue_stick")?
            .reparent_to(world, cue_stick_focus);

        self.has_focus = true;
        Ok(())
    }

    /// `init_collision_handling(collision_handler)`: the segment along the stick, added
    /// to `Global.base.cTrav` (which cue avoidance has set; without one Python raises an
    /// `AttributeError`).
    pub fn init_collision_handling(
        &mut self,
        world: &mut World,
        collision_handler: &CollisionHandlerQueue,
        settings: &Settings,
    ) -> Result<(), RenderError> {
        if !settings.gameplay.cue_collision {
            return Ok(());
        }

        if !self.rendered() {
            return Err(RenderError::Core(Error::Config(
                "Cue.init_collision_handling :: Cue has not been rendered, so collision \
                 handling cannot be initialized."
                    .into(),
            )));
        }

        let length = self.get_length(world)?;
        let x = 0.0_f32;
        let end = length as f32;

        let model = self.get_node("cue_stick_model")?;
        let segment = CollisionSegment::new(Vec3::new(x, 0.0, 0.0), Vec3::new(end, 0.0, 0.0))?;
        let collision_node = attach_collision_segments(world, model, "cue_cseg", vec![segment]);
        set_into_collide_mask(world, collision_node, 0);

        self.base.nodes.insert("cue_cseg".into(), collision_node);
        let ctrav = world
            .get_resource_mut::<Global>()
            .and_then(|g| g.into_inner().get_mut::<CTrav>())
            .ok_or_else(|| attribute_error("'NoneType' object has no attribute 'addCollider'"))?;
        ctrav.0.add_collider(collision_node, collision_handler);

        if settings.graphics.debug {
            collision_node.show(world);
        }
        Ok(())
    }

    /// `get_length()`: the length of the stick model along x (the tight bounds of
    /// `cue_stick`).
    pub fn get_length(&self, world: &World) -> Result<f64, RenderError> {
        let (min, max) = self
            .get_node("cue_stick")?
            .get_tight_bounds(world)
            .ok_or_else(|| RenderError::Setup("the cue stick has no geometry".into()))?;
        Ok(f64::from(max.x) - f64::from(min.x))
    }

    /// `track_stroke()`: starts a new stroke recording.
    pub fn track_stroke(&mut self) {
        self.stroke = StrokeRecording::default();
        // `ClockObject.reset()`: real time counts from now (the mode stays)
        let mode = self.stroke_clock.mode();
        self.stroke_clock = Clock::new();
        self.stroke_clock.set_mode(mode);
    }

    /// `append_stroke_data()`: appends the current cue position and timestamp to the
    /// stroke recording.
    pub fn append_stroke_data(&mut self, world: &World) -> Result<(), RenderError> {
        let time = self.stroke_clock.real_time();
        self.append_stroke_sample(world, time)
    }

    /// [`CueRender::append_stroke_data`] with the timestamp given (tests, replays).
    pub fn append_stroke_sample(&mut self, world: &World, time: f64) -> Result<(), RenderError> {
        let x = self.get_node("cue_stick")?.get_x(world);
        self.stroke.positions.push(f64::from(x));
        self.stroke.times.push(time);
        Ok(())
    }

    /// `get_stroke_sequence(stroke)`: animates the stick along `stroke`, from
    /// [`MAX_STROKE_SECONDS`] before the strike.
    pub fn get_stroke_sequence(
        &self,
        world: &World,
        stroke: &StrokeRecording,
    ) -> Result<StrokeSequence, RenderError> {
        let cue_stick = self.get_node("cue_stick")?;
        let mut stroke_sequence = StrokeSequence::empty();

        // If the stroke is longer than MAX_STROKE_SECONDS, truncate to MAX_STROKE_SECONDS
        let stroke = stroke.trimmed(MAX_STROKE_SECONDS);
        let xs = &stroke.positions;
        let dts: Vec<f64> = stroke.times.windows(2).map(|w| w[1] - w[0]).collect();

        let (y, z) = (cue_stick.get_y(world), cue_stick.get_z(world));

        for (i, dt) in dts.iter().enumerate() {
            stroke_sequence.push(*dt, [xs[i + 1] as f32, y, z]);
        }

        Ok(stroke_sequence)
    }

    /// Puts the stick where `sequence` leaves it at time `t` (`start` as in
    /// [`StrokeSequence::sample`]); an empty sequence changes nothing.
    pub fn apply_stroke_sample(
        &self,
        world: &mut World,
        sequence: &StrokeSequence,
        t: f64,
        start: [f32; 3],
    ) -> Result<(), RenderError> {
        if let Some(pos) = sequence.sample(t, start) {
            self.get_node("cue_stick")?
                .set_pos(world, Vec3::new(pos[0], pos[1], pos[2]));
        }
        Ok(())
    }

    /// `match_ball_position()`: updates the cue stick's position to match the cueing
    /// ball's position.
    pub fn match_ball_position(&self, world: &mut World) -> Result<(), RenderError> {
        let pos = self.follow()?.pos.get_pos(world);
        self.get_node("cue_stick_focus")?.set_pos(world, pos);
        Ok(())
    }

    /// `get_render_state()`: `V0`, `phi`, `theta`, `a`, `b` and the ball id, as
    /// determined by the `cue_stick` node. `V0` is that of the stroke, 0.1 when the stroke
    /// cannot say.
    pub fn get_render_state(&self, world: &World) -> Result<CueRenderState, RenderError> {
        let cue_stick = self.get_node("cue_stick")?;
        let cue_stick_focus = self.get_node("cue_stick_focus")?;
        let follow = self.follow()?;

        // `(h + 180) % 360`: Python's modulo has the sign of the divisor
        let phi = (f64::from(cue_stick_focus.get_h(world)) + 180.0).rem_euclid(360.0);

        let V0 = match self.stroke.V0() {
            Ok(v) => v,
            Err(Error::Stroke(_)) => 0.1,
            Err(e) => return Err(e.into()),
        };

        let theta = -f64::from(cue_stick_focus.get_r(world));
        let [a, b] = tip_contact_offset(
            &[
                -f64::from(cue_stick.get_y(world)) / follow.radius,
                f64::from(cue_stick.get_z(world)) / follow.radius,
            ],
            self.cue.specs.tip_radius,
            follow.radius,
        )?;
        Ok(CueRenderState {
            V0,
            phi,
            theta,
            a,
            b,
            ball_id: follow.id.clone(),
        })
    }

    /// `visible`: the stick is not hidden.
    pub fn visible(&self, world: &World) -> Result<bool, RenderError> {
        Ok(!self.get_node("cue_stick")?.is_hidden(world))
    }

    /// `show()`: draws the cue. Visibility is switched on the stick node alone, which
    /// is the node the stroke animation shows and hides, so a mode and a playback never
    /// disagree on it.
    pub fn show(&self, world: &mut World) -> Result<(), RenderError> {
        self.get_node("cue_stick")?.show(world);
        Ok(())
    }

    /// `hide()`: stops drawing the cue.
    pub fn hide(&self, world: &mut World) -> Result<(), RenderError> {
        self.get_node("cue_stick")?.hide(world);
        Ok(())
    }

    /// `remove_nodes()`: removes every node of the cue (`Render.remove_nodes`).
    pub fn remove_nodes(&mut self, world: &mut World) {
        self.base.remove_nodes(world);
    }

    /// `render()`: marks the cue rendered and builds its nodes.
    pub fn render(&mut self, world: &mut World) -> Result<(), RenderError> {
        self.base.rendered = true;
        self.init_model(world)
    }
}

impl Render for CueRender {
    fn base(&self) -> &RenderBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RenderBase {
        &mut self.base
    }

    /// The abstract `get_render_state` of `Render` returns a position; the cue's has
    /// another shape ([`CueRender::get_render_state`]), so through the trait it is
    /// not implemented.
    fn get_render_state(&self, _world: &World) -> Result<(f32, f32, f32), RenderError> {
        Err(RenderError::Core(Error::NotImplemented(
            "CueRender.get_render_state returns the cue state, see CueRender::get_render_state"
                .into(),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_times_take_the_first_extremum() {
        let times: Vec<f64> = (0..12).map(|i| i as f64 * 0.1).collect();
        let s = StrokeRecording::new(
            vec![
                0.0, 0.1, 0.2, 0.2, 0.2, 0.1, 0.0, 0.0, 0.0, 0.05, 0.0, -0.01,
            ],
            times.clone(),
        );
        // apex: the first 0.2; backstroke: the first minimum up to the apex
        assert_eq!(s.key_times(), (times[0], times[2], times[11]));
        let s = StrokeRecording::new(vec![0.0; 12], times.clone());
        assert_eq!(s.key_times(), (times[0], times[0], times[11]));
    }

    #[test]
    fn an_empty_recording_is_nothing() {
        let s = StrokeRecording::default();
        assert_eq!(s.key_times(), (0.0, 0.0, 0.0));
        assert!(!s.is_shot());
        assert!(s.V0().is_err());
        assert!(matches!(s.trimmed(1.0), Cow::Borrowed(_)));
    }

    #[test]
    fn the_stroke_sequence_rounds_each_interval_to_milliseconds() {
        let mut seq = StrokeSequence::empty();
        seq.push(0.0333, [1.0, 0.0, 0.0]);
        seq.push(0.0333, [2.0, 0.0, 0.0]);
        assert_eq!(seq.duration(), 0.066);
        // halfway through the first interval
        let p = seq.sample(0.0165, [0.0, 0.0, 0.0]).unwrap();
        assert!((p[0] - 0.5).abs() < 0.02);
        // the end of the sequence
        assert_eq!(seq.sample(5.0, [0.0; 3]).unwrap(), [2.0, 0.0, 0.0]);
        assert!(StrokeSequence::empty().sample(0.1, [0.0; 3]).is_none());
    }
}
