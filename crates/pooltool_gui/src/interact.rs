//! Port of pooltool/interact.py
//!
//! An endpoint for classes that enable interaction: [`show`] opens the
//! interactive interface for one or more shots, [`Game`] is re-exported.
//!
//! In Python `show` keeps one [`ShotViewer`] for the life of the process and
//! reuses it; every call opens the window again and returns when the user
//! presses escape. Here every call builds the Bevy `App` of the viewer, runs it
//! until escape, and returns. Bevy's window loop (winit) can be started once per
//! process, so a second call fails with an error instead of opening a window
//! (a difference of the port; see the handoff of G16).

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use pooltool::error::{Error, Result};

pub use crate::animate::Game;
use crate::animate::{DEFAULT_TITLE, ShotViewer, Shots, ShowBaseConfig, build_app, fatal};
use crate::camera::CameraState;
use crate::panda::Ctx;

/// `_shot_viewer is None` (negated): the viewer has been made.
static VIEWER_MADE: AtomicBool = AtomicBool::new(false);

/// What `show` was asked for; read once by [`start_viewer`].
#[derive(Resource)]
struct ViewerRequest {
    shots: Shots,
    title: String,
    camera_state: Option<CameraState>,
}

/// Opens the interactive interface for one or more shots, with the default title
/// (`"Press <esc> to continue program execution"`) and the saved camera state
/// `last_scene`.
///
/// `shot_or_shots` is a `&System` or a `&MultiSystem`: if a multisystem is passed,
/// the systems can be scrolled through by pressing `n` (next) and `p` (previous).
/// Press `Enter` to toggle parallel visualization mode, where all systems play
/// simultaneously with reduced opacity except the active one (not available when
/// playing the game through `run-pooltool`).
///
/// Make sure the shot is simulated, otherwise it makes for a boring
/// visualization. Press escape to exit the interface and continue.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let mut system = pooltool::System::example()?;
/// pooltool::simulate(&mut system, &Default::default())?;
/// pooltool_gui::interact::show(&system)?;
/// # Ok(())
/// # }
/// ```
pub fn show(shot_or_shots: impl Into<Shots>) -> Result<()> {
    show_with(shot_or_shots, DEFAULT_TITLE, None)
}

/// `show(shot_or_shots, title=..., camera_state=...)`: the title shown at the
/// bottom left and the initial camera state.
pub fn show_with(
    shot_or_shots: impl Into<Shots>,
    title: &str,
    camera_state: Option<CameraState>,
) -> Result<()> {
    if VIEWER_MADE.swap(true, Ordering::SeqCst) {
        return Err(Error::PoolTool(
            "show() can open the interface once per process in pooltool_RUST: the window loop \
             of Bevy cannot be started twice"
                .to_owned(),
        ));
    }

    let mut app = build_app(ShowBaseConfig::default());
    app.insert_resource(ViewerRequest {
        shots: shot_or_shots.into(),
        title: title.to_owned(),
        camera_state,
    })
    .add_systems(Startup, start_viewer);
    match app.run() {
        AppExit::Success => Ok(()),
        AppExit::Error(code) => Err(Error::PoolTool(format!(
            "the viewer ended with exit code {code}"
        ))),
    }
}

/// The startup system of the viewer: `ShotViewer()` then `show(...)`.
fn start_viewer(world: &mut World) {
    let Some(request) = world.remove_resource::<ViewerRequest>() else {
        return;
    };
    let mut ctx = Ctx::new(world);
    let result = ShotViewer::new(&mut ctx, None).and_then(|mut viewer| {
        viewer.show(
            &mut ctx,
            request.shots,
            &request.title,
            request.camera_state.as_ref(),
        )?;
        Ok(viewer)
    });
    match result {
        Ok(viewer) => {
            world.insert_resource(viewer);
        }
        Err(error) => fatal(&mut Ctx::new(world), &error),
    }
}
