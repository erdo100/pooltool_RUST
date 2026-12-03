//! No Python original (Panda3D `WindowProperties`, `GraphicsWindow`, window events).
//!
//! * [`WindowProperties`] and [`PandaWindow`] are `base.win`: the size, whether
//!   the window has the foreground (focus), the cursor visibility and the mouse
//!   mode. `requestProperties` changes the state at once and queues the change
//!   for the real window.
//! * [`PandaWindowPlugin`] connects Bevy's window and input messages to the
//!   runtime: keyboard, mouse buttons, wheel, cursor and focus become
//!   [`InputEvent`]s that the `dataLoop` task turns into Panda events, and queued
//!   property requests are applied to the primary window.
//! * [`snap_to_aspect`] is the arithmetic of pooltool's `window_task` (the window
//!   is held at the aspect ratio 1.6): the resize that keeps the area.
//!
//! Panda throws the event `window-event` whenever a window property changes
//! (focus, size); pooltool's `window_task` is registered for it. The window
//! opens at 1400x875 with the title `pooltool` (deviation D6: Panda's default is
//! "Panda"), without the operating system's scaling (`win-size 1400 875` is
//! pixels, so the scale factor is fixed to 1).

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::window::{
    CursorEntered, CursorGrabMode, CursorLeft, CursorMoved, CursorOptions, PresentMode,
    PrimaryWindow, WindowFocused, WindowResized, WindowResolution,
};

use super::messenger::InputEvent;
use super::{Ctx, PandaRuntime};
use crate::globals::Global;
use crate::settings::SystemConfig;

/// `WindowProperties.M_absolute` / `M_relative`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMouseMode {
    Absolute,
    Relative,
}

/// How long the window size must stay unchanged before it is held at the aspect ratio.
/// Panda3D's main loop stands still while Windows' modal sizing loop runs, so pooltool
/// snaps once when the drag ends; winit keeps delivering `WindowResized` during the drag,
/// and answering each one would fight the user's drag (CONTRACT.md section 12, D15).
pub const RESIZE_SETTLE_SECONDS: f64 = 0.25;

/// `WindowProperties`: the fields pooltool sets, each optional (a request only
/// changes what it names).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowProperties {
    pub size: Option<(u32, u32)>,
    pub cursor_hidden: Option<bool>,
    pub mouse_mode: Option<WindowMouseMode>,
    pub title: Option<String>,
}

/// `base.win` (`GraphicsWindow`): the current properties.
#[derive(Debug, Clone)]
pub struct PandaWindow {
    size: (u32, u32),
    /// `win.get_properties().foreground`.
    pub foreground: bool,
    pub cursor_hidden: bool,
    pub mouse_mode: WindowMouseMode,
    pub title: String,
    /// Requests the real window has not seen yet.
    pending: Vec<WindowProperties>,
    /// The size asked for that the system has not answered yet.
    requested_size: Option<(u32, u32)>,
    /// The size the system kept although another one was asked for (a maximized
    /// window): asking again at that size would change nothing, so
    /// [`PandaWindow::size_request_is_futile`] says so until the size moves.
    refused_at: Option<(u32, u32)>,
    /// The frame time at which the size has been left alone long enough for `window_task`
    /// to hold it at the aspect ratio (see [`RESIZE_SETTLE_SECONDS`]).
    resize_settles_at: Option<f64>,
    /// How many size requests were made (for the tests that look for a request loop).
    pub size_requests: u32,
}

impl Default for PandaWindow {
    fn default() -> Self {
        let config = SystemConfig::default();
        Self::new(config.window_width, config.window_height())
    }
}

