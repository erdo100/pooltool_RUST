//! Port of pooltool/ani/image/interface.py
//!
//! Offscreen image export: [`image_stack`] renders a simulated shot frame by
//! frame (through the [`FrameStepper`] of `animate.rs`) into an image stack,
//! [`save_images`] hands the stack to an [`Exporter`] (every storage method of
//! `image/io.rs` is one).
//!
//! # From Python to Rust
//!
//! | Python | Rust |
//! |---|---|
//! | `Interface(windowType="offscreen")` (Panda's `GraphicsBuffer`) | [`build_offscreen_app`]: a Bevy `App` without a window; the cameras render into an `Image` |
//! | `get_graphics_texture()` | [`get_graphics_texture`]: a new render target of the window's size, the cameras render into it |
//! | `RTMCopyRam` (the texture is copied to RAM every frame) | a `Screenshot` of the target, read back by [`grab`] |
//! | `image_array_from_texture(tex, gray)` | [`image_array_from_texture`] (the pixels of a read back frame) |
//! | `Exporter` (a `Protocol` with `save`) | [`Exporter`] |
//! | `image_stack`, `save_images` | the functions of the same names; the app is an argument |
//! | `DEFAULT_CAMERA` | [`default_camera`] |
//!
//! # What differs from Python
//!
//! * **Rendering is asynchronous.** Panda copies the buffer to RAM within the
//!   frame. Bevy hands a screenshot over a frame or two later, and compiles
//!   pipelines on background threads, so a first frame can come out without
//!   the meshes whose pipeline is not ready. [`settle`] therefore renders the
//!   scene until it stops changing before the first frame is taken, and
//!   [`grab`] keeps updating (the playback does not move, it is only moved by
//!   [`FrameIterator::next_frame`]) until the frame has arrived.
//! * **The stack has three components.** `FBF_FBP` asks for RGB without alpha,
//!   and that is what the stack holds, `(N, height, width, 3)`, rows from the
//!   top, or `(N, height, width)` with `gray`. (Panda on Windows gives the
//!   buffer an alpha channel anyway, the texture then has four components and
//!   the flip `array[::-1, :, ::-1]` turns BGRA into ARGB; the oracle's
//!   reference data is reduced to RGB, see `oracle/gen_g20.py`.)
//! * **The pixels are Bevy's**, not Panda's: shading, anti-aliasing and the
//!   tone mapping differ in the last digits (CONTRACT.md 10), so the tests
//!   compare the frames with a tolerance.

use std::fmt;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::{ExitCondition, WindowPlugin};
use bevy::winit::WinitPlugin;
use pooltool::error::Error;
use pooltool::system::System;

use super::io::{ImageIoError, ImageStorageMethod};
use super::utils::{ImageArray, rgb2gray};
use crate::animate::{ConfigResource, FrameIterator, FrameStepper, ShowBaseConfig};
use crate::camera::{Camera, CameraState, camera_states};
use crate::hud::Hud;
use crate::objects::datatypes::Render;
use crate::panda::gui2d::{Gui2dCamera, Gui2dPlugin};
use crate::panda::loader::PandaModel;
use crate::panda::{Ctx, PandaRuntimePlugin};
use crate::scene::SceneController;
use crate::screenshot::{render_target, target_image};
use crate::simplepbr::{SimplePbrPlugin, SimplePbrSettings};

/// The default `size` of `image_stack`.
pub const DEFAULT_SIZE: (u32, u32) = (230, 144);

/// The default `fps` of `image_stack`.
pub const DEFAULT_FPS: f64 = 30.0;

/// `DEFAULT_CAMERA = camera_states["7_foot_offcenter"]`.
pub fn default_camera() -> CameraState {
    named_camera("7_foot_offcenter")
        .expect("the camera state 7_foot_offcenter is part of the assets")
}

/// A stored camera state by name (`camera_states[name]`).
pub fn named_camera(name: &str) -> Option<CameraState> {
    camera_states().get(name).cloned()
}

