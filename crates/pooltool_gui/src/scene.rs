//! Port of pooltool/ani/scene.py
//!
//! [`SceneController`] owns which systems are rendered and the playback of their shot
//! animation (Python's `SceneController` and its module singleton `visual`).
//!
//! The systems rendered are drawn from the multisystem and kept in
//! [`SceneController::systems`], keyed by their index in it. One of them,
//! [`SceneController::active`], owns the table and the environment and is drawn at full
//! opacity. Any others play alongside it at reduced opacity, which is parallel mode.
//!
//! While a playback exists, the visibility of each cue is a function of the playback
//! time: hidden except while its stroke plays. Modes show and hide the cue only when
//! there is no playback.
//!
//! The stroke a player traced for a shot is kept in [`SceneController::strokes`], keyed
//! like `systems`, so it outlives the cue render it was traced on and replays after
//! switching shots.
//!
//! # What differs from Python
//!
//! * **The scene owns the multisystem** (`port/gui.md` 4; `system/datatypes.py`'s module
//!   global `multisystem` is not ported): [`SceneController::multisystem`] is what the
//!   rest of the GUI reads as `multisystem`.
//! * **The scene is a slot** of [`Global`](crate::globals::Global), the module
//!   singleton `visual`: register it with `ctx.global().register(scene)` and reach it
//!   with `ctx.slot_scope::<SceneController, _>(..)`. Its tasks do so.
//! * **Everything that touches nodes takes the context** (`&mut Ctx`: the world, the
//!   task manager, the clock and the slots such as the HUD).
//! * **The renders hold copies** of the system, its balls and its cue (see
//!   [`crate::system::render`]); [`SceneController::attach_system`],
//!   [`SceneController::build_shot_animation`] and parallel mode bring them up to
//!   date from the multisystem. Anything a mode changes in a shot has to be changed in
//!   `multisystem` (the render copy is overwritten from it).
//! * **The settings are a field** ([`SceneController::settings`]): Python reads the
//!   module global `settings` at each use; the app updates this copy when the settings
//!   change. The environment reads the graphics settings once, at construction, like
//!   Python reads them at import.
//! * **The intervals are sampled** (`port/gui.md` 1, [`crate::playback`]): after every
//!   call that makes Panda touch the nodes (`seek`, `play`, the `ivalLoop` step) the
//!   scene puts the poses of the playback's time on them
//!   ([`SceneController::flush_playback`]). Code that holds a [`ShotPlayback`] and
//!   calls its operations itself calls `flush_playback` afterwards; the wrappers
//!   ([`SceneController::play`], [`SceneController::seek`], ...) do both. The per-frame
//!   step of the root interval is the task [`IVAL_TASK`] (sort 20, like `ivalLoop`),
//!   added by `buildup`.
//! * **Hooks are closures with a context** ([`SceneController::add_hook`]), kept until
//!   the playback is replaced.
//! * **`_resume_rebuilt` identifies the playback by a counter**
//!   ([`SceneController::playback_id`]) instead of by identity.
//!
//! The spike scene that rendered a hardcoded nine-ball rack before the port had a scene
//! of its own ([`spike`], used by `run-pooltool` until the application exists).

use std::collections::HashMap;

use bevy::prelude::*;
use pooltool::compat::IndexMap;
use pooltool::config::Settings;
use pooltool::error::Error;
use pooltool::events::datatypes::Event;
use pooltool::system::datatypes::MultiSystem;

use crate::environment::{Environment, TableDims};
use crate::hud::Hud;
use crate::objects::cue::render::StrokeRecording;
use crate::objects::datatypes::{Render, RenderError};
use crate::panda::Ctx;
use crate::panda::task::{SORT_IVAL_LOOP, Task, TaskOptions, TaskStatus};
use crate::playback::{
    BallTrack, CueStroke, EventFilter, HookId, PlaybackState, ShotPlayback, ShotTree, StrokeEntry,
    StrokeSample,
};
use crate::settings::GraphicsConfig;
use crate::system::render::SystemRender;
use crate::tasks;

pub use spike::{SpikeArgs, run_spike};

/// `SceneComponents`: the parts of a scene that `buildup` and `teardown` handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SceneComponents {
    Table,
    Cue,
    Balls,
    Environment,
}

impl SceneComponents {
    /// `list(SceneComponents)`: every component, in the order of the enum.
    pub const ALL: [SceneComponents; 4] = [
        SceneComponents::Table,
        SceneComponents::Cue,
        SceneComponents::Balls,
        SceneComponents::Environment,
    ];

    /// The `StrEnum` value.
    pub fn value(self) -> &'static str {
        match self {
            SceneComponents::Table => "table",
            SceneComponents::Cue => "cue",
            SceneComponents::Balls => "balls",
            SceneComponents::Environment => "environment",
        }
    }
}

/// Seconds of downtime after the balls settle when several systems play together.
pub const PARALLEL_TRAILING_BUFFER: f64 = 0.5;

/// Opacity of the balls of a system playing alongside the active one.
pub const PARALLEL_INACTIVE_ALPHA: f64 = 0.3;