impl PandaWindow {
    /// A window of `width` x `height` pixels that has the foreground.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            size: (width, height),
            foreground: true,
            cursor_hidden: false,
            mouse_mode: WindowMouseMode::Absolute,
            title: "pooltool".to_string(),
            pending: Vec::new(),
            requested_size: None,
            refused_at: None,
            resize_settles_at: None,
            size_requests: 0,
        }
    }

    /// `getXSize()`.
    pub fn get_x_size(&self) -> u32 {
        self.size.0
    }

    /// `getYSize()`.
    pub fn get_y_size(&self) -> u32 {
        self.size.1
    }

    /// `(getXSize(), getYSize())`.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The window reports a new size (a user resize, or the answer to a request).
    ///
    /// The system's answer is the truth: when it differs from the size asked for, the
    /// system refused (a maximized window keeps its size) and the size is remembered
    /// as refused. Python's `getXSize()` is always the real size, as it is here after
    /// this call (CONTRACT.md section 12, deviation D14).
    pub fn set_size_from_system(&mut self, width: u32, height: u32) {
        let size = (width, height);
        self.size = size;
        match self.requested_size.take() {
            Some(requested) if requested != size => self.refused_at = Some(size),
            Some(_) => self.refused_at = None,
            None if self.refused_at != Some(size) => self.refused_at = None,
            None => {}
        }
    }

    /// A `WindowResized` arrived at frame time `now`: the size is in motion until
    /// [`RESIZE_SETTLE_SECONDS`] pass without another one.
    pub fn note_resize(&mut self, now: f64) {
        self.resize_settles_at = Some(now + RESIZE_SETTLE_SECONDS);
    }

    /// Whether the size is still in motion at frame time `now` (an interactive drag).
    /// Once it has settled this clears the mark and says no, once.
    pub fn resize_in_motion(&mut self, now: f64) -> bool {
        match self.resize_settles_at {
            Some(at) if now < at => true,
            Some(_) => {
                self.resize_settles_at = None;
                false
            }
            None => false,
        }
    }

    /// The frame time at which a size in motion settles, if one is.
    pub fn resize_settles_at(&self) -> Option<f64> {
        self.resize_settles_at
    }

    /// Whether asking for another size is pointless now: the system has just refused
    /// to leave this size. Without it a maximized window is asked for a size of the
    /// aspect ratio in every frame, the system answers with the maximized size every
    /// time, and the loop never ends.
    pub fn size_request_is_futile(&self) -> bool {
        self.refused_at == Some(self.size)
    }

    /// `requestProperties(props)`: the properties take effect immediately in the
    /// state and are passed to the real window with the next flush.
    pub fn request_properties(&mut self, properties: WindowProperties) {
        if let Some(size) = properties.size {
            self.size = size;
            self.requested_size = Some(size);
            self.size_requests += 1;
        }
        if let Some(hidden) = properties.cursor_hidden {
            self.cursor_hidden = hidden;
        }
        if let Some(mode) = properties.mouse_mode {
            self.mouse_mode = mode;
        }
        if let Some(title) = &properties.title {
            self.title = title.clone();
        }
        self.pending.push(properties);
    }

    /// The requests the real window has not applied yet.
    pub fn take_pending(&mut self) -> Vec<WindowProperties> {
        std::mem::take(&mut self.pending)
    }
}

/// The resize `window_task` requests when the window is off the aspect ratio:
/// within 5 % of `aspect_ratio` nothing happens, otherwise the window gets the
/// size with the same area at exactly that ratio (`height = sqrt(area / r)`,
/// `width = height * r`, both truncated).
pub fn snap_to_aspect(width: u32, height: u32, aspect_ratio: f32) -> Option<(u32, u32)> {
    let requested_width = f64::from(width);
    let requested_height = f64::from(height);
    let aspect = f64::from(aspect_ratio);
    let diff = (requested_width / requested_height - aspect).abs();
    if diff / aspect < 0.05 {
        return None;
    }
    let requested_area = requested_width * requested_height;
    let new_height = (requested_area / aspect).powf(0.5);
    let new_width = new_height * aspect;
    Some((new_width as u32, new_height as u32))
}

/// The `dataLoop` task: raw input becomes mouse state, window state and queued
/// Panda events, in the order it happened.
pub(crate) fn data_loop(ctx: &mut Ctx) {
    let pending = std::mem::take(&mut ctx.runtime().input.pending);
    for event in pending {
        match &event {
            InputEvent::CursorMoved { x, y } => {
                let mut global = ctx.global();
                let size = global.win.size();
                if global.win.mouse_mode == WindowMouseMode::Absolute {
                    global.mouse.watcher.move_to_pixel(*x, *y, size);
                }
            }
            InputEvent::CursorEntered => {}
            InputEvent::CursorLeft => {
                let mut global = ctx.global();
                if global.win.mouse_mode == WindowMouseMode::Absolute {
                    global.mouse.watcher.has_mouse = false;
                }
            }
            InputEvent::MouseMotion { dx, dy } => {
                let mut global = ctx.global();
                let size = global.win.size();
                if global.win.mouse_mode == WindowMouseMode::Relative {
                    global.mouse.watcher.has_mouse = true;
                    global.mouse.watcher.move_by_pixels(*dx, *dy, size);
                }
            }
            InputEvent::Focus(focused) => {
                ctx.global().win.foreground = *focused;
                ctx.runtime().input.throw_event("window-event", Vec::new());
            }
            InputEvent::Resized { width, height } => {
                let now = ctx.runtime().task_mgr.clock().frame_time();
                ctx.global().win.note_resize(now);
                ctx.global().win.set_size_from_system(*width, *height);
                crate::globals::update_aspect2d(ctx);
                ctx.runtime().input.throw_event("window-event", Vec::new());
            }
            _ => ctx.runtime().input.convert_event(&event),
        }
    }
    flush_window_requests(ctx);
    // A size that was in motion has settled: the window task holds it at the aspect ratio.
    let now = ctx.runtime().task_mgr.clock().frame_time();
    let settled = ctx
        .global()
        .win
        .resize_settles_at()
        .is_some_and(|at| now >= at);
    if settled {
        ctx.runtime().input.throw_event("window-event", Vec::new());
    }
}

/// Hands the mouse's window requests to the window and keeps its state in step.
pub fn flush_window_requests(ctx: &mut Ctx) {
    let mut global = ctx.global();
    let global = &mut *global;
    for request in global.mouse.requests.drain(..) {
        global.win.request_properties(request);
    }
}

