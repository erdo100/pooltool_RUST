//! No Python original (Panda3D): the small Panda3D that pooltool's GUI code runs on.
//!
//! pooltool's GUI code is imperative: modes add and remove named tasks, register
//! key events, move `NodePath`s and read globals. Porting it 1:1 is easiest when
//! the Rust side offers the same primitives, so this module re-creates the parts
//! of Panda3D that pooltool uses on top of Bevy (`port/gui.md` section 1).
//!
//! # One frame
//!
//! [`frame`] is one exclusive Bevy system. It is Panda's `taskMgr.step()`: it
//! runs the task manager, whose tasks keep Panda's sort order:
//!
//! | sort | task | what it does here |
//! |---|---|---|
//! | -50 | `dataLoop` | raw input (Bevy messages queued by [`window::PandaWindowPlugin`]) becomes Panda events and mouse state |
//! | 0 | `eventManager` | dispatches the queued events to the handlers of [`messenger`], before any pooltool task of sort 0 |
//! | 0 | pooltool's tasks | in the order they were added |
//! | 20 | `ivalLoop` | the intervals of [`lerp`] |
//! | 30 | `collisionLoop`, 49 `simplepbr update` | added by the packages that own them (G10, G03) |
//!
//! The frame ends with the clock tick ([`clock::Clock::tick`]), where the frame
//! limiter of `ClockObject.MLimited` sleeps. Bevy extracts and renders after it.
//!
//! # Parts
//!
//! | module | Panda3D |
//! |---|---|
//! | [`hpr`] | HPR angles, quaternions and matrices |
//! | [`nodepath`] | `NodePath` |
//! | [`task`] | `taskMgr` |
//! | [`messenger`] | `messenger`, `ButtonThrower` |
//! | [`clock`] | `ClockObject` |
//! | [`lerp`] | `LerpFunc`, `Parallel`, `Sequence`, `Wait`, blend types |
//! | [`window`] | `WindowProperties`, window events, the Bevy window |
//!
//! # Headless use
//!
//! Everything in this module runs without a window or a GPU: a test builds an
//! `App` with [`PandaRuntimePlugin`], pushes [`messenger::InputEvent`]s into
//! `PandaRuntime::input`, and calls `app.update()` (one frame per call).
//!
//! # Coordinates
//!
//! pooltool places everything in Panda3D's coordinate system: right handed, **z
//! up**, **y forward**, meters. Bevy is right handed with **y up** and the camera
//! looking down **-z**. The scene is built in Panda coordinates under one root
//! entity ([`spawn_root`], `NodePath::new_root`) whose rotation maps them into
//! Bevy's frame, so every number from the Python code (positions, HPR angles,
//! quaternions) is used as is.
//!
//! glTF files are y up. panda3d-gltf rotates them into z up on load; here the
//! rotation is [`gltf_to_panda`], applied to the model's root entity. (The two
//! rotations cancel: a glTF mesh below the root is drawn exactly as stored.)

pub mod aspect_lock;
pub mod clock;
pub mod hpr;
pub mod lerp;
pub mod messenger;
pub mod nodepath;
pub mod task;
pub mod window;

// Panda3D modules of other packages (stubs, see `port/gui.md` section 2).
pub mod collide;
pub mod directgui;
pub mod frame_rate_meter;
pub mod gui2d;
pub mod light;
pub mod loader;
pub mod text;

use bevy::prelude::*;

use crate::globals::Global;
use clock::Clock;
use messenger::{Messenger, PandaInput};
use task::{SORT_DATA_LOOP, SORT_EVENT_MANAGER, SORT_IVAL_LOOP, TaskMgr, TaskOptions, TaskStatus};

pub use hpr::hpr_to_quat;
pub use nodepath::NodePath;

/// Marks the entities that map Panda3D's frame into Bevy's. The Python
/// `render` node is such an entity; `render2d` is another.
#[derive(Component, Debug, Default)]
pub struct PandaRoot;

/// The rotation that takes Panda3D coordinates `(x, y, z)` to Bevy's `(x, z, -y)`.
pub fn panda_to_bevy() -> Quat {
    Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// The rotation panda3d-gltf applies to a glTF scene: y up to z up.
pub fn gltf_to_panda() -> Quat {
    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
}

/// A point in Panda3D's frame, seen in Bevy's world frame.
pub fn to_bevy(p: Vec3) -> Vec3 {
    panda_to_bevy() * p
}

/// Spawns the root every Panda3D-framed entity hangs under.
pub fn spawn_root(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            PandaRoot,
            Name::new("render"),
            Transform::from_rotation(panda_to_bevy()),
            Visibility::default(),
        ))
        .id()
}

/// What a task, a handler or an interval step gets to work with: the Bevy
/// `World` (entities, assets, resources) and, through it, the runtime
/// ([`PandaRuntime`]) and the globals ([`Global`]).
pub struct Ctx<'w> {
    world: &'w mut World,
}