/// The task that calls `playback.tick()` every frame.
pub const TICK_TASK: &str = "shot_playback_tick";
/// The task that resumes a rebuilt playback in the next frame.
pub const RESUME_TASK: &str = "shot_playback_resume";
/// The step of the root interval of the playback (`ivalLoop` of Panda; see the module
/// docs).
pub const IVAL_TASK: &str = "shot_playback_ival";

/// Simulation seconds between render samples at unit playback speed.
pub const RENDER_DT: f64 = 0.01;

/// A hook of the playback: called with the event and the index of the system it belongs
/// to (`EventHook`).
pub type EventHook = Box<dyn FnMut(&mut Ctx, &Event, usize) + Send + Sync>;

/// The graphics settings the renderer reads, from the settings of the application.
pub fn graphics_config(settings: &Settings) -> GraphicsConfig {
    let g = &settings.graphics;
    GraphicsConfig {
        room: g.room,
        floor: g.floor,
        table: g.table,
        shadows: g.shadows,
        shader: g.shader,
        lights: g.lights,
        max_lights: g.max_lights as u32,
        physical_based_rendering: g.physical_based_rendering,
        debug: g.debug,
        fps: g.fps as u32,
        fps_inactive: g.fps_inactive as u32,
        hud: g.hud,
    }
}

/// Owns which systems are rendered and the playback of their shot animation.
pub struct SceneController {
    /// `multisystem`.
    pub multisystem: MultiSystem,
    /// `systems`: the rendered systems by their index in the multisystem, in the order
    /// they were added.
    pub systems: IndexMap<usize, SystemRender>,
    /// `strokes`: the stroke of each shot, by its index.
    pub strokes: HashMap<usize, StrokeRecording>,
    /// `active`.
    pub active: usize,
    /// `environment`.
    pub environment: Environment,
    /// `playback`.
    pub playback: Option<ShotPlayback>,
    /// `playback_speed`.
    pub playback_speed: f64,
    /// The settings the scene renders with (the module global `settings`).
    pub settings: Settings,
    playback_id: u64,
    hooks: Vec<(HookId, EventHook)>,
}

impl std::fmt::Debug for SceneController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneController")
            .field("systems", &self.systems.keys().collect::<Vec<_>>())
            .field("active", &self.active)
            .field("playback", &self.playback)
            .field("playback_speed", &self.playback_speed)
            .finish_non_exhaustive()
    }
}

impl SceneController {
    /// `SceneController(multisystem)`.
    pub fn new(multisystem: MultiSystem, settings: Settings) -> Self {
        Self {
            multisystem,
            systems: IndexMap::new(),
            strokes: HashMap::new(),
            active: 0,
            environment: Environment::new(&graphics_config(&settings)),
            playback: None,
            playback_speed: 1.0,
            settings,
            playback_id: 0,
            hooks: Vec::new(),
        }
    }

    /// `system`: the render of the active system (`KeyError` in Python when no system
    /// is attached: a panic here).
    pub fn system(&self) -> &SystemRender {
        self.systems
            .get(&self.active)
            .unwrap_or_else(|| panic!("KeyError: {}", self.active))
    }

    /// `system`, to change.
    pub fn system_mut(&mut self) -> &mut SystemRender {
        let active = self.active;
        self.systems
            .get_mut(&active)
            .unwrap_or_else(|| panic!("KeyError: {active}"))
    }

    /// `table`.
    pub fn table(&self) -> &crate::objects::table::render::TableRender {
        &self.system().table
    }

    /// `balls`.
    pub fn balls(&self) -> &IndexMap<String, crate::objects::ball::render::BallRender> {
        &self.system().balls
    }

    /// `cue`.
    pub fn cue(&self) -> &crate::objects::cue::render::CueRender {
        &self.system().cue
    }

    /// `is_parallel_mode`.
    pub fn is_parallel_mode(&self) -> bool {
        self.systems.len() > 1
    }

    /// The identity of the current playback: it changes whenever one is built.
    pub fn playback_id(&self) -> u64 {
        self.playback_id
    }

    /// `attach_system(index)`: make the system at `index` in the multisystem the only one
    /// rendered.
    pub fn attach_system(&mut self, index: usize) -> Result<(), RenderError> {
        let system = self.multisystem.get(index as isize)?;
        let render = SystemRender::from_system(system);
        self.systems = IndexMap::new();
        self.systems.insert(index, render);
        self.active = index;
        Ok(())
    }

    /// `record_stroke(stroke)`: keep `stroke` as the stroke of the active shot. (Python
    /// keys by `active_index`, `None` for a multisystem without an active system, which
    /// no index finds again; nothing is kept then.)
    pub fn record_stroke(&mut self, stroke: StrokeRecording) {
        if let Some(index) = self.multisystem.active_index
            && index >= 0
        {
            self.strokes.insert(index as usize, stroke);
        }
    }

