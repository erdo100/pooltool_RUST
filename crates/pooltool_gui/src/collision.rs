//! Port of pooltool/ani/collision.py
//!
//! Cue avoidance: the minimum elevation `min_theta` the cue stick needs to clear
//! the cushions and the other balls. The cue's collision segment is tested against
//! four cushion planes and the ball capsules (Panda3D collision solids, package G10:
//! `panda::collide`); this module turns the resulting entries into an angle with
//! plain geometry, exactly as `CueAvoid.process_cushion_collision` and
//! `process_ball_collision` do.
//!
//! | Python | Rust |
//! |---|---|
//! | `cue_avoid` (module singleton) | a slot of [`Global`](crate::globals::Global) holding [`CueAvoid`] |
//! | `CueAvoid.min_theta` | [`CueAvoid::min_theta`] |
//! | `CueAvoid.min_theta` read by the modes | [`min_theta`] |
//! | `cue_avoid.init_collisions()` | [`init_collisions`]; [`init_collisions_in`] for callers that hold the scene slot out (the shot mode); the method is [`CueAvoid::init_collisions`] |
//! | `tasks.add(cue_avoid.collision_task, "collision_task")` | [`add_collision_task`], the task body is [`collision_task`] (on the entries [`CueAvoid::collision_task`]) |
//! | `CueAvoid.process_collision` | [`CueAvoid::process_collision`] |
//! | `process_cushion_collision`, `process_ball_collision` | [`CueAvoid::process_cushion_collision`], [`CueAvoid::process_ball_collision`] (thin wrappers over the pure [`cushion_min_theta`] and [`ball_min_theta`]) |
//! | `get_cue_radius` | [`get_cue_radius`] |
//! | `get_cushion`, `get_ball_id` | [`CueAvoid::get_cushion`], [`CueAvoid::get_ball_id`] |
//!
//! # Numbers
//!
//! Every value Python reads from a Panda node (`getPos`, `getH`, `getX`,
//! `getSurfacePoint`, ...) is an `f32` widened to a Python float; the numpy
//! arithmetic after that is `f64`. The pure functions below therefore take `f64`
//! arguments that the caller has widened from `f32` ([`CueAvoidNodePaths::read`]
//! does that), and compute in `f64` in the operation order of the original.
//!
//! # The traverser, the scene and the entries
//!
//! * `panda::collide` (G10) traverses the scene after the tasks (sort 30), so the entries
//!   [`collision_task`] reads are those of the previous frame, as in Panda3D.
//!   [`CueAvoid::handler_entries`] carries them to the frame of the node `scene`
//!   (`entry.getSurfacePoint(scene)`) and into this module's plain-data
//!   [`CollisionEntry`], which the pure functions of the geometry take.
//! * The scene (`visual`) is a slot of `Global`; [`CueAvoid::init_collisions`] gets it
//!   from the caller, the free functions take it out of `Global` for the call.
//!   The modes enter after the scene slot was given back (see `modes/aim.rs`).
//! * `settings.gameplay.cue_collision` is `scene.settings.gameplay.cue_collision`.

use bevy::prelude::*;
use pooltool::compat::python::float_mod;
use pooltool::error::{Error, Result};
use pooltool::objects::table::components::LinearCushionSegment;
use pooltool::ptmath::utils::unit_vector;
use pooltool::system::datatypes::System;

use crate::objects::datatypes::{Render, RenderError};
use crate::panda::collide::{CollisionHandlerQueue, CollisionTraverser, set_ctrav};
use crate::panda::task::TaskStatus;
use crate::panda::{Ctx, NodePath};
use crate::scene::SceneController;
use crate::system::render::SystemRender;
use crate::tasks;

/// Prefix of the name of a cushion collision plane (`cushion_cplane_<id>`).
pub const CUSHION_NODE_PREFIX: &str = "cushion_cplane_";
/// Prefix of the name of a ball collision capsule (`ball_csphere_<id>`).
pub const BALL_NODE_PREFIX: &str = "ball_csphere_";

/// `max(0, x)` of Python: `x` only when `x > 0` (so NaN and `-0.0` give `0`).
fn py_max0(x: f64) -> f64 {
    if x > 0.0 { x } else { 0.0 }
}