// ---------------------------------------------------------------------------
// Bevy side
// ---------------------------------------------------------------------------

/// Connects the primary Bevy window and Bevy's input messages to the runtime.
/// Needs `DefaultPlugins` (or at least the window and input plugins).
pub struct PandaWindowPlugin;

impl Plugin for PandaWindowPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(super::aspect_lock::AspectLockPlugin)
            .add_systems(PreUpdate, collect_input)
            .add_systems(PostUpdate, apply_window_requests);
    }
}

/// The window the plugin should open: 1400x875 pixels, title `pooltool`, scale
/// factor 1 (`win-size 1400 875`; deviation D6 for the title).
pub fn primary_window() -> Window {
    primary_window_for(&SystemConfig::default())
}

/// [`primary_window`] for given system settings: `sync_video` (default off, prc
/// `sync-video #f`) decides between vsync and no vsync.
pub fn primary_window_for(config: &SystemConfig) -> Window {
    Window {
        title: "pooltool".into(),
        resolution: WindowResolution::new(config.window_width, config.window_height())
            .with_scale_factor_override(1.0),
        present_mode: if config.sync_video {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        },
        ..default()
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_input(
    mut runtime: ResMut<PandaRuntime>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut moved: MessageReader<CursorMoved>,
    mut entered: MessageReader<CursorEntered>,
    mut left: MessageReader<CursorLeft>,
    mut motion: MessageReader<MouseMotion>,
    mut focused: MessageReader<WindowFocused>,
    mut resized: MessageReader<WindowResized>,
) {
    let input = &mut runtime.input;
    for e in keyboard.read() {
        input.push(InputEvent::Key {
            logical: e.logical_key.clone(),
            code: e.key_code,
            pressed: e.state == ButtonState::Pressed,
            repeat: e.repeat,
        });
    }
    for e in buttons.read() {
        input.push(InputEvent::MouseButton {
            button: e.button,
            pressed: e.state == ButtonState::Pressed,
        });
    }
    for e in wheel.read() {
        // One wheel event is one notch (a button press in Panda) whatever the unit.
        input.push(InputEvent::Wheel { y: e.y });
    }
    for e in moved.read() {
        input.push(InputEvent::CursorMoved {
            x: e.position.x,
            y: e.position.y,
        });
    }
    for _ in entered.read() {
        input.push(InputEvent::CursorEntered);
    }
    for _ in left.read() {
        input.push(InputEvent::CursorLeft);
    }
    for e in motion.read() {
        input.push(InputEvent::MouseMotion {
            dx: e.delta.x,
            dy: e.delta.y,
        });
    }
    for e in focused.read() {
        input.push(InputEvent::Focus(e.focused));
    }
    for e in resized.read() {
        input.push(InputEvent::Resized {
            width: e.width as u32,
            height: e.height as u32,
        });
    }
}

/// Applies the queued property requests to the primary window.
fn apply_window_requests(
    mut global: ResMut<Global>,
    mut windows: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    let requests = global.win.take_pending();
    let Ok((mut window, mut cursor)) = windows.single_mut() else {
        return;
    };
    for request in requests {
        if let Some((w, h)) = request.size {
            window.resolution.set(w as f32, h as f32);
        }
        if let Some(hidden) = request.cursor_hidden {
            cursor.visible = !hidden;
        }
        if let Some(mode) = request.mouse_mode {
            cursor.grab_mode = match mode {
                WindowMouseMode::Absolute => CursorGrabMode::None,
                WindowMouseMode::Relative => CursorGrabMode::Locked,
            };
        }
        if let Some(title) = request.title {
            window.title = title;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_within_five_percent_is_left_alone() {
        assert_eq!(snap_to_aspect(1400, 875, 1.6), None);
        assert_eq!(snap_to_aspect(1450, 875, 1.6), None);
        assert_eq!(snap_to_aspect(1000, 650, 1.6), None);
    }

    #[test]
    fn aspect_is_restored_with_the_same_area() {
        let (w, h) = snap_to_aspect(1000, 1000, 1.6).unwrap();
        assert_eq!((w, h), (1264, 790));
        let area_before = 1000.0 * 1000.0;
        let area_after = f64::from(w) * f64::from(h);
        assert!((area_after / area_before - 1.0).abs() < 0.01);
        assert!((f64::from(w) / f64::from(h) - 1.6).abs() < 0.01);
    }

    #[test]
    fn requests_change_the_state_at_once() {
        let mut win = PandaWindow::default();
        assert_eq!(win.size(), (1400, 875));
        assert!(win.foreground);
        win.request_properties(WindowProperties {
            size: Some((800, 500)),
            cursor_hidden: Some(true),
            ..WindowProperties::default()
        });
        assert_eq!(win.size(), (800, 500));
        assert!(win.cursor_hidden);
        assert_eq!(win.mouse_mode, WindowMouseMode::Absolute);
        assert_eq!(win.take_pending().len(), 1);
        assert!(win.take_pending().is_empty());
    }
}
