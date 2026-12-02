//! Port of pooltool/objects/ball/render.py
//!
//! `BallRender` draws one ball: the node `ball_<id>_position` ("pos", position and
//! orientation animated), the empty node `ball_<id>` ("ball", carries the collision
//! capsule of cue avoidance), the glTF model ("sphere", scaled to the ball's radius,
//! orientation node) and `shadow_<id>` ("shadow", twenty stacked copies of the shadow
//! model). The tree is the one Python builds (the O01 dumps `scene_<game>.json`).
//!
//! # The ball
//!
//! Python's `BallRender` holds the `Ball` it was made for (`self._ball`), which is the
//! ball *of the system*: moving it changes the system. Rust cannot share it, so a
//! `BallRender` holds a copy ([`BallRender::ball`]) with the initial history (the only
//! history `render()` reads) and the scene (G11) keeps the copy current
//! ([`BallRender::set_ball`], [`BallRender::ball_mut`]). The methods that write the
//! ball's state into the system in Python (`set_object_state_as_render_state`) write
//! into the copy; the caller reads it back.
//!
//! # Playback
//!
//! Python builds a Panda3D interval tree ([`BallRender::get_playback_sequence`]); the
//! port builds a [`BallSequence`], a pure function of the playback time that returns
//! the state of the nodes the intervals would leave ([`BallSequence::sample`]), and
//! [`BallRender::apply_sample`] puts it on the nodes. What Panda3D does that the
//! sequence reproduces (all measured, `fixtures/g09/`):
//!
//! * **Time is counted in milliseconds.** A `Sequence` (a `CMetaInterval`) rounds the
//!   duration of every child to whole milliseconds (`floor(d * 1000 + 0.5)`) and
//!   starts the next child there; the step time is rounded the same way. A shot
//!   continuized at `dt = 1/30` plays 0.033 s per step, not 0.0333... s.
//! * **The orientation is not slerped.** `LerpPosQuatInterval` blends the two
//!   quaternions with the weights of a slerp over the angle between the *forward axes*
//!   (+Y) of the two orientations, flips the start if the two quaternions point away
//!   from each other, uses the plain linear weights when the forward axes agree, and
//!   does **not** normalize: [`BallSample::quat`] is what `getQuat()` returns (its
//!   length differs from 1 mid-step, by 2 % for half a radian per step). Panda3D's
//!   matrix conversion divides by the norm, so the pose on the screen is that of the
//!   normalized quaternion, which is what [`BallRender::apply_sample`] sets.
//! * **A sequence starts from where the node is.** Intervals without a start value
//!   begin at the value the previous interval left; the first begins at the state
//!   `set_render_state_from_history(0)` set. A sequence skipped over is finalized.
//!
//! # Panda3D quirks of the nodes
//!
//! `setAlphaScale` stores a quantized scale ([`quantize_color_scale`]); `Quat` is
//! `(r, i, j, k)` and Panda's product `a * b` applies `a` first ([`quat_mul`]).

use std::path::PathBuf;
use std::sync::OnceLock;

use bevy::prelude::*;
use pooltool::constants as c;
use pooltool::error::Error;
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::sets::get_ballset;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::ptmath::compat::numpy::pairwise_sum;
use pooltool::ptmath::compat::random;

use super::super::datatypes::{
    CollisionSolid, Render, RenderBase, RenderError, attach_collision_node, quantize_color_scale,
};
use crate::globals::Global;
use crate::panda::loader::{load_model, set_min_filter_linear};
use crate::panda::nodepath::Transparency;
use crate::panda::task::TaskStatus;
use crate::panda::{Ctx, NodePath};
use crate::table_box::TableBox;
use crate::tasks;
use crate::utils::{as_quaternion, get_list_of_vec3s_from_array, get_quat_from_vector};

/// `FALLBACK_ID`: the model of a ball without a ballset.
pub const FALLBACK_ID: &str = "cue";

/// Seconds after the ball crossed the table boundary that it begins to fade out
/// (`ani/off_table.py: FADE_START`; `off_table.rs` is G11's, the value is copied).
pub const FADE_START: f64 = 0.5;

/// Seconds the ball is animated for after crossing the table boundary
/// (`ani/off_table.py: TAIL_DURATION`).
pub const TAIL_DURATION: f64 = 1.0;

/// The ticks per second of a `CMetaInterval` (`_precision`, default 1000).
const TICKS_PER_SECOND: f64 = 1000.0;

/// The ball shadow is drawn with this many layers (`N` of `init_shadow`).
const SHADOW_N: usize = 20;