/// `max(a, b)` of Python: `b` only when `b > a` (so a NaN `b` keeps `a`).
fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn widen(v: Vec3) -> [f64; 3] {
    [v.x as f64, v.y as f64, v.z as f64]
}

/// What `CueAvoid.process_collision` needs from a Panda `CollisionEntry`, with
/// the surface point and the normal already expressed in the frame of `scene`
/// (`entry.getSurfacePoint(scene)`, `entry.get_surface_normal(scene)`).
///
/// (`panda::collide::CollisionEntry` keeps its points in the space of the node that was
/// hit; [`CueAvoid::handler_entries`] converts it.)
#[derive(Debug, Clone, PartialEq)]
pub struct CollisionEntry {
    /// `entry.into_node.name` (the name of the collision node that was hit).
    pub into_node_name: String,
    /// `entry.getSurfacePoint(scene)`, `None` when `entry.has_surface_point()` is false.
    pub surface_point: Option<[f64; 3]>,
    /// `entry.get_surface_normal(scene)`.
    pub surface_normal: [f64; 3],
}

/// The values `CueAvoid` reads from the cue nodes (`self.avoid_nodes`), each an
/// `f32` widened to `f64`, as Python sees them.
///
/// | field | Python |
/// |---|---|
/// | `stick_model_pos` | `cue_stick_model.getPos(scene)` |
/// | `stick_model_x` | `cue_stick_model.getX()` |
/// | `stick_y`, `stick_z` | `cue_stick.getY()`, `cue_stick.getZ()` |
/// | `focus_h`, `focus_r` | `cue_stick_focus.getH()`, `.getR()` |
/// | `focus_pos` | `cue_stick_focus.getPos(scene)` |
/// | `stick_length` | `bounds[1][0] - bounds[0][0]` of `cue_stick.get_tight_bounds()` |
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CueAvoidNodes {
    pub stick_model_pos: [f64; 3],
    pub stick_model_x: f64,
    pub stick_y: f64,
    pub stick_z: f64,
    pub focus_h: f64,
    pub focus_r: f64,
    pub focus_pos: [f64; 3],
    pub stick_length: f64,
}

/// `self.avoid_nodes`: the nodes `CueAvoid` works on.
///
/// [`CueAvoid::init_collisions`] fills it from `visual.cue.get_node(...)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CueAvoidNodePaths {
    /// `Global.render.find("scene")`.
    pub scene: NodePath,
    /// `cue_cseg` (the cue's collision segment).
    pub cue_collision_node: NodePath,
    /// `cue_stick_model`.
    pub cue_stick_model: NodePath,
    /// `cue_stick`.
    pub cue_stick: NodePath,
    /// `cue_stick_focus`.
    pub cue_stick_focus: NodePath,
}

impl CueAvoidNodePaths {
    /// Reads the node values [`CueAvoid::process_collision`] needs (all `f32`
    /// from Panda, widened).
    ///
    /// Python takes the cue length from `cue_stick.get_tight_bounds()` on every
    /// call of `get_cue_radius`; a cue without meshes (a headless test) has no
    /// bounds and yields a length of `0`.
    pub fn read(&self, world: &World) -> CueAvoidNodes {
        let stick_length = match self.cue_stick.get_tight_bounds(world) {
            Some((min, max)) => max.x as f64 - min.x as f64,
            None => 0.0,
        };
        CueAvoidNodes {
            stick_model_pos: widen(self.cue_stick_model.get_pos_of(world, self.scene)),
            stick_model_x: self.cue_stick_model.get_x(world) as f64,
            stick_y: self.cue_stick.get_y(world) as f64,
            stick_z: self.cue_stick.get_z(world) as f64,
            focus_h: self.cue_stick_focus.get_h(world) as f64,
            focus_r: self.cue_stick_focus.get_r(world) as f64,
            focus_pos: widen(self.cue_stick_focus.get_pos_of(world, self.scene)),
            stick_length,
        }
    }
}