    /// `reset_animation()`: set objects to initial states and remove the animation.
    pub fn reset_animation(&mut self) {
        let Some(playback) = self.playback.as_mut() else {
            return;
        };
        playback.destroy();
        self.playback = None;
        self.hooks.clear();
    }

    /// `render_table()`.
    pub fn render_table(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let settings = self.settings.clone();
        self.system_mut().table.render(ctx.world(), &settings)
    }

    /// `render_balls()`.
    pub fn render_balls(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        for ball in self.system_mut().balls.values_mut() {
            ball.render(ctx)?;
            ball.reset_angular_integration(ctx.world())?;
        }
        Ok(())
    }

    /// `render_cue()`.
    pub fn render_cue(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        self.system_mut().cue.render(ctx.world())
    }

    /// `unrender_table()`.
    pub fn unrender_table(&mut self, ctx: &mut Ctx) {
        self.system_mut().table.remove_nodes(ctx.world());
    }

    /// `unrender_balls()`.
    pub fn unrender_balls(&mut self, ctx: &mut Ctx) {
        for ball in self.system_mut().balls.values_mut() {
            ball.remove_nodes(ctx);
        }
    }

    /// `unrender_cue()`.
    pub fn unrender_cue(&mut self, ctx: &mut Ctx) {
        self.system_mut().cue.remove_nodes(ctx.world());
    }

    /// `buildup(components)`; `None` is every component.
    pub fn buildup(
        &mut self,
        ctx: &mut Ctx,
        components: Option<&[SceneComponents]>,
    ) -> Result<(), RenderError> {
        let components = components.unwrap_or(&SceneComponents::ALL);
        self.playback_speed = 1.0;

        if components.contains(&SceneComponents::Table) {
            self.render_table(ctx)?;
        }
        if components.contains(&SceneComponents::Balls) {
            self.render_balls(ctx)?;
        }
        if components.contains(&SceneComponents::Cue) {
            self.render_cue(ctx)?;
        }
        if components.contains(&SceneComponents::Environment) {
            let table = self.system().table.table();
            let dims = TableDims {
                w: table.w()?,
                l: table.l()?,
                height: table.height,
                lights_height: table.lights_height,
            };
            let graphics = graphics_config(&self.settings);
            self.environment.init(ctx.world(), dims, &graphics)?;
        }

        tasks::add(ctx, TICK_TASK, |ctx, task| {
            ctx.slot_scope::<SceneController, _>(|ctx, scene| scene.tick_task(ctx, task))
                .unwrap_or(TaskStatus::Cont)
        });
        tasks::add_with(
            ctx,
            IVAL_TASK,
            TaskOptions::sorted(SORT_IVAL_LOOP),
            |ctx, _task| {
                ctx.slot_scope::<SceneController, _>(|ctx, scene| scene.step_frame(ctx))
                    .unwrap_or(Ok(()))
                    .ok();
                TaskStatus::Cont
            },
        );
        Ok(())
    }

    /// `_tick_task(task)`: fires the hooks of the events the playback has passed.
    pub fn tick_task(&mut self, ctx: &mut Ctx, _task: &mut Task) -> TaskStatus {
        self.tick(ctx);
        TaskStatus::Cont
    }

    /// `playback.tick()` and the hooks it fires.
    pub fn tick(&mut self, ctx: &mut Ctx) {
        let Some(playback) = self.playback.as_mut() else {
            return;
        };
        for fired in playback.tick() {
            if let Some((_, hook)) = self.hooks.iter_mut().find(|(id, _)| *id == fired.hook) {
                hook(ctx, &fired.event, fired.index);
            }
        }
    }

    /// `playback.add_hook(when, hook)` on the current playback: `hook` is called for each
    /// event passing `when` as playback passes its time. `None` without a playback. The
    /// hook ends with the playback.
    pub fn add_hook(&mut self, when: EventFilter, hook: EventHook) -> Option<HookId> {
        let id = self.playback.as_mut()?.add_hook(when);
        self.hooks.push((id, hook));
        Some(id)
    }