/// `FALLBACK_PATH`: `get_ballset("pooltool_pocket").ball_path("cue")`.
fn fallback_path() -> Result<PathBuf, Error> {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    if let Some(path) = PATH.get() {
        return Ok(path.clone());
    }
    let path = get_ballset("pooltool_pocket")?.ball_path(FALLBACK_ID)?;
    Ok(PATH.get_or_init(|| path).clone())
}

/// The shadow model of the fallback ballset.
fn fallback_shadow_path() -> Result<PathBuf, Error> {
    get_ballset("pooltool_pocket")?.ball_path("shadow")
}

// ---------------------------------------------------------------------------
// Panda3D's single precision quaternions, `(r, i, j, k)`
// ---------------------------------------------------------------------------

/// A Panda3D `Quat` as its four components `(r, i, j, k)`.
pub type PandaQuat = [f32; 4];

/// `a * b` of two Panda3D quaternions: Panda's convention applies `a` first, then
/// `b` (Bevy's `b * a`). Single precision, measured against `Quat.__mul__`
/// (`fixtures/g09/panda_quirks.json`).
pub fn quat_mul(a: PandaQuat, b: PandaQuat) -> PandaQuat {
    let [ar, ai, aj, ak] = a;
    let [br, bi, bj, bk] = b;
    [
        (ar * br) - (ai * bi) - (aj * bj) - (ak * bk),
        (ar * bi) + (ai * br) - (aj * bk) + (ak * bj),
        (ar * bj) + (aj * br) - (ak * bi) + (ai * bk),
        (ar * bk) + (ak * br) - (ai * bj) + (aj * bi),
    ]
}

/// `node.getQuat()` as `(r, i, j, k)`.
pub fn get_quat(world: &World, node: NodePath) -> PandaQuat {
    let q = node.get_quat(world);
    [q.w, q.x, q.y, q.z]
}

/// `node.setQuat(Quat(r, i, j, k))`. A quaternion that is not of unit length
/// (Panda3D keeps it as it is and normalizes in the matrix) is stored normalized,
/// because Bevy's transforms need unit quaternions: the pose is the same.
pub fn set_quat(world: &mut World, node: NodePath, q: PandaQuat) {
    let quat = Quat::from_xyzw(q[1], q[2], q[3], q[0]);
    let quat = if quat.is_normalized() {
        quat
    } else {
        quat.normalize()
    };
    node.set_quat(world, quat);
}

// ---------------------------------------------------------------------------
// The lerp intervals
// ---------------------------------------------------------------------------

/// The pose of a ball at one instant: the three things the playback animates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallPose {
    /// The position of the `pos` node.
    pub pos: [f32; 3],
    /// Its orientation.
    pub quat: PandaQuat,
    /// The height of the shadow node.
    pub shadow_z: f32,
}

/// The position of a `LerpPosInterval` / `LerpPosQuatInterval` at fraction `d`:
/// `a + (b - a) * d` in single precision (bit for bit what Panda3D returns).
pub fn lerp_pos(a: [f32; 3], b: [f32; 3], d: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * d)
}

/// The orientation of a `LerpPosQuatInterval` at fraction `d` (see the module
/// docs): `(sin((1 - d) w) a + sin(d w) b) / sin w` where `w` is the angle between
/// the forward axes of `a` and `b`, `a` negated first if `a . b < 0`, and the
/// weights `(1 - d, d)` when the forward axes agree (`1 - cos w < 1e-6`).
///
/// Panda3D does something else when the forward axes are opposite
/// (`1 + cos w < 1e-6`, a half turn within one step: unreachable in a shot, whose
/// steps turn a ball by less than 2.5 rad); that case is not reproduced and gets
/// the linear weights too.
pub fn lerp_quat(a: PandaQuat, b: PandaQuat, d: f64) -> PandaQuat {
    let a64: [f64; 4] = a.map(f64::from);
    let b64: [f64; 4] = b.map(f64::from);
    let dot: f64 = (0..4).map(|k| a64[k] * b64[k]).sum();
    let a64 = if dot < 0.0 { a64.map(|x| -x) } else { a64 };
    let forward = |q: [f64; 4]| -> [f64; 3] {
        let [r, i, j, k] = q;
        [
            2.0 * (i * j - r * k),
            1.0 - 2.0 * (i * i + k * k),
            2.0 * (j * k + r * i),
        ]
    };
    let (fa, fb) = (forward(a64), forward(b64));
    let cos_w = (fa[0] * fb[0] + fa[1] * fb[1] + fa[2] * fb[2]).clamp(-1.0, 1.0);
    let w = cos_w.acos();
    let sin_w = w.sin();
    let (wa, wb) = if 1.0 - cos_w < 1e-6 || 1.0 + cos_w < 1e-6 {
        (1.0 - d, d)
    } else {
        (((1.0 - d) * w).sin() / sin_w, (d * w).sin() / sin_w)
    };
    std::array::from_fn(|k| (wa * a64[k] + wb * b64[k]) as f32)
}