/// `CueAvoid.get_cue_radius(length)`: the cue radius at a point `length` from the
/// tip. `stick_length` is the length of the cue stick (`L` of Python), `r` and
/// `big_r` are `shaft_radius_at_tip` and `shaft_radius_at_butt`.
pub fn get_cue_radius(length: f64, stick_length: f64, r: f64, big_r: f64) -> f64 {
    let m = (big_r - r) / stick_length; // rise/run
    let b = r; // intercept
    m * length + b
}

/// The angle `CueAvoid.process_cushion_collision` computes, in degrees, from the
/// geometry alone.
///
/// * `p`: the entry's surface point (where the cue's centre line meets the plane),
/// * `e`: the tip of the cue stick (`cue_stick_model.getPos(scene)`),
/// * `stick_model_x`: `cue_stick_model.getX()`,
/// * `cushion_height`: `cushion.p1[2]`,
/// * `stick_length`, `r`, `big_r`: see [`get_cue_radius`].
pub fn cushion_min_theta(
    p: [f64; 3],
    e: [f64; 3],
    stick_model_x: f64,
    cushion_height: f64,
    stick_length: f64,
    r: f64,
    big_r: f64,
) -> f64 {
    let [px, py, pz] = p;
    let [ex, ey, ez] = e;

    // The desired point where cue contacts collision plane, excluding cue width
    let (dx, dy, dz) = (px, py, cushion_height);

    // Center of aim
    let v = [ex - px, ey - py, ez - pz];
    let u = unit_vector(&v, false).map(|x| x * stick_model_x);
    let (fx, fy, fz) = (ex + u[0], ey + u[1], ez + u[2]);

    let mut min_theta = (dz - fz).atan2(((dx - fx).powi(2) + (dy - fy).powi(2)).sqrt());

    // Correct for cue's cylindrical radius at collision point
    // distance from cue tip (E) to desired collision point (D)
    let ll = ((dx - ex).powi(2) + (dy - ey).powi(2) + (dz - ez).powi(2)).sqrt();
    let cue_radius = get_cue_radius(ll, stick_length, r, big_r);
    min_theta += cue_radius.atan2(ll);

    py_max0(min_theta) * 180.0 / std::f64::consts::PI
}

/// The geometry `CueAvoid.process_ball_collision` works on, for a blocking
/// (non-cue) ball.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallBlock {
    /// `ball.params.R`.
    pub ball_radius: f64,
    /// `cue.specs.shaft_radius_at_tip`.
    pub shaft_radius_at_tip: f64,
    /// `entry.get_surface_normal(scene)`.
    pub normal: [f64; 3],
    /// `entry.getSurfacePoint(scene)`.
    pub surface_point: [f64; 3],
}

/// The angle `CueAvoid.process_ball_collision` computes, in degrees (the check
/// that the ball is not the cue ball is done by the caller).
///
/// `nodes` supplies `cue_stick_focus` (`H`, position), `cue_stick.getY()`,
/// `cue_stick.getZ()` and `cue_stick_model.getX()`.
pub fn ball_min_theta(block: &BallBlock, nodes: &CueAvoidNodes) -> Result<f64> {
    use std::f64::consts::PI;

    let n = block.normal;
    let r_tip = block.shaft_radius_at_tip;

    // Radius of transect
    let phi = float_mod(nodes.focus_h + 180.0, 360.0)? * PI / 180.0;
    let c = [phi.cos(), phi.sin(), 0.0];
    let gamma = (n[0] * c[0] + n[1] * c[1] + n[2] * c[2]).acos();
    let ab = (block.ball_radius + r_tip) * gamma.cos();

    // Center of blocking ball transect
    let (mut ax, mut ay) = (block.surface_point[0], block.surface_point[1]);
    ax -= (ab + r_tip) * phi.cos();
    ay -= (ab + r_tip) * phi.sin();
    let az = block.ball_radius;

    // Center of aim, leveled to ball height
    let [mut cx, mut cy, cz] = nodes.focus_pos;
    let ax_r = -nodes.stick_y;
    cx += -ax_r * phi.sin();
    cy += ax_r * phi.cos();

    let ac = ((ax - cx).powi(2) + (ay - cy).powi(2) + (az - cz).powi(2)).sqrt();
    let bc = (ac.powi(2) - ab.powi(2)).sqrt();
    let min_theta_no_english = (ab / ac).asin();

    // Cue tip point, no top/bottom english
    let m = nodes.stick_model_x;
    let u = unit_vector(&[-phi.cos(), -phi.sin(), min_theta_no_english.sin()], false);
    let e = [cx + m * u[0], cy + m * u[1], cz + m * u[2]];

    // Point where cue contacts blocking ball, no top/bottom english
    let b = [cx + bc * u[0], cy + bc * u[1], cz + bc * u[2]];

    // Extra angle due to top/bottom english
    let be = dist3(b, e);
    let bx_r = nodes.stick_z;
    let mut beta = -bx_r.atan2(be);
    if beta < 0.0 {
        let q = (bx_r / be).exp();
        beta += 10.0 * PI / 180.0 * (q * q - 1.0);
    }

    let min_theta = min_theta_no_english + beta;
    Ok(py_max0(min_theta) * 180.0 / PI)
}