/// What can go wrong while rendering or saving the stack.
#[derive(Debug)]
pub enum InterfaceError {
    /// The core (the scene, the camera, the HUD) raised.
    Core(Error),
    /// The image arrays or the exporter failed.
    Image(ImageIoError),
    /// The renderer did not hand a frame over (no GPU, or the app has no render
    /// target). Python has no counterpart; a hang is turned into this.
    Render(String),
}

impl fmt::Display for InterfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InterfaceError::Core(e) => write!(f, "{e}"),
            InterfaceError::Image(e) => write!(f, "{e}"),
            InterfaceError::Render(m) => write!(f, "RuntimeError: {m}"),
        }
    }
}

impl std::error::Error for InterfaceError {}

impl From<Error> for InterfaceError {
    fn from(e: Error) -> Self {
        InterfaceError::Core(e)
    }
}

impl From<ImageIoError> for InterfaceError {
    fn from(e: ImageIoError) -> Self {
        InterfaceError::Image(e)
    }
}

/// `class Exporter(Protocol)`: anything with `save(data)`. Every
/// [`ImageStorageMethod`] is one.
pub trait Exporter {
    fn save(&mut self, data: &ImageArray) -> Result<(), ImageIoError>;
}

impl<T: ImageStorageMethod> Exporter for T {
    fn save(&mut self, data: &ImageArray) -> Result<(), ImageIoError> {
        ImageStorageMethod::save(self, data)
    }
}

// ---------------------------------------------------------------------------
// the offscreen app
// ---------------------------------------------------------------------------

/// The render target of the cameras (`get_graphics_texture`'s texture).
#[derive(Resource, Default, Debug)]
pub struct GraphicsTexture {
    pub image: Option<Handle<Image>>,
}

/// A frame that a screenshot handed over: width, height and RGBA bytes, top row
/// first.
pub type Frame = (u32, u32, Vec<u8>);

#[derive(Resource, Default, Debug)]
struct CapturedFrame(Option<Frame>);

/// The app of `Interface(DEFAULT_FBF_CONFIG)`: Bevy without a window (no
/// display is needed; the wgpu device is the one of the machine). Make a
/// [`FrameStepper`] (or an [`Interface`](crate::animate::Interface)) on it with
/// `Ctx::new(app.world_mut())`.
pub fn build_offscreen_app(config: ShowBaseConfig) -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: crate::assets::asset_dir().to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(ImagePlugin::default())
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>(),
    );
    app.add_plugins((PandaRuntimePlugin, Gui2dPlugin, SimplePbrPlugin))
        .insert_resource(SimplePbrSettings::default())
        .insert_resource(ConfigResource(config))
        .init_resource::<GraphicsTexture>()
        .init_resource::<CapturedFrame>();
    // The plugins finish (the render device), then the startup systems run (the
    // 2D camera).
    app.finish();
    app.cleanup();
    app.update();
    app
}

/// `get_graphics_texture()`: "Clear all existing image textures, then return a
/// new one". The new target has the size of the window (the buffer, which
/// [`resize_offscreen_window`](crate::animate::resize_offscreen_window) sized);
/// the 3D camera and the 2D camera render into it from now on.
pub fn get_graphics_texture(ctx: &mut Ctx) -> Handle<Image> {
    let (width, height) = ctx.global().win.size();

    // `clearRenderTextures()`
    let old = ctx
        .world()
        .get_resource_mut::<GraphicsTexture>()
        .and_then(|mut texture| texture.image.take());
    if let Some(old) = old {
        ctx.world().resource_mut::<Assets<Image>>().remove(&old);
    }

    let handle = target_image(
        &mut ctx.world().resource_mut::<Assets<Image>>(),
        width,
        height,
    );
    // `addRenderTexture(tex, RTMCopyRam, RTPColor)`
    ctx.world().insert_resource(GraphicsTexture {
        image: Some(handle.clone()),
    });

    let world = ctx.world();
    let mut cameras: Vec<Entity> = world
        .query_filtered::<Entity, With<Gui2dCamera>>()
        .iter(world)
        .collect();
    let lens = ctx
        .global()
        .get::<Camera>()
        .and_then(|camera| camera.lens.entity());
    cameras.extend(lens);
    for entity in cameras {
        ctx.world()
            .entity_mut(entity)
            .insert(render_target(&handle));
    }
    handle
}