/// One interval of the ball sequence: a `LerpPosQuatInterval` and the
/// `LerpPosInterval` of the shadow that runs with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallSegment {
    /// The duration the interval was made with, seconds.
    pub duration: f64,
    /// Where the interval starts, when it says so (`startPos`, `startQuat`); the
    /// end of the interval before otherwise.
    pub start: Option<BallPose>,
    /// Where it ends.
    pub end: BallPose,
    /// The first tick of the interval in the sequence and its length in ticks.
    begin_ticks: i64,
    ticks: i64,
}

/// `double_to_int_time`: `floor(t * 1000 + 0.5)`.
fn to_ticks(t: f64) -> i64 {
    (t * TICKS_PER_SECOND + 0.5).floor() as i64
}

/// The fade of a ball that left the table: two `LerpFunc`s of `_set_fade`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fade {
    /// `fromData = toData = 0`, for this long.
    wait: f64,
    /// then 0 to 1, for this long.
    ramp: f64,
}

/// What the intervals of one ball leave on its nodes at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallSample {
    /// The `pos` node's position.
    pub pos: [f32; 3],
    /// Its orientation, as `getQuat()` returns it (not normalized, see the module docs).
    pub quat: PandaQuat,
    /// The shadow node's position.
    pub shadow: [f32; 3],
    /// The fraction `_set_fade` was last called with, for a ball that leaves the table.
    pub fade: Option<f64>,
}

/// The result of [`BallRender::get_playback_sequence`]: Python's
/// `Parallel(ball_sequence, shadow_sequence, fade_sequence)` as a function of time.
#[derive(Debug, Clone, PartialEq)]
pub struct BallSequence {
    initial: BallPose,
    segments: Vec<BallSegment>,
    fade: Option<Fade>,
    duration_ticks: i64,
    /// An empty `Sequence()`: the ball does not move and nothing is animated.
    empty: bool,
}

impl BallSequence {
    /// `Sequence()`: no motion, nothing happens when it plays.
    pub fn empty() -> Self {
        Self {
            initial: BallPose {
                pos: [0.0; 3],
                quat: [1.0, 0.0, 0.0, 0.0],
                shadow_z: 0.0,
            },
            segments: Vec::new(),
            fade: None,
            duration_ticks: 0,
            empty: true,
        }
    }

    /// `getDuration()`: the length in seconds, in whole milliseconds.
    pub fn duration(&self) -> f64 {
        self.duration_ticks as f64 / TICKS_PER_SECOND
    }

    /// `Sequence()` of a ball without motion.
    pub fn is_empty(&self) -> bool {
        self.empty
    }

    /// The intervals, in order.
    pub fn segments(&self) -> &[BallSegment] {
        &self.segments
    }

    /// The state the nodes were put in before the sequence was made
    /// (`set_render_state_from_history(0)`).
    pub fn initial(&self) -> BallPose {
        self.initial
    }

    fn push(&mut self, duration: f64, start: Option<BallPose>, end: BallPose) {
        let begin_ticks = self.segments.last().map_or(0, |s| s.begin_ticks + s.ticks);
        self.segments.push(BallSegment {
            duration,
            start,
            end,
            begin_ticks,
            ticks: to_ticks(duration),
        });
    }

    /// What `sequence.setT(t)` leaves on the nodes (`t` is clamped to the duration).
    /// `None` for an empty sequence: it changes nothing.
    pub fn sample(&self, t: f64) -> Option<BallSample> {
        if self.empty {
            return None;
        }
        let t = t.clamp(0.0, self.duration());
        let ticks = to_ticks(t);

        let mut cur = self.initial;
        for seg in &self.segments {
            if ticks < seg.begin_ticks {
                break;
            }
            if ticks >= seg.begin_ticks + seg.ticks {
                cur = seg.end;
                continue;
            }
            let start = seg.start.unwrap_or(cur);
            let local = (ticks - seg.begin_ticks) as f64 / TICKS_PER_SECOND;
            let d = if local >= seg.duration {
                1.0
            } else {
                local / seg.duration
            };
            let d32 = d as f32;
            cur = BallPose {
                pos: lerp_pos(start.pos, seg.end.pos, d32),
                quat: lerp_quat(start.quat, seg.end.quat, f64::from(d32)),
                shadow_z: start.shadow_z + (seg.end.shadow_z - start.shadow_z) * d32,
            };
            break;
        }

        let fade = self.fade.map(|f| {
            let wait = to_ticks(f.wait.max(0.0));
            let ramp = to_ticks(f.ramp.max(0.0));
            if ticks < wait {
                0.0
            } else if ticks < wait + ramp {
                let local = (ticks - wait) as f64 / TICKS_PER_SECOND;
                // LerpFunc: `fromData + (toData - fromData) * d`
                0.0 + (1.0 - 0.0) * (local / f.ramp)
            } else {
                1.0
            }
        });

        Some(BallSample {
            pos: cur.pos,
            quat: cur.quat,
            shadow: [cur.pos[0], cur.pos[1], cur.shadow_z],
            fade,
        })
    }
}