/// `CueAvoid`: calculates the minimum elevation required to avoid colliding with
/// balls and cushions.
///
/// At every step of `AimMode.aim_task` (and `ViewMode.view_task`) the mode
/// compares the cue elevation with [`CueAvoid::min_theta`] and raises it when it
/// is lower.
///
/// The module singleton `cue_avoid` is a slot of [`Global`]: [`CueAvoid::install`]
/// registers it, [`min_theta`] reads it, the free function [`init_collisions`]
/// (`cue_avoid.init_collisions()`) rebuilds the collision setup of the scene, and
/// [`collision_task`] is the task `cue_avoid.collision_task`.
#[derive(Debug, Clone)]
pub struct CueAvoid {
    /// `self.min_theta`, degrees; `0` at the start.
    pub min_theta: f64,
    /// `self.avoid_nodes`, set by [`CueAvoid::init_collisions`].
    pub avoid_nodes: Option<CueAvoidNodePaths>,
    /// `self.collision_handler`, set by [`CueAvoid::init_collisions`].
    pub collision_handler: Option<CollisionHandlerQueue>,
}

impl Default for CueAvoid {
    fn default() -> Self {
        Self::new()
    }
}

impl CueAvoid {
    /// `CueAvoid()`.
    pub fn new() -> CueAvoid {
        CueAvoid {
            min_theta: 0.0,
            avoid_nodes: None,
            collision_handler: None,
        }
    }

    /// Registers the singleton `cue_avoid` in `Global` (once; the instance outlives
    /// scenes, like the module global does).
    pub fn install(ctx: &mut Ctx) {
        let mut global = ctx.global();
        if global.get::<CueAvoid>().is_none() {
            global.register(CueAvoid::new());
        }
    }

    /// `CueAvoid.init_collisions`: sets up the cue's collision segment, the ball
    /// capsules and the focus ball, and declares the frequently used nodes.
    ///
    /// Python reads the module globals `settings`, `visual` and `multisystem`; here
    /// they are `scene.settings`, `scene` and `scene.multisystem`. Callers that hold
    /// the scene slot out (inside `ctx.slot_scope::<SceneController, _>`) call this
    /// method with their `scene`; everyone else calls [`init_collisions`].
    ///
    /// Errors: whatever the renders raise (`RenderError`), `AssertionError` for a
    /// multisystem without an active system.
    pub fn init_collisions(
        &mut self,
        ctx: &mut Ctx,
        scene: &mut SceneController,
    ) -> std::result::Result<(), RenderError> {
        if !scene.settings.gameplay.cue_collision {
            return Ok(());
        }
        let settings = scene.settings.clone();

        // Global.base.cTrav = CollisionTraverser()
        set_ctrav(ctx, CollisionTraverser::new());
        let handler = CollisionHandlerQueue::new();
        self.collision_handler = Some(handler.clone());

        let cue = scene
            .multisystem
            .active()
            .map_err(RenderError::Core)?
            .cue
            .clone();
        let SystemRender {
            balls,
            cue: cue_render,
            ..
        } = scene.system_mut();
        cue_render.init_collision_handling(ctx.world(), &handler, &settings)?;
        for ball in balls.values_mut() {
            ball.init_collision(ctx.world(), &cue)?;
        }

        // The stick needs a focus ball
        if !cue_render.has_focus {
            let ball = balls
                .get(&cue.cue_ball_id)
                .ok_or_else(|| RenderError::Core(Error::Key(format!("'{}'", cue.cue_ball_id))))?;
            cue_render.init_focus(ctx.world(), ball)?;
        }

        // Declare frequently used nodes
        let render = ctx.global().render;
        self.avoid_nodes = Some(CueAvoidNodePaths {
            scene: render.find(ctx.world(), "scene"),
            cue_collision_node: cue_render.get_node("cue_cseg")?,
            cue_stick_model: cue_render.get_node("cue_stick_model")?,
            cue_stick: cue_render.get_node("cue_stick")?,
            cue_stick_focus: cue_render.get_node("cue_stick_focus")?,
        });
        Ok(())
    }