// ---------------------------------------------------------------------------
// reading frames back
// ---------------------------------------------------------------------------

/// The pixels of a captured image as RGBA, top row first.
fn frame_of(image: &Image) -> Option<Frame> {
    let (width, height) = (image.width(), image.height());
    let data = image.data.as_ref()?;
    let bgra = match image.texture_descriptor.format {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => false,
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => true,
        _ => return None,
    };
    let count = (width * height) as usize;
    if data.len() < count * 4 {
        return None;
    }
    let mut rgba = Vec::with_capacity(count * 4);
    for px in data.as_chunks::<4>().0.iter().take(count) {
        if bgra {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        } else {
            rgba.extend_from_slice(px);
        }
    }
    Some((width, height, rgba))
}

fn on_captured(captured: On<ScreenshotCaptured>, mut slot: ResMut<CapturedFrame>) {
    slot.0 = frame_of(&captured.image);
}

/// Asks the renderer for the frame that the next update renders; [`grab`]
/// collects it.
fn request_frame(world: &mut World, target: &Handle<Image>) {
    world.resource_mut::<CapturedFrame>().0 = None;
    world
        .spawn(Screenshot::image(target.clone()))
        .observe(on_captured);
}

/// Runs `first` (which asks for the frame and may step the scene), then
/// updates until the frame has arrived.
fn grab(app: &mut App, first: impl FnOnce(&mut App)) -> Result<Frame, InterfaceError> {
    /// The renderer takes a few frames to hand a screenshot over; a machine
    /// without a working GPU never does.
    const GIVE_UP_UPDATES: usize = 3000;

    first(app);
    for _ in 0..GIVE_UP_UPDATES {
        if let Some(frame) = app.world_mut().resource_mut::<CapturedFrame>().0.take() {
            return Ok(frame);
        }
        app.update();
    }
    Err(InterfaceError::Render(
        "the renderer did not hand over a frame".into(),
    ))
}

/// `image_array_from_texture(tex, gray)`: the frame as an array, `(height,
/// width, 3)`, or `(height, width)` if `gray`.
pub fn image_array_from_texture(frame: &Frame, gray: bool) -> Result<ImageArray, ImageIoError> {
    let (width, height, rgba) = frame;
    let mut rgb = Vec::with_capacity((*width * *height) as usize * 3);
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    let array = ImageArray::new(vec![*height as usize, *width as usize, 3], rgb)?;
    if gray { rgb2gray(&array) } else { Ok(array) }
}

/// Renders the scene until it stops changing: the models are loaded, textures
/// are uploaded, and the pipelines of Bevy (compiled on other threads) are
/// ready, which shows as the same frame three times in a row after a minimum
/// time. Panda compiles its shaders in the frame that first needs them and so
/// has no counterpart for this.
pub fn settle(app: &mut App, target: &Handle<Image>) -> Result<(), InterfaceError> {
    const MIN_GRABS: usize = 30;
    const MIN_SECONDS: f32 = 2.0;
    const MAX_GRABS: usize = 1500;

    let started = std::time::Instant::now();
    let mut previous: Option<Vec<u8>> = None;
    let mut same = 0;
    for grabs in 1..=MAX_GRABS {
        let frame = grab(app, |app| request_frame(app.world_mut(), target))?;
        let ready = {
            let world = app.world_mut();
            world.query::<&PandaModel>().iter(world).next().is_some()
        };
        if previous.as_ref() == Some(&frame.2) {
            same += 1;
        } else {
            same = 0;
        }
        previous = Some(frame.2);
        if ready
            && same >= 3
            && grabs >= MIN_GRABS
            && started.elapsed().as_secs_f32() >= MIN_SECONDS
        {
            return Ok(());
        }
    }
    Err(InterfaceError::Render("the scene did not settle".into()))
}

// ---------------------------------------------------------------------------
// image_stack, save_images
// ---------------------------------------------------------------------------