    /// The `ivalLoop` step of the playback tree in this frame, and the nodes it sets.
    pub fn step_frame(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.step_frame(now);
        }
        self.flush_playback(ctx)
    }

    /// Puts on the nodes what the playback's intervals left there since the last call
    /// (see the module docs): the poses of the balls and the strokes of the cues at the
    /// time the tree was last set to.
    pub fn flush_playback(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let Some(playback) = self.playback.as_mut() else {
            return Ok(());
        };
        let Some(root_t) = playback.take_effect() else {
            return Ok(());
        };
        let tree = playback.tree();
        let world = ctx.world();
        for (track, sample) in tree.ball_samples(root_t) {
            if let Some(ball) = self
                .systems
                .get(&track.system)
                .and_then(|system| system.balls.get(&track.ball_id))
            {
                ball.apply_sample(world, &sample)?;
            }
        }
        for (entry, sample) in tree.stroke_samples(root_t) {
            if let Some(system) = self.systems.get(&entry.system) {
                apply_stroke_sample(world, system, &sample)?;
            }
        }
        Ok(())
    }

    /// `playback.play()`.
    pub fn play(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.play(now);
        }
        self.flush_playback(ctx)
    }

    /// `playback.pause()`.
    pub fn pause(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        if let Some(playback) = self.playback.as_mut() {
            playback.pause();
        }
        self.flush_playback(ctx)
    }

    /// `playback.resume()`.
    pub fn resume(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.resume(now);
        }
        self.flush_playback(ctx)
    }

    /// `playback.stop()`.
    pub fn stop(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        if let Some(playback) = self.playback.as_mut() {
            playback.stop();
        }
        self.flush_playback(ctx)
    }

    /// `playback.restart()`.
    pub fn restart(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.restart(now);
        }
        self.flush_playback(ctx)
    }

    /// `playback.seek(t)`.
    pub fn seek(&mut self, ctx: &mut Ctx, t: f64) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.seek(now, t);
        }
        self.flush_playback(ctx)
    }

    /// `playback.step(dt)`.
    pub fn step(&mut self, ctx: &mut Ctx, dt: f64) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.step(now, dt);
        }
        self.flush_playback(ctx)
    }

    /// `playback.loop = value`.
    pub fn set_loop(&mut self, ctx: &mut Ctx, value: bool) -> Result<(), RenderError> {
        let now = ctx.clock().frame_time();
        if let Some(playback) = self.playback.as_mut() {
            playback.set_loop(now, value);
        }
        self.flush_playback(ctx)
    }

    /// `teardown(components)`: stop the animation, leave parallel mode, and remove the
    /// components' nodes; `None` is every component.
    pub fn teardown(&mut self, ctx: &mut Ctx, components: Option<&[SceneComponents]>) {
        let components = components.unwrap_or(&SceneComponents::ALL);
        self.reset_animation();
        tasks::remove(ctx, TICK_TASK);
        tasks::remove(ctx, IVAL_TASK);
        tasks::remove(ctx, RESUME_TASK);
        self.unrender_inactive_systems(ctx);

        if components.contains(&SceneComponents::Table) {
            self.unrender_table(ctx);
        }
        if components.contains(&SceneComponents::Balls) {
            self.unrender_balls(ctx);
        }
        if components.contains(&SceneComponents::Cue) {
            self.unrender_cue(ctx);
        }
        if components.contains(&SceneComponents::Environment) {
            self.environment.teardown(ctx.world());
        }
    }

    /// `switch_rendered_system(multisystem_idx)`: convenience method for switching which
    /// system in the multisystem is rendered.
    pub fn switch_rendered_system(
        &mut self,
        ctx: &mut Ctx,
        multisystem_idx: isize,
    ) -> Result<(), RenderError> {
        let components_to_refresh = [SceneComponents::Cue, SceneComponents::Balls];
        self.teardown(ctx, Some(&components_to_refresh));
        self.multisystem.set_active(multisystem_idx)?;
        let index = self.active_multisystem_index()?;
        self.attach_system(index)?;
        self.buildup(ctx, Some(&components_to_refresh))
    }

    fn active_multisystem_index(&self) -> Result<usize, RenderError> {
        match self.multisystem.active_index {
            Some(i) if i >= 0 => Ok(i as usize),
            _ => Err(RenderError::Core(Error::Assertion(String::new()))),
        }
    }

    /// `change_speed(factor)`: rebuild the animation at a new speed, keeping its time and
    /// entering loop mode.
    pub fn change_speed(&mut self, ctx: &mut Ctx, factor: f64) -> Result<(), RenderError> {
        self.playback_speed *= factor;
        self.rebuild_animation(ctx)?;
        self.set_loop(ctx, true)
    }

    /// `enter_parallel_mode()`: render every eligible system in the multisystem and play
    /// them together.
    ///
    /// A system is eligible if it is simulated, or if it is the newest one, which in the
    /// game is the shot not yet taken. Playback keeps its time and state, and loops.
    pub fn enter_parallel_mode(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        if self.is_parallel_mode() {
            return Ok(());
        }

        let max_index = self.multisystem.max_index();
        for idx in 0..self.multisystem.len() {
            if idx == self.active {
                continue;
            }
            let system = &self.multisystem.multisystem[idx];
            if !system.simulated() && idx as isize != max_index {
                continue;
            }

            let mut system_render = SystemRender::from_system(system);
            for ball in system_render.balls.values_mut() {
                ball.render(ctx)?;
            }
            system_render.cue.render(ctx.world())?;
            self.systems.insert(idx, system_render);
        }

        self.update_opacities(ctx)?;
        self.rebuild_animation(ctx)?;
        self.set_loop(ctx, true)
    }

    /// `exit_parallel_mode()`: remove every system but the active one and rebuild its
    /// animation.
    pub fn exit_parallel_mode(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        if !self.is_parallel_mode() {
            return Ok(());
        }

        self.unrender_inactive_systems(ctx);
        self.update_opacities(ctx)?;
        self.rebuild_animation(ctx)
    }

    /// `set_parallel_active(index)`: bring the rendered system at `index` to full
    /// opacity.
    pub fn set_parallel_active(&mut self, ctx: &mut Ctx, index: usize) -> Result<(), RenderError> {
        if !self.systems.contains_key(&index) {
            return Err(RenderError::Core(Error::Assertion(String::new())));
        }
        self.active = index;
        self.update_opacities(ctx)
    }

    fn unrender_inactive_systems(&mut self, ctx: &mut Ctx) {
        let indices: Vec<usize> = self.systems.keys().copied().collect();
        for idx in indices {
            if idx == self.active {
                continue;
            }
            let Some(mut system_render) = self.systems.shift_remove(&idx) else {
                continue;
            };
            for ball in system_render.balls.values_mut() {
                ball.remove_nodes(ctx);
            }
            system_render.cue.remove_nodes(ctx.world());
        }
    }

    fn update_opacities(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let active = self.active;
        for (idx, system_render) in self.systems.iter_mut() {
            if *idx == active {
                for ball in system_render.balls.values_mut() {
                    ball.set_alpha(ctx.world(), 1.0)?;
                }
                system_render
                    .cue
                    .show_node(ctx.world(), "cue_stick_model")?;
            } else {
                for ball in system_render.balls.values_mut() {
                    ball.set_alpha(ctx.world(), PARALLEL_INACTIVE_ALPHA)?;
                }
                system_render
                    .cue
                    .hide_node(ctx.world(), "cue_stick_model")?;
            }
        }
        Ok(())
    }

    /// `switch_to_shot(shot_index)`: switch to a different system in the system
    /// collection.
    ///
    /// Outside parallel mode the shot's animation is built and played in loop mode,
    /// paused if the animation being left was not playing.
    pub fn switch_to_shot(&mut self, ctx: &mut Ctx, shot_index: isize) -> Result<(), RenderError> {
        self.multisystem.set_active(shot_index)?;

        if self.is_parallel_mode() {
            let index = self.active_multisystem_index()?;
            return self.set_parallel_active(ctx, index);
        }

        let state = self
            .playback
            .as_ref()
            .map_or(PlaybackState::Stopped, |p| p.state());
        self.reset_animation();

        let active_index = self.active_multisystem_index()? as isize;
        self.switch_rendered_system(ctx, active_index)?;
        {
            let active = self.multisystem.active()?;
            let system_cue = &active.cue;
            let cue_ball = active.balls.get(&system_cue.cue_ball_id);
            ctx.slot_scope::<Hud, _>(|ctx, hud| hud.update_cue(ctx, system_cue, cue_ball))
                .transpose()?;
        }

        // Changing to a different shot is considered advanced maneuvering, so we enter
        // loop mode
        self.build_shot_animation(ctx, true, 0.0)?;

        self.set_loop(ctx, true)?;
        self.play(ctx)?;

        if state != PlaybackState::Playing {
            self.pause(ctx)?;
        }
        Ok(())
    }

    /// `rebuild_animation()`: rebuild the shot animation, keeping the current time,
    /// state, and loop mode.
    ///
    /// A playing animation comes back paused at its time and resumes on the next frame.
    /// Panda3D stamps a resumed interval with the current frame's time, so resuming in
    /// the frame that built the animation would play the build's stall through as a
    /// skip.
    pub fn rebuild_animation(&mut self, ctx: &mut Ctx) -> Result<(), RenderError> {
        let Some(playback) = self.playback.as_ref() else {
            return self.build_shot_animation(ctx, true, 0.0);
        };

        let (t, state, loop_) = (playback.t(), playback.state(), playback.loop_());
        self.reset_animation();
        self.build_shot_animation(ctx, true, 0.0)?;

        let now = ctx.clock().frame_time();
        let playback = self.playback.as_mut().expect("just built");
        // `playback.loop = loop`: the new playback does not loop and nothing plays yet
        playback.set_loop(now, loop_);

        if matches!(state, PlaybackState::Playing | PlaybackState::Paused) {
            self.play(ctx)?;
            self.pause(ctx)?;
        }

        self.seek(ctx, t)?;

        if state == PlaybackState::Playing {
            let id = self.playback_id;
            tasks::add_later(ctx, 0.0, RESUME_TASK, move |ctx, _task| {
                ctx.slot_scope::<SceneController, _>(|ctx, scene| scene.resume_rebuilt(ctx, id))
                    .and_then(Result::ok);
                TaskStatus::Done
            });
        }
        Ok(())
    }

    /// `_resume_rebuilt(playback, task)`: resumes the playback with identity `id` if it is
    /// still the current one.
    pub fn resume_rebuilt(&mut self, ctx: &mut Ctx, id: u64) -> Result<(), RenderError> {
        if self.playback.is_some() && self.playback_id == id {
            self.resume(ctx)?;
        }
        Ok(())
    }

    /// `build_shot_animation(animate_stroke, trailing_buffer)`: build the shot animation
    /// over the rendered systems.
    ///
    /// Every system's stroke is in the tree, delayed so that all strikes land at t=0, and
    /// its balls hold their initial state until then. Each cue is posed at its shot's cue
    /// ball and hidden except while its stroke plays. The playback starts stopped, in
    /// single-pass mode. In parallel mode the trailing buffer is
    /// [`PARALLEL_TRAILING_BUFFER`].
    ///
    /// `animate_stroke`: if false, no strokes are built and the cues stay hidden.
    /// `trailing_buffer`: seconds of downtime appended after the balls come to rest.
    pub fn build_shot_animation(
        &mut self,
        ctx: &mut Ctx,
        animate_stroke: bool,
        trailing_buffer: f64,
    ) -> Result<(), RenderError> {
        let trailing_buffer = if self.is_parallel_mode() {
            PARALLEL_TRAILING_BUFFER
        } else {
            trailing_buffer
        };
        let settings = self.settings.clone();
        let speed = self.playback_speed;

        for (idx, system_render) in self.systems.iter_mut() {
            system_render.set_system(self.multisystem.get(*idx as isize)?);
            system_render.resample(ctx.world(), &settings, RENDER_DT * speed)?;
            for ball in system_render.balls.values_mut() {
                if !ball.rendered() {
                    ball.render(ctx)?;
                }
            }
            system_render.place_balls_initially(ctx.world())?;
        }

        let mut strokes: Vec<StrokeEntry> = Vec::new();
        for (idx, system_render) in self.systems.iter_mut() {
            if !system_render.cue.rendered() {
                system_render.cue.render(ctx.world())?;
            }

            system_render.pose_cue(ctx.world())?;
            system_render.cue.hide(ctx.world())?;

            if !animate_stroke {
                continue;
            }

            let stroke = self.strokes.get(idx).cloned().unwrap_or_default();
            let sequence = system_render
                .cue
                .get_stroke_sequence(ctx.world(), &stroke)?;
            let cue_stick = system_render.cue.get_node("cue_stick")?;
            let start = cue_stick.get_pos(ctx.world()).to_array();
            strokes.push(StrokeEntry {
                system: *idx,
                track: Box::new(CueStroke { sequence, start }),
            });
        }

        let hold = strokes
            .iter()
            .map(|entry| entry.track.duration_ticks())
            .max()
            .map_or(0.0, crate::playback::from_ticks);

        // This takes ~90% of this method's execution time
        let mut balls: Vec<BallTrack> = Vec::new();
        for (idx, system_render) in self.systems.iter() {
            for (ball_id, ball) in system_render.balls.iter() {
                let sequence = ball.get_playback_sequence(ctx.world(), speed, hold)?;
                if !sequence.is_empty() {
                    balls.push(BallTrack {
                        system: *idx,
                        ball_id: ball_id.clone(),
                        sequence,
                    });
                }
            }
        }

        let tree = ShotTree::from_tracks(balls, strokes, trailing_buffer);
        let events: Vec<(usize, &[Event])> = self
            .systems
            .keys()
            .map(|idx| (*idx, self.multisystem.multisystem[*idx].events.as_slice()))
            .collect();
        let playback = ShotPlayback::from_parts(tree, false, speed, &events);
        self.hooks.clear();
        self.playback = Some(playback);
        self.playback_id += 1;
        Ok(())
    }
}