    /// `CueAvoid.collision_task` on a list of entries: lays the cue's collision
    /// segment flat and sets `min_theta` to the largest angle any entry asks for.
    ///
    /// `entries` are the entries of `collision_handler.entries` (the queue of the
    /// last traversal; G10's `panda::collide` fills it, sort 30 in the frame,
    /// after the tasks); the caller returns `task.cont` itself.
    pub fn collision_task(
        &mut self,
        world: &mut World,
        entries: &[CollisionEntry],
        system: &System,
    ) -> Result<()> {
        let paths = self.avoid_nodes.ok_or_else(|| {
            Error::Attribute("'CueAvoid' object has no attribute 'avoid_nodes'".to_owned())
        })?;
        let mut max_min_theta = 0.0;

        // Lay cue collision segment flat
        let focus_r = paths.cue_stick_focus.get_r(world);
        paths.cue_collision_node.set_r(world, -focus_r);

        let nodes = paths.read(world);
        for entry in entries {
            let min_theta = self.process_collision(entry, &nodes, system)?;
            max_min_theta = py_max(max_min_theta, min_theta);
        }

        self.min_theta = max_min_theta;
        Ok(())
    }

    /// The entries of `collision_handler.entries` as [`CollisionEntry`] values, the
    /// points and normals in the space of the node `scene` (Python asks each entry for
    /// `getSurfacePoint(scene)` and `get_surface_normal(scene)` when it processes it).
    pub fn handler_entries(&self, world: &World) -> Result<Vec<CollisionEntry>> {
        let paths = self.avoid_nodes.ok_or_else(|| {
            Error::Attribute("'CueAvoid' object has no attribute 'avoid_nodes'".to_owned())
        })?;
        let handler = self.collision_handler.as_ref().ok_or_else(|| {
            Error::Attribute("'CueAvoid' object has no attribute 'collision_handler'".to_owned())
        })?;
        Ok(handler
            .entries()
            .iter()
            .map(|entry| CollisionEntry {
                into_node_name: entry.into_node_name(world),
                surface_point: entry.get_surface_point(world, paths.scene).map(widen),
                surface_normal: entry
                    .get_surface_normal(world, paths.scene)
                    .map(widen)
                    .unwrap_or([0.0; 3]),
            })
            .collect())
    }

    /// `CueAvoid.process_collision(entry)`.
    ///
    /// Errors: `NotImplementedError` for a node that is neither a cushion nor a
    /// ball.
    pub fn process_collision(
        &self,
        entry: &CollisionEntry,
        nodes: &CueAvoidNodes,
        system: &System,
    ) -> Result<f64> {
        if entry.surface_point.is_none() {
            // Not a collision we care about
            Ok(0.0)
        } else if entry.into_node_name.starts_with("cushion") {
            self.process_cushion_collision(entry, nodes, system)
        } else if entry.into_node_name.starts_with("ball") {
            self.process_ball_collision(entry, nodes, system)
        } else {
            Err(Error::NotImplemented(format!(
                "CueAvoid :: no collision solver for node {}",
                entry.into_node_name
            )))
        }
    }

