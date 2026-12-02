//! Port of `pooltool/ani/image/` for the look-parity tests: render the scene
//! once at a given size, write a PNG, exit.
//!
//! The camera renders into an [`Image`] instead of a window, so no window (and
//! no display) is needed and the size is exact. The image is an
//! `Rgba8Unorm` texture with an `Rgba8UnormSrgb` view, which is what a window
//! surface looks like to the renderer, so the saved bytes are what the window
//! would show.

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::{AppExit, ScheduleRunnerPlugin};
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

use crate::gltf_scene::{ModelLoading, PandaModel};

/// Frames to wait after the last model is ready, so that textures are uploaded
/// and the pipelines are compiled.
const SETTLE_FRAMES: u32 = 60;

/// Pipelines compile on background threads and a mesh is skipped until its
/// pipeline is ready, so frames alone are not enough: also wait this long (seconds).
const SETTLE_SECONDS: f32 = 4.0;

/// Gives up after this many frames (about a minute at the headless frame rate).
const GIVE_UP_FRAMES: u32 = 20_000;

/// The render target for a screenshot of `width` x `height` pixels.
pub fn target_image(images: &mut Assets<Image>, width: u32, height: u32) -> Handle<Image> {
    images.add(Image::new_target_texture(
        width,
        height,
        TextureFormat::Rgba8Unorm,
        Some(TextureFormat::Rgba8UnormSrgb),
    ))
}

/// `RenderTarget` for a camera that renders into `image`.
pub fn render_target(image: &Handle<Image>) -> RenderTarget {
    RenderTarget::Image(image.clone().into())
}

/// Screenshot mode: wait for the scene, save `target` to `path`, exit.
pub struct ScreenshotPlugin {
    pub path: PathBuf,
    /// `Some`: the camera renders into this image and the app runs headless.
    /// `None`: capture the primary window (the app keeps winit's event loop).
    pub target: Option<Handle<Image>>,
}

#[derive(Resource)]
struct ScreenshotJob {
    path: PathBuf,
    target: Option<Handle<Image>>,
    settled: u32,
    ready_since: Option<f32>,
    elapsed: u32,
    requested: bool,
}

impl Plugin for ScreenshotPlugin {
    fn build(&self, app: &mut App) {
        if self.target.is_some() {
            app.add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
        }
        app.insert_resource(ScreenshotJob {
            path: self.path.clone(),
            target: self.target.clone(),
            settled: 0,
            ready_since: None,
            elapsed: 0,
            requested: false,
        })
        .add_systems(Update, request_screenshot);
    }
}

fn request_screenshot(
    mut commands: Commands,
    mut job: ResMut<ScreenshotJob>,
    models: Query<(), With<PandaModel>>,
    loading: Query<(), With<ModelLoading>>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    job.elapsed += 1;
    if job.elapsed > GIVE_UP_FRAMES {
        error!("the scene did not become ready; no screenshot written");
        exit.write(AppExit::error());
        return;
    }
    if job.requested || models.is_empty() || !loading.is_empty() {
        return;
    }
    job.settled += 1;
    let since = *job.ready_since.get_or_insert(time.elapsed_secs());
    if job.settled < SETTLE_FRAMES || time.elapsed_secs() - since < SETTLE_SECONDS {
        return;
    }
    job.requested = true;
    let screenshot = match &job.target {
        Some(image) => Screenshot::image(image.clone()),
        None => Screenshot::primary_window(),
    };
    commands
        .spawn(screenshot)
        .observe(save_to_disk(job.path.clone()))
        .observe(exit_when_saved);
}

fn exit_when_saved(_captured: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}