/// What the stroke of a cue leaves on its nodes: the stick shown or hidden, and where it
/// is.
fn apply_stroke_sample(
    world: &mut World,
    system: &SystemRender,
    sample: &StrokeSample,
) -> Result<(), RenderError> {
    let cue_stick = system.cue.get_node("cue_stick")?;
    if let Some(pos) = sample.pos {
        cue_stick.set_pos(world, Vec3::from(pos));
    }
    if sample.shown {
        cue_stick.show(world);
    } else {
        cue_stick.hide(world);
    }
    Ok(())
}

/// The scene of the rendering spike, before the port: a hardcoded nine-ball rack
/// (see [`crate::spike_data`]) on the Panda runtime. `run-pooltool` starts it until the
/// application (G16, G19) exists.
pub mod spike {
    use std::path::PathBuf;

    use bevy::asset::AssetMetaCheck;
    use bevy::prelude::*;
    use bevy::window::{ExitCondition, WindowResolution};
    use bevy::winit::WinitPlugin;

    use crate::assets::asset_dir;
    use crate::camera::{SpikeRigState as CameraState, spawn_rig};
    use crate::constants::{SHADOW_LAYERS, SHADOW_SCALE_START, SHADOW_SCALE_STOP, model_dir};
    use crate::environment::{Environment, TableDims};
    use crate::globals::Global;
    use crate::panda::loader::{load_model, set_min_filter_linear};
    use crate::panda::nodepath::Transparency;
    use crate::panda::{NodePath, PandaRuntimePlugin};
    use crate::screenshot::{ScreenshotPlugin, render_target, target_image};
    use crate::settings::Settings;
    use crate::simplepbr::{SimplePbrPlugin, SimplePbrSettings};
    use crate::spike_data::{
        BALLS, CAMERA_STATES, CUE_POS, CUE_QUAT, SpikeCameraState, TABLE_HEIGHT, TABLE_L, TABLE_W,
    };