    /// `CueAvoid.process_cushion_collision(entry)`.
    pub fn process_cushion_collision(
        &self,
        entry: &CollisionEntry,
        nodes: &CueAvoidNodes,
        system: &System,
    ) -> Result<f64> {
        let cushion = self.get_cushion(entry, system)?;
        let cushion_height = cushion.p1[2];
        let p = entry
            .surface_point
            .ok_or_else(|| Error::Assertion("collision entry has no surface point".to_owned()))?;
        let specs = &system.cue.specs;
        Ok(cushion_min_theta(
            p,
            nodes.stick_model_pos,
            nodes.stick_model_x,
            cushion_height,
            nodes.stick_length,
            specs.shaft_radius_at_tip,
            specs.shaft_radius_at_butt,
        ))
    }

    /// `CueAvoid.process_ball_collision(entry)`.
    pub fn process_ball_collision(
        &self,
        entry: &CollisionEntry,
        nodes: &CueAvoidNodes,
        system: &System,
    ) -> Result<f64> {
        let ball_id = self.get_ball_id(entry)?;

        if ball_id == system.cue.cue_ball_id {
            return Ok(0.0);
        }

        let ball = system
            .balls
            .get(&ball_id)
            .ok_or_else(|| Error::Key(format!("'{ball_id}'")))?;
        let surface_point = entry
            .surface_point
            .ok_or_else(|| Error::Assertion("collision entry has no surface point".to_owned()))?;

        ball_min_theta(
            &BallBlock {
                ball_radius: ball.params.R,
                shaft_radius_at_tip: system.cue.specs.shaft_radius_at_tip,
                normal: entry.surface_normal,
                surface_point,
            },
            nodes,
        )
    }

    /// `CueAvoid.get_cushion(entry)`: the linear cushion segment named by the
    /// `cushion_cplane_<id>` node.
    pub fn get_cushion<'a>(
        &self,
        entry: &CollisionEntry,
        system: &'a System,
    ) -> Result<&'a LinearCushionSegment> {
        let name = &entry.into_node_name;
        let Some(cushion_id) = name.strip_prefix(CUSHION_NODE_PREFIX) else {
            return Err(Error::Assertion(String::new()));
        };
        system
            .table
            .cushion_segments
            .linear
            .get(cushion_id)
            .ok_or_else(|| Error::Key(format!("'{cushion_id}'")))
    }

    /// `CueAvoid.get_ball_id(entry)`: the id in the `ball_csphere_<id>` node name.
    pub fn get_ball_id(&self, entry: &CollisionEntry) -> Result<String> {
        match entry.into_node_name.strip_prefix(BALL_NODE_PREFIX) {
            Some(id) => Ok(id.to_owned()),
            None => Err(Error::Assertion(String::new())),
        }
    }
}

/// `cue_avoid.init_collisions()` for callers that hold the scene slot out (inside
/// `ctx.slot_scope::<SceneController, _>`, like the shot mode): takes only the
/// singleton out of `Global`. Panics (like Python raises) when the scene render fails.
pub fn init_collisions_in(ctx: &mut Ctx, scene: &mut SceneController) {
    CueAvoid::install(ctx);
    ctx.slot_scope::<CueAvoid, _>(|ctx, avoid| {
        avoid
            .init_collisions(ctx, scene)
            .unwrap_or_else(|e| panic!("{e}"));
    });
}

/// The name of the task `tasks.add(cue_avoid.collision_task, "collision_task")`.
pub const COLLISION_TASK: &str = "collision_task";

/// `cue_avoid.min_theta` (`0` while the singleton has not been installed: Python's
/// `CueAvoid()` starts at `0`).
pub fn min_theta(ctx: &mut Ctx) -> f64 {
    ctx.global()
        .get::<CueAvoid>()
        .map_or(0.0, |avoid| avoid.min_theta)
}

/// `cue_avoid.init_collisions()` for callers that do not hold the scene: takes the
/// singleton and the scene out of `Global` for the call.
///
/// Panics (like Python raises) when the scene render fails.
pub fn init_collisions(ctx: &mut Ctx) {
    CueAvoid::install(ctx);
    ctx.slot_scope::<CueAvoid, _>(|ctx, avoid| {
        ctx.slot_scope::<SceneController, _>(|ctx, scene| {
            avoid
                .init_collisions(ctx, scene)
                .unwrap_or_else(|e| panic!("{e}"));
        })
        .expect("the scene (`visual`) has not been registered");
    });
}