impl<'w> Ctx<'w> {
    pub fn new(world: &'w mut World) -> Self {
        Self { world }
    }

    /// The world, for `NodePath` calls and everything Bevy.
    pub fn world(&mut self) -> &mut World {
        self.world
    }

    /// `taskMgr`, `messenger`, input and intervals.
    pub fn runtime(&mut self) -> Mut<'_, PandaRuntime> {
        self.world.resource_mut::<PandaRuntime>()
    }

    /// `Global`: roots, mouse, window and the shared slots.
    pub fn global(&mut self) -> Mut<'_, Global> {
        self.world.resource_mut::<Global>()
    }

    /// `Global.clock` (`globalClock`).
    pub fn clock(&mut self) -> Mut<'_, Clock> {
        self.runtime().map_unchanged(|r| r.task_mgr.clock_mut())
    }

    /// Runs `f` with a resource taken out of the world and a context for the
    /// rest of it (Bevy's `resource_scope`).
    pub fn scope<T: Resource, R>(&mut self, f: impl FnOnce(&mut Ctx, &mut T) -> R) -> R {
        self.world.resource_scope(|world, mut resource: Mut<T>| {
            let mut ctx = Ctx::new(world);
            f(&mut ctx, &mut resource)
        })
    }
}

/// The Panda3D runtime state: the task manager (with the frame clock), the
/// messenger, the input queue and the intervals.
#[derive(Resource)]
pub struct PandaRuntime {
    pub task_mgr: TaskMgr,
    pub messenger: Messenger,
    pub input: PandaInput,
    pub intervals: lerp::IntervalMgr,
}

impl Default for PandaRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl PandaRuntime {
    /// A runtime with the default tasks of `ShowBase` installed.
    pub fn new() -> Self {
        let mut runtime = Self {
            task_mgr: TaskMgr::new(),
            messenger: Messenger::new(),
            input: PandaInput::default(),
            intervals: lerp::IntervalMgr::default(),
        };
        runtime.task_mgr.add(
            "dataLoop",
            TaskOptions::sorted(SORT_DATA_LOOP),
            Box::new(|ctx, _| {
                window::data_loop(ctx);
                TaskStatus::Cont
            }),
        );
        runtime.task_mgr.add(
            "eventManager",
            TaskOptions::sorted(SORT_EVENT_MANAGER),
            Box::new(|ctx, _| {
                messenger::event_manager(ctx);
                TaskStatus::Cont
            }),
        );
        runtime.task_mgr.add(
            "ivalLoop",
            TaskOptions::sorted(SORT_IVAL_LOOP),
            Box::new(|ctx, _| {
                lerp::step(ctx);
                TaskStatus::Cont
            }),
        );
        runtime
    }
}

/// `taskMgr.step()` as a Bevy system: one frame of the Panda runtime. Registered
/// in `Update` by [`PandaRuntimePlugin`]; headless tests call it through
/// `app.update()`.
pub fn frame(world: &mut World) {
    let mut ctx = Ctx::new(world);
    task::step(&mut ctx);
    window::flush_window_requests(&mut ctx);
}

/// The headless part of the runtime: resources and the frame system. No window,
/// no rendering; works under `MinimalPlugins`.
pub struct PandaRuntimePlugin;

impl Plugin for PandaRuntimePlugin {
    fn build(&self, app: &mut App) {
        let global = Global::new(app.world_mut());
        app.insert_resource(global)
            .insert_resource(PandaRuntime::new())
            .add_systems(Update, frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_cancel_for_gltf() {
        let q = panda_to_bevy() * gltf_to_panda();
        assert!(q.abs_diff_eq(Quat::IDENTITY, 1e-6));
    }

    #[test]
    fn panda_axes_map_to_bevy_axes() {
        assert!(to_bevy(Vec3::X).abs_diff_eq(Vec3::X, 1e-6));
        assert!(to_bevy(Vec3::Y).abs_diff_eq(Vec3::NEG_Z, 1e-6));
        assert!(to_bevy(Vec3::Z).abs_diff_eq(Vec3::Y, 1e-6));
    }

    #[test]
    fn hpr_matches_panda3d() {
        // Heading 90 turns +y into -x, pitch 90 turns +y into +z, roll 90 turns +z into +x.
        let q = hpr_to_quat(90.0, 0.0, 0.0);
        assert!((q * Vec3::Y).abs_diff_eq(Vec3::NEG_X, 1e-6));
        let q = hpr_to_quat(0.0, 90.0, 0.0);
        assert!((q * Vec3::Y).abs_diff_eq(Vec3::Z, 1e-6));
        let q = hpr_to_quat(0.0, 0.0, 90.0);
        assert!((q * Vec3::Z).abs_diff_eq(Vec3::X, 1e-6));
    }
}