// ---------------------------------------------------------------------------
// BallRender
// ---------------------------------------------------------------------------

/// `BallRender`.
#[derive(Debug, Clone)]
pub struct BallRender {
    base: RenderBase,
    ball: Ball,
    /// `history`: the history the ball is animated from (empty until `set_history`).
    pub history: BallHistory,
    /// `quats`: one orientation `(r, i, j, k)` per state of `history`.
    pub quats: Vec<[f64; 4]>,
    /// `shadow_zs`: the height of the surface under each state of `history`.
    pub shadow_zs: Vec<f64>,
    /// `left_table_at`: the time the ball left the table, if it did.
    pub left_table_at: Option<f64>,
    /// `base_alpha`: the opacity the ball is drawn at when not faded.
    pub base_alpha: f64,
}

impl BallRender {
    /// `BallRender(ball)`.
    pub fn new(ball: &Ball) -> Self {
        Self {
            base: RenderBase::new(),
            ball: copy_for_render(ball),
            history: BallHistory::new(),
            quats: Vec::new(),
            shadow_zs: Vec::new(),
            left_table_at: None,
            base_alpha: 1.0,
        }
    }

    /// The copy of the ball this render works with (`self._ball`).
    pub fn ball(&self) -> &Ball {
        &self.ball
    }

    /// Mutable access to the copy (the scene moves a grabbed ball this way).
    pub fn ball_mut(&mut self) -> &mut Ball {
        &mut self.ball
    }

    /// Replaces the copy by the system's current ball.
    pub fn set_ball(&mut self, ball: &Ball) {
        self.ball = copy_for_render(ball);
    }

    /// `model_path`: the model of the ball's id in its ballset, or the fallback.
    pub fn model_path(&self) -> Result<PathBuf, Error> {
        match &self.ball.ballset {
            Some(ballset) => ballset.ball_path(&self.ball.id),
            None => fallback_path(),
        }
    }

    fn render_roots(world: &World) -> Result<(NodePath, NodePath), RenderError> {
        let render = world
            .get_resource::<Global>()
            .ok_or_else(|| RenderError::Setup("no Global: the runtime is missing".into()))?
            .render;
        let scene = render.find(world, "scene");
        let table = scene.find(world, "table");
        if table.is_empty() {
            return Err(RenderError::Setup(
                "render/scene/table does not exist: render the table first".into(),
            ));
        }
        Ok((scene, table))
    }

    /// `init_sphere()`: the ball's nodes.
    pub fn init_sphere(&mut self, world: &mut World) -> Result<(), RenderError> {
        let (_, table) = Self::render_roots(world)?;
        let id = self.ball.id.clone();
        let position = table.attach_new_node(world, &format!("ball_{id}_position"));
        let ball_node = position.attach_new_node(world, &format!("ball_{id}"));

        let sphere_node = load_model(world, &self.model_path()?)?;
        sphere_node.reparent_to(world, position);

        // https://discourse.panda3d.org/t/visual-artifact-at-poles-of-uv-sphere-gltf-format/27975/8
        set_min_filter_linear(world, sphere_node);

        let scale = self.get_scale_factor(world, sphere_node);
        sphere_node.set_scale_all(world, scale as f32);
        let p = self.ball.state.rvw[0];
        position.set_pos(world, Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));

        let base = &mut self.base.nodes;
        base.insert("sphere".into(), sphere_node);
        base.insert("ball".into(), ball_node);
        base.insert("pos".into(), position);
        let shadow = self.init_shadow(world)?;
        self.base.nodes.insert("shadow".into(), shadow);