/// `tasks.add(cue_avoid.collision_task, "collision_task")`.
pub fn add_collision_task(ctx: &mut Ctx) {
    tasks::add(ctx, COLLISION_TASK, |ctx, _task| collision_task(ctx));
}

/// `cue_avoid.collision_task(task)`: one run of the task (always `task.cont`).
pub fn collision_task(ctx: &mut Ctx) -> TaskStatus {
    ctx.slot_scope::<CueAvoid, _>(|ctx, avoid| {
        ctx.slot_scope::<SceneController, _>(|ctx, scene| {
            let entries = avoid
                .handler_entries(ctx.world())
                .unwrap_or_else(|e| panic!("{e}"));
            let system = scene.multisystem.active().unwrap_or_else(|e| panic!("{e}"));
            avoid
                .collision_task(ctx.world(), &entries, system)
                .unwrap_or_else(|e| panic!("{e}"));
        })
        .expect("the scene (`visual`) has not been registered");
    });
    TaskStatus::Cont
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes() -> CueAvoidNodes {
        CueAvoidNodes {
            stick_model_pos: [0.0; 3],
            stick_model_x: 0.0,
            stick_y: 0.0,
            stick_z: 0.0,
            focus_h: 0.0,
            focus_r: 0.0,
            focus_pos: [0.0; 3],
            stick_length: 1.0,
        }
    }

    #[test]
    fn cue_radius_is_linear_from_tip_to_butt() {
        // r at the tip, R at the butt
        assert_eq!(get_cue_radius(0.0, 1.5, 0.005, 0.0125), 0.005);
        let at_butt = get_cue_radius(1.5, 1.5, 0.005, 0.0125);
        assert!((at_butt - 0.0125).abs() < 1e-15);
    }

    #[test]
    fn python_max_keeps_the_first_argument_on_ties_and_nan() {
        assert_eq!(py_max0(f64::NAN), 0.0);
        assert_eq!(py_max0(-0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(py_max(2.0, f64::NAN), 2.0);
        assert_eq!(py_max(2.0, 3.0), 3.0);
    }

    #[test]
    fn a_node_without_a_solver_is_not_implemented() {
        let avoid = CueAvoid::new();
        let entry = CollisionEntry {
            into_node_name: "pocket_cplane_1".to_owned(),
            surface_point: Some([0.0; 3]),
            surface_normal: [0.0, 0.0, 1.0],
        };
        let system = System::example().unwrap();
        let err = avoid
            .process_collision(&entry, &nodes(), &system)
            .unwrap_err();
        assert_eq!(err.python_name(), "NotImplementedError");
        assert!(err.to_string().contains("pocket_cplane_1"));
    }

    #[test]
    fn an_entry_without_a_surface_point_asks_for_nothing() {
        let avoid = CueAvoid::new();
        let entry = CollisionEntry {
            into_node_name: "anything".to_owned(),
            surface_point: None,
            surface_normal: [0.0; 3],
        };
        let system = System::example().unwrap();
        assert_eq!(
            avoid.process_collision(&entry, &nodes(), &system).unwrap(),
            0.0
        );
    }

    #[test]
    fn node_names_carry_the_ids() {
        let avoid = CueAvoid::new();
        let mut entry = CollisionEntry {
            into_node_name: "ball_csphere_9".to_owned(),
            surface_point: Some([0.0; 3]),
            surface_normal: [0.0; 3],
        };
        assert_eq!(avoid.get_ball_id(&entry).unwrap(), "9");
        entry.into_node_name = "cushion_cplane_12".to_owned();
        assert_eq!(
            avoid.get_ball_id(&entry).unwrap_err().python_name(),
            "AssertionError"
        );
        let system = System::example().unwrap();
        assert_eq!(avoid.get_cushion(&entry, &system).unwrap().id, "12");
    }
}