    const BALL_SET: &str = "pooltool_pocket";
    const TABLE_MODEL: &str = "table/seven_foot_showood/seven_foot_showood";
    const CUE_MODEL: &str = "cue/cue/cue.glb";

    /// `TableModelDescr.get_path`: the `_pbr` variant when
    /// `physical_based_rendering` is on.
    fn model_file(stem: &str, pbr: bool) -> PathBuf {
        model_dir().join(if pbr {
            format!("{stem}_pbr.glb")
        } else {
            format!("{stem}.glb")
        })
    }

    /// What the spike should do.
    #[derive(Debug, Clone)]
    pub struct SpikeArgs {
        /// Render one frame to this PNG and exit; otherwise open a window.
        pub screenshot: Option<PathBuf>,
        /// With `--window-screenshot <path>`: open a window, save what it shows, exit
        /// (checks that the window path stores the same bytes as the image path).
        pub window_screenshot: Option<PathBuf>,
        /// `--pbr`: `settings.graphics.physical_based_rendering`, which selects the
        /// `*_pbr.glb` models of the table, room and floor.
        pub pbr: bool,
        /// `--no-shader`: `settings.graphics.shader = false`, `render.set_shader_off()`.
        pub no_shader: bool,
        /// `--cue`: show the cue stick (the look-parity screens have it hidden).
        pub cue: bool,
        /// Name of one of [`CAMERA_STATES`].
        pub camera: String,
        pub size: (u32, u32),
    }