        self.set_orientation(world, &self.ball.initial_orientation.clone())?;
        Ok(())
    }

    /// `set_object_state_as_render_state(patch)`: writes the rendered position into
    /// the ball's state (`ball().state.rvw[0]`). With `patch` the z component is
    /// set to the ball's radius, as the Python docstring explains.
    pub fn set_object_state_as_render_state(
        &mut self,
        world: &World,
        patch: bool,
    ) -> Result<(), RenderError> {
        let (x, y, z) = self.get_render_state(world)?;
        let z = if patch {
            self.ball.params.R
        } else {
            f64::from(z)
        };
        self.ball.state.rvw[0] = [f64::from(x), f64::from(y), z];
        Ok(())
    }

    /// `set_render_state_as_object_state()`: puts the nodes where the ball's state is.
    pub fn set_render_state_as_object_state(&self, world: &mut World) -> Result<(), RenderError> {
        self.set_render_state(world, self.ball.state.rvw[0], None)
    }

    /// `init_collision(cue)`: the capsule cue avoidance tests the stick against.
    pub fn init_collision(&mut self, world: &mut World, cue: &Cue) -> Result<(), RenderError> {
        let R = self.ball.params.R;
        let ball_node = self.get_node("ball")?;
        let name = format!("ball_csphere_{}", self.ball.id);
        let node = attach_collision_node(
            world,
            ball_node,
            &name,
            vec![CollisionSolid::Capsule {
                a: Vec3::new(0.0, 0.0, -R as f32),
                b: Vec3::new(0.0, 0.0, R as f32),
                radius: (cue.specs.shaft_radius_at_tip + R) as f32,
            }],
        );
        self.base.nodes.insert(name, node);
        Ok(())
    }

    /// `init_shadow()`: the node `shadow_<id>` with its twenty layers.
    pub fn init_shadow(&mut self, world: &mut World) -> Result<NodePath, RenderError> {
        let n = SHADOW_N;
        let (start, stop) = (0.4_f64, 0.9_f64); // fraction of ball radius
        // np.linspace(start, stop, N)
        let step = (stop - start) / (n as f64 - 1.0);
        let scales: Vec<f64> = (0..n)
            .map(|i| {
                if i == n - 1 {
                    stop
                } else {
                    i as f64 * step + start
                }
            })
            .collect();

        let shadow_path = match &self.ball.ballset {
            Some(ballset) => ballset.ball_path("shadow")?,
            None => fallback_shadow_path()?,
        };

        let (_, table) = Self::render_roots(world)?;
        let name = format!("shadow_{}", self.ball.id);
        let shadow_node = table.attach_new_node(world, &name);
        let p = self.ball.state.rvw[0];
        shadow_node.set_pos(world, Vec3::new(p[0] as f32, p[1] as f32, 0.0));

        // allow transparency of shadow to change
        shadow_node.set_transparency(world, Transparency::Alpha);

        // Shadows of different balls are coplanar on the table. If they wrote depth,
        // whichever drew first at a pixel would block the other's layers there, and
        // overlapping shadows would break up into patches. Without depth writes they
        // blend into one combined shadow, while balls and table (which do write
        // depth) still occlude them correctly.
        shadow_node.set_depth_write(world, false);

        for (i, scale) in scales.iter().enumerate() {
            let shadow_layer = load_model(world, &shadow_path)?;
            shadow_layer.reparent_to(world, shadow_node);
            let factor = self.get_scale_factor(world, shadow_layer) * scale;
            shadow_layer.set_scale_all(world, factor as f32);
            shadow_layer.set_z(world, (0.0005 * (1.0 - i as f64 / n as f64)) as f32);
            shadow_layer
                .set_alpha_scale(world, quantize_color_scale((-(i as f64) / n as f64).exp()));
        }

        Ok(shadow_node)
    }

    /// `get_scale_factor(node)`: the scale that makes the model as large as the
    /// ball: `R / ((M - m)[0] / 2)` with the tight bounds `m`, `M` of the model.
    pub fn get_scale_factor(&self, world: &World, node: NodePath) -> f64 {
        let (m, big) = node
            .get_tight_bounds(world)
            .expect("a ball model has geometry");
        let model_r = f64::from((big - m).x) / 2.0;
        self.ball.params.R / model_r
    }

    /// `get_render_state()`: the position of the rendered ball.
    pub fn get_render_state(&self, world: &World) -> Result<(f32, f32, f32), RenderError> {
        let p = self.get_node("pos")?.get_pos(world);
        Ok((p.x, p.y, p.z))
    }

    /// `set_render_state(pos, quat)`: the position (and orientation) of the rendered
    /// ball; the shadow follows at `min(0, z - R)`.
    pub fn set_render_state(
        &self,
        world: &mut World,
        pos: [f64; 3],
        quat: Option<[f64; 4]>,
    ) -> Result<(), RenderError> {
        let pos_node = self.get_node("pos")?;
        let shadow = self.get_node("shadow")?;
        pos_node.set_pos(
            world,
            Vec3::new(pos[0] as f32, pos[1] as f32, pos[2] as f32),
        );
        // `min(0, pos[2] - R)`: 0 unless the second is smaller.
        let below = pos[2] - self.ball.params.R;
        let shadow_z = if below < 0.0 { below } else { 0.0 };
        shadow.set_pos(
            world,
            Vec3::new(pos[0] as f32, pos[1] as f32, shadow_z as f32),
        );
        if let Some(q) = quat {
            set_quat(world, pos_node, q.map(|x| x as f32));
        }
        Ok(())
    }

    /// `set_render_state_from_history(i)`: the pose at an index of the history
    /// (negative counts from the end).
    pub fn set_render_state_from_history(
        &self,
        world: &mut World,
        i: isize,
    ) -> Result<(), RenderError> {
        let state = self.history.get(i)?;
        let len = self.history.len() as isize;
        let idx = if i < 0 { i + len } else { i } as usize;
        self.set_render_state(world, state.rvw[0], Some(self.quats[idx]))?;
        let shadow = self.get_node("shadow")?;
        shadow.set_pos(
            world,
            Vec3::new(
                state.rvw[0][0] as f32,
                state.rvw[0][1] as f32,
                self.shadow_zs[idx] as f32,
            ),
        );
        Ok(())
    }

    /// `set_history(history, box, left_table_at)`: the history the ball is animated
    /// from, the orientations integrated from its angular velocities and the shadow
    /// heights over the table box.
    pub fn set_history(
        &mut self,
        history: BallHistory,
        box_: &TableBox,
        left_table_at: Option<f64>,
    ) -> Result<(), RenderError> {
        self.left_table_at = left_table_at;
        if history.empty() {
            self.history = history;
            self.quats = Vec::new();
            self.shadow_zs = Vec::new();
            return Ok(());
        }
        let (rvws, _, ts) = history.vectorize()?;
        let w: Vec<[f64; 3]> = rvws.iter().map(|r| r[2]).collect();
        let xyz: Vec<[f64; 3]> = rvws.iter().map(|r| r[0]).collect();
        self.quats = as_quaternion(&w, &ts);
        self.shadow_zs = box_.surface_heights(&xyz, self.ball.params.R);
        self.history = history;
        Ok(())
    }

    /// `get_playback_sequence(playback_speed, hold)`: the motion of the ball for a
    /// playback speed (simulation seconds per second of playback), pinned at its
    /// initial state for `hold` seconds first. Like the original it puts the nodes
    /// at the first state of the history when the ball moves.
    pub fn get_playback_sequence(
        &self,
        world: &mut World,
        playback_speed: f64,
        hold: f64,
    ) -> Result<BallSequence, RenderError> {
        if self.history.empty() {
            return Ok(BallSequence::empty());
        }
        let (rvws, motion_states, ts) = self.history.vectorize()?;
        let dts: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
        let playback_dts: Vec<f64> = dts.iter().map(|dt| dt / playback_speed).collect();

        // Get the trajectories
        let xyzs: Vec<[f64; 3]> = rvws.iter().map(|r| r[0]).collect();
        let ws: Vec<[f64; 3]> = rvws.iter().map(|r| r[2]).collect();

        if xyzs.iter().all(|p| *p == xyzs[0]) && ws.iter().all(|p| *p == ws[0]) {
            // Ball has no motion. No need to create Lerp intervals
            return Ok(BallSequence::empty());
        }

        let xyzs = get_list_of_vec3s_from_array(&xyzs);
        let pose = |k: usize| BallPose {
            pos: xyzs[k].to_array(),
            quat: self.quats[k].map(|x| x as f32),
            shadow_z: self.shadow_zs[k] as f32,
        };

        self.set_render_state_from_history(world, 0)?;
        let mut seq = BallSequence {
            initial: pose(0),
            ..BallSequence::empty()
        };
        seq.empty = false;

        if hold > 0.0 {
            seq.push(hold, Some(pose(0)), pose(0));
        }

        let is_energetic = |s: f64| c::ENERGETIC.iter().any(|&e| e as f64 == s);
        let mut j = 0;
        let mut energetic = false;
        for i in 0..playback_dts.len() {
            let stationary_to_stationary = !energetic
                && !is_energetic(motion_states[i])
                && motion_states[i] != motion_states[j];

            let stationary_to_energetic = !energetic && is_energetic(motion_states[i]);
            if stationary_to_energetic {
                // The ball wasn't energetic, but now it is
                energetic = true;
            }

            if stationary_to_energetic || stationary_to_stationary {
                let dur = pairwise_sum(&playback_dts[j..i]);
                seq.push(dur, Some(pose(j)), pose(j));
            }

            if energetic || stationary_to_stationary {
                seq.push(playback_dts[i], None, pose(i));
                if !is_energetic(motion_states[i]) {
                    energetic = false;
                    j = i;
                }
            }
        }

        let mut ticks = seq.segments.last().map_or(0, |s| s.begin_ticks + s.ticks);

        if let Some(left) = self.left_table_at {
            // Alpha is driven for the whole sequence, not only while fading, so that a
            // looping playback comes back at full opacity instead of where the fade ended
            let fade = Fade {
                wait: hold + (left + FADE_START - ts[0]) / playback_speed,
                ramp: (TAIL_DURATION - FADE_START) / playback_speed,
            };
            ticks = ticks.max(to_ticks(fade.wait.max(0.0)) + to_ticks(fade.ramp.max(0.0)));
            seq.fade = Some(fade);
        }
        seq.duration_ticks = ticks;
        Ok(seq)
    }

    /// Puts what a [`BallSequence`] returns on the nodes: position and orientation
    /// of `pos`, position of the shadow and, for a ball that leaves the table, the
    /// fade ([`BallRender::set_fade`]).
    pub fn apply_sample(&self, world: &mut World, sample: &BallSample) -> Result<(), RenderError> {
        let pos_node = self.get_node("pos")?;
        let shadow = self.get_node("shadow")?;
        pos_node.set_pos(world, Vec3::from(sample.pos));
        set_quat(world, pos_node, sample.quat);
        shadow.set_pos(world, Vec3::from(sample.shadow));
        if let Some(fraction) = sample.fade {
            self.set_fade(world, fraction)?;
        }
        Ok(())
    }

    /// `set_alpha(alpha)`: the opacity the ball is drawn at when not faded.
    pub fn set_alpha(&mut self, world: &mut World, alpha: f64) -> Result<(), RenderError> {
        self.base_alpha = alpha;
        let pos = self.get_node("pos")?;
        let shadow = self.get_node("shadow")?;
        pos.set_transparency(world, Transparency::Alpha);
        pos.set_alpha_scale(world, quantize_color_scale(alpha));
        shadow.set_alpha_scale(world, quantize_color_scale(alpha));
        Ok(())
    }

    /// `_set_fade(fraction)`: fades the ball out by `fraction` of its opacity. The
    /// shadow follows the ball's opacity through its update task.
    pub fn set_fade(&self, world: &mut World, fraction: f64) -> Result<(), RenderError> {
        let pos = self.get_node("pos")?;
        pos.set_transparency(world, Transparency::Alpha);
        pos.set_alpha_scale(
            world,
            quantize_color_scale(self.base_alpha * (1.0 - fraction)),
        );
        Ok(())
    }

    /// `randomize_orientation()`: `sphere.setHpr(*np.random.uniform(-180, 180, size=3))`.
    pub fn randomize_orientation(&self, world: &mut World) -> Result<(), RenderError> {
        // np.random.uniform(low, high) = low + (high - low) * random_sample()
        let h = -180.0 + 360.0 * random::rand();
        let p = -180.0 + 360.0 * random::rand();
        let r = -180.0 + 360.0 * random::rand();
        self.get_node("sphere")?
            .set_hpr(world, Vec3::new(h as f32, p as f32, r as f32));
        Ok(())
    }

    /// `get_orientation()`: the quaternions that define the rendered orientation.
    pub fn get_orientation(&self, world: &World) -> Result<BallOrientation, RenderError> {
        let q = |node: NodePath| get_quat(world, node).map(f64::from);
        Ok(BallOrientation {
            pos: q(self.get_node("pos")?),
            sphere: q(self.get_node("sphere")?),
        })
    }

    /// `get_final_orientation()`: the quaternions of the final state in the history.
    pub fn get_final_orientation(&self, world: &World) -> Result<BallOrientation, RenderError> {
        let last = self.quats.last().ok_or_else(|| {
            RenderError::Core(Error::Index(
                "index -1 is out of bounds for axis 0 with size 0".into(),
            ))
        })?;
        Ok(BallOrientation {
            pos: *last,
            sphere: get_quat(world, self.get_node("sphere")?).map(f64::from),
        })
    }

    /// `set_orientation(orientation)`: sets the orientation of the rendered ball
    /// from the two quaternions of a [`BallOrientation`] (normalized, as
    /// `get_quat_from_vector` does).
    pub fn set_orientation(
        &self,
        world: &mut World,
        orientation: &BallOrientation,
    ) -> Result<(), RenderError> {
        set_quat(
            world,
            self.get_node("pos")?,
            get_quat_from_vector(orientation.pos, true),
        );
        set_quat(
            world,
            self.get_node("sphere")?,
            get_quat_from_vector(orientation.sphere, true),
        );
        Ok(())
    }

    /// `reset_angular_integration()`: resets the rotation applied to `pos` while
    /// retaining the rendered orientation (it is folded into `sphere`).
    pub fn reset_angular_integration(&self, world: &mut World) -> Result<(), RenderError> {
        let ball = self.get_node("pos")?;
        let sphere = self.get_node("sphere")?;
        let q = quat_mul(get_quat(world, sphere), get_quat(world, ball));
        set_quat(world, sphere, q);
        ball.set_hpr(world, Vec3::ZERO);
        Ok(())
    }

    /// `_shadow_task_name()`.
    pub fn shadow_task_name(&self) -> String {
        format!("update_shadow_{}", self.ball.id)
    }

    /// `_initial_state()`: the ball's state at the start of the shot being rendered.
    fn initial_state(&self) -> BallState {
        let history = &self.ball.history;
        if history.empty() {
            self.ball.state.clone()
        } else {
            history
                .get(0)
                .expect("a history that is not empty has a first state")
        }
    }

    /// `render()`: the nodes of the ball and the task that keeps its shadow.
    pub fn render(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        self.base.rendered = true;
        self.init_sphere(ctx.world())?;
        if self.initial_state().s == c::OFF_TABLE {
            self.base.nodes["pos"].hide(ctx.world());
            self.base.nodes["shadow"].hide(ctx.world());
        }
        let (pos, shadow, r) = (
            self.base.nodes["pos"],
            self.base.nodes["shadow"],
            self.ball.params.R,
        );
        tasks::add(ctx, &self.shadow_task_name(), move |ctx, _task| {
            shadow_update_task(ctx.world(), pos, shadow, r)
        });
        Ok(())
    }

    /// `remove_nodes()`: stops the shadow task and removes the nodes.
    pub fn remove_nodes(&mut self, ctx: &mut Ctx) {
        tasks::remove(ctx, &self.shadow_task_name());
        self.base.remove_nodes(ctx.world());
    }
}