/// `image_stack(system, interface, size, fps, camera_state, gray, show_hud)`:
/// "Return the shot's rendered frames as a numpy array stack".
///
/// `app` is the offscreen app ([`build_offscreen_app`]) that `interface` was
/// made on.
///
/// Returns an array of shape `(N, y, x, 3)`, or `(N, y, x)` when `gray`, where
/// `N` is the number of frames and `x`, `y` are the frame dimensions in
/// pixels (Python's docstring says "(N, x, y)").
#[allow(clippy::too_many_arguments)]
pub fn image_stack(
    app: &mut App,
    system: &System,
    interface: &FrameStepper,
    size: (u32, u32),
    fps: f64,
    camera_state: &CameraState,
    gray: bool,
    show_hud: bool,
) -> Result<ImageArray, InterfaceError> {
    let (mut iterator, frames) = interface.iterator(app, system, size, fps)?;
    hide_cue_for_good(&mut Ctx::new(app.world_mut()));

    let tex = get_graphics_texture(&mut Ctx::new(app.world_mut()));

    {
        let mut ctx = Ctx::new(app.world_mut());
        if show_hud {
            ctx.slot_scope::<Hud, _>(|ctx, hud| -> Result<(), Error> {
                hud.init(ctx, None)?;
                // `hud.elements[HUDElement.help_text].help_hint.hide()`
                if let Some(hint) = hud
                    .elements
                    .as_ref()
                    .and_then(|elements| elements.help_text.help_hint)
                {
                    hint.hide(ctx.world());
                }
                let cue_ball = system.balls.get(&system.cue.cue_ball_id);
                hud.update_cue(ctx, &system.cue, cue_ball)
            })
            .transpose()?;
        } else {
            ctx.slot_scope::<Hud, _>(|ctx, hud| hud.destroy(ctx));
        }

        ctx.slot_scope::<Camera, _>(|ctx, cam| cam.load_state(ctx.world(), camera_state))
            .transpose()?;
    }

    settle(app, &tex)?;

    // Initialize a numpy array image stack
    let mut imgs: Vec<ImageArray> = Vec::with_capacity(frames);
    for _ in 0..frames {
        let frame = next_image(app, &mut iterator, &tex)?;
        imgs.push(image_array_from_texture(&frame, gray)?);
    }
    Ok(ImageArray::stack(imgs)?)
}

/// `build_shot_animation(animate_stroke=False)` hides the cue ("Nor the cue, so
/// the playback starts at the strike"), but Bevy keeps drawing the cylinder of
/// the cue's model: the stale `InheritedVisibility` of the glTF child under a
/// hidden `cue_stick` is not recomputed (observed with Bevy 0.20.1: the node
/// `cue_stick` is `Hidden`, its grandchild `Cylinder` stays visible). Panda
/// hides the whole subtree. The nodes below the stick are hidden one by one.
fn hide_cue_for_good(ctx: &mut Ctx) {
    let stick = ctx
        .slot_scope::<SceneController, _>(|_, scene| scene.cue().get_node("cue_stick"))
        .and_then(Result::ok);
    let Some(entity) = stick.and_then(|stick| stick.entity()) else {
        return;
    };
    let world = ctx.world();
    let mut stack = vec![entity];
    while let Some(e) = stack.pop() {
        world.entity_mut(e).insert(Visibility::Hidden);
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
}

/// `next(iterator)` and the frame it rendered.
fn next_image(
    app: &mut App,
    iterator: &mut FrameIterator,
    target: &Handle<Image>,
) -> Result<Frame, InterfaceError> {
    grab(app, |app| {
        request_frame(app.world_mut(), target);
        iterator.next_frame(app);
    })
}

/// `save_images(exporter, system, interface, size, fps, camera_state, gray,
/// show_hud)`: [`image_stack`], saved by `exporter`.
#[allow(clippy::too_many_arguments)]
pub fn save_images(
    exporter: &mut dyn Exporter,
    app: &mut App,
    system: &System,
    interface: &FrameStepper,
    size: (u32, u32),
    fps: f64,
    camera_state: &CameraState,
    gray: bool,
    show_hud: bool,
) -> Result<(), InterfaceError> {
    let stack = image_stack(
        app,
        system,
        interface,
        size,
        fps,
        camera_state,
        gray,
        show_hud,
    )?;
    exporter.save(&stack)?;
    Ok(())
}