    impl Default for SpikeArgs {
        fn default() -> Self {
            let system = crate::settings::SystemConfig::default();
            Self {
                screenshot: None,
                window_screenshot: None,
                pbr: false,
                no_shader: false,
                cue: false,
                camera: "offcenter".into(),
                size: (system.window_width, system.window_height()),
            }
        }
    }

    impl SpikeArgs {
        /// `--screenshot <path>`, `--window-screenshot <path>`, `--camera <name>`, `--size <w>x<h>`.
        pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
            let mut out = Self::default();
            let mut args = args.into_iter();
            while let Some(arg) = args.next() {
                let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
                match arg.as_str() {
                    "--screenshot" => out.screenshot = Some(PathBuf::from(value("a path")?)),
                    "--window-screenshot" => {
                        out.window_screenshot = Some(PathBuf::from(value("a path")?))
                    }
                    "--pbr" => out.pbr = true,
                    "--no-shader" => out.no_shader = true,
                    "--cue" => out.cue = true,
                    "--camera" => out.camera = value("a camera state name")?,
                    "--size" => {
                        let text = value("WIDTHxHEIGHT")?;
                        let (w, h) = text
                            .split_once('x')
                            .ok_or_else(|| format!("bad size {text:?}, expected WIDTHxHEIGHT"))?;
                        out.size = (
                            w.parse().map_err(|_| format!("bad width in {text:?}"))?,
                            h.parse().map_err(|_| format!("bad height in {text:?}"))?,
                        );
                    }
                    other => return Err(format!("unknown argument {other:?}")),
                }
            }
            Ok(out)
        }
    }

    fn camera_state(name: &str) -> Option<CameraState> {
        let s: &SpikeCameraState = CAMERA_STATES.iter().find(|s| s.name == name)?;
        Some(CameraState {
            cam_hpr: Vec3::from(s.cam_hpr),
            cam_pos: Vec3::from(s.cam_pos),
            fixation_hpr: Vec3::from(s.fixation_hpr),
            fixation_pos: Vec3::from(s.fixation_pos),
        })
    }

    /// Opens the spike scene in a window, or renders it to a PNG.
    pub fn run_spike(args: SpikeArgs) -> Result<(), String> {
        let state = camera_state(&args.camera).ok_or_else(|| {
            let names: Vec<_> = CAMERA_STATES.iter().map(|s| s.name).collect();
            format!(
                "unknown camera state {:?}; known: {}",
                args.camera,
                names.join(", ")
            )
        })?;
        let mut settings = Settings::default();
        settings.graphics.physical_based_rendering = args.pbr;
        settings.graphics.shader = !args.no_shader;

        let mut app = App::new();
        let plugins = DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_dir().to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(ImagePlugin::default());
        if args.screenshot.is_some() {
            // No window: the camera renders into an image.
            app.add_plugins(
                plugins
                    .set(WindowPlugin {
                        primary_window: None,
                        exit_condition: ExitCondition::DontExit,
                        ..default()
                    })
                    .disable::<WinitPlugin>(),
            );
        } else {
            app.add_plugins(
                plugins.set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "pooltool".into(),
                        resolution: WindowResolution::new(args.size.0, args.size.1)
                            .with_scale_factor_override(1.0),
                        ..default()
                    }),
                    ..default()
                }),
            );
        }
        app.add_plugins((PandaRuntimePlugin, SimplePbrPlugin))
            .insert_resource(SimplePbrSettings {
                // `if not settings.graphics.shader: render.set_shader_off()`
                shader_off: !settings.graphics.shader,
                max_lights: settings.graphics.max_lights as usize,
            })
            .insert_resource(settings.clone());

        let target = args.screenshot.as_ref().map(|path| {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            let handle = target_image(&mut images, args.size.0, args.size.1);
            (path.clone(), handle)
        });
        if let Some((path, handle)) = &target {
            app.add_plugins(ScreenshotPlugin {
                path: path.clone(),
                target: Some(handle.clone()),
            });
        } else if let Some(path) = &args.window_screenshot {
            app.add_plugins(ScreenshotPlugin {
                path: path.clone(),
                target: None,
            });
        }

        let render_target = target.as_ref().map(|(_, handle)| render_target(handle));
        app.insert_resource(SpikeSetup {
            state,
            target: render_target,
            cue: args.cue,
        })
        .add_systems(Startup, setup_spike);
        app.run();
        Ok(())
    }

    #[derive(Resource)]
    struct SpikeSetup {
        state: CameraState,
        target: Option<bevy::camera::RenderTarget>,
        cue: bool,
    }

    /// `BallRender.get_scale_factor`: the factor that gives the model the ball's
    /// radius (`m, M = node.getTightBounds(); model_R = (M - m)[0] / 2`).
    fn get_scale_factor(world: &World, node: NodePath, radius: f32) -> f32 {
        let (min, max) = node
            .get_tight_bounds(world)
            .expect("a ball model has geometry");
        let model_r = (max - min).x / 2.0;
        radius / model_r
    }

    /// `SceneController.buildup` + `Environment.init` for the spike scene.
    fn setup_spike(world: &mut World) {
        let (state, target, cue) = {
            let setup = world.resource::<SpikeSetup>();
            (setup.state, setup.target.clone(), setup.cue)
        };
        let settings = world.resource::<Settings>().clone();
        let pbr = settings.graphics.physical_based_rendering;
        let render = world.resource::<Global>().render;
        let scene = render.attach_new_node(world, "scene");

        // The table model is the `table` node; balls, shadows, the cue and the camera
        // rig are parented to it.
        let table = load_model(world, &model_file(TABLE_MODEL, pbr)).expect("table model");
        table.reparent_to(world, scene);
        table.set_name(world, "table");

        // Room, floor and lights.
        let mut environment = Environment::new(&settings.graphics);
        environment
            .init(
                world,
                TableDims {
                    w: f64::from(TABLE_W),
                    l: f64::from(TABLE_L),
                    height: f64::from(TABLE_HEIGHT),
                    lights_height: 0.0,
                },
                &settings.graphics,
            )
            .expect("room and floor");
        world.insert_resource(environment);

        // Balls and their shadows (`BallRender.init_sphere`, `init_shadow`).
        let radius = 0.028575;
        let shadow_path = model_dir().join(format!("balls/{BALL_SET}/shadow.glb"));
        for ball in BALLS {
            let position = table.attach_new_node(world, &format!("ball_{}_position", ball.id));
            let sphere = load_model(
                world,
                &model_dir().join(format!("balls/{BALL_SET}/{}.glb", ball.id)),
            )
            .expect("ball model");
            sphere.reparent_to(world, position);
            // https://discourse.panda3d.org/t/visual-artifact-at-poles-of-uv-sphere-gltf-format/27975/8
            set_min_filter_linear(world, sphere);
            let scale = get_scale_factor(world, sphere, radius);
            sphere.set_scale_all(world, scale);
            sphere.set_quat(world, Quat::from_array(ball.quat));
            position.set_pos(world, Vec3::from(ball.pos));

            let shadow = table.attach_new_node(world, &format!("shadow_{}", ball.id));
            shadow.set_pos(world, Vec3::new(ball.pos[0], ball.pos[1], 0.0));
            // allow transparency of shadow to change
            shadow.set_transparency(world, Transparency::Alpha);
            // Shadows of different balls are coplanar on the table: no depth writes.
            shadow.set_depth_write(world, false);
            let n = SHADOW_LAYERS as f32;
            for i in 0..SHADOW_LAYERS {
                let layer_scale = SHADOW_SCALE_START
                    + (SHADOW_SCALE_STOP - SHADOW_SCALE_START) * i as f32 / (n - 1.0);
                let layer = load_model(world, &shadow_path).expect("shadow model");
                layer.reparent_to(world, shadow);
                let factor = get_scale_factor(world, layer, radius);
                layer.set_scale_all(world, factor * layer_scale);
                layer.set_z(world, 0.0005 * (1.0 - i as f32 / n));
                layer.set_alpha_scale(world, (-(i as f32) / n).exp());
            }
        }

        // The cue (`CueRender.init_model`), posed by `pose_cue`.
        if cue {
            let stick = load_model(world, &model_dir().join(CUE_MODEL)).expect("cue model");
            stick.reparent_to(world, table);
            stick.set_pos(world, Vec3::from(CUE_POS));
            stick.set_quat(world, Quat::from_array(CUE_QUAT));
        }

        let parent = table.entity().expect("table node");
        spawn_rig(&mut world.commands(), parent, &state, target);
        world.flush();
    }
}