/// `_shadow_update_task`: updates the scale and visibility of the shadow each frame
/// from the current ball height. The shadow position is controlled by the playback
/// sequence. If the shadow position were updated within this task, it (1) lags
/// behind the actual ball position and (2) leads to crashes.
pub fn shadow_update_task(
    world: &mut World,
    pos_node: NodePath,
    shadow_node: NodePath,
    R: f64,
) -> TaskStatus {
    if pos_node.is_hidden(world) {
        shadow_node.hide(world);
        return TaskStatus::Cont;
    }

    let max_bottom_height = 0.13;

    // The shadow node sits on the surface it is cast onto, so its height is the
    // reference for how far the ball is above that surface
    let height = f64::from(pos_node.get_z(world)) - R - f64::from(shadow_node.get_z(world));
    // `max(height, 0)`: `height` unless 0 is larger
    let bottom_height = if 0.0 > height { 0.0 } else { height };
    if bottom_height >= max_bottom_height {
        shadow_node.hide(world);
    } else {
        if shadow_node.is_hidden(world) {
            shadow_node.show(world);
        }

        let f = bottom_height / max_bottom_height;

        let alpha = (-5.0 * f).exp() * f64::from(pos_node.get_color_scale(world).w);
        let scale = 1.0 + 2.0 * f;

        shadow_node.set_scale_all(world, scale as f32);
        shadow_node.set_alpha_scale(world, quantize_color_scale(alpha));
    }

    TaskStatus::Cont
}

/// The part of a ball a `BallRender` reads: no continuized history, and `history`
/// only because `render()` asks for its first state.
fn copy_for_render(ball: &Ball) -> Ball {
    let mut copy = ball.copy(true);
    copy.history = ball.history.copy();
    copy
}

impl Render for BallRender {
    fn base(&self) -> &RenderBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RenderBase {
        &mut self.base
    }

    fn get_render_state(&self, world: &World) -> Result<(f32, f32, f32), RenderError> {
        BallRender::get_render_state(self, world)
    }
}
