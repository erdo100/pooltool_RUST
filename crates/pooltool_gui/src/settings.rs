//! Port of `pooltool/config/__init__.py`: the graphics and window settings that
//! decide what the scene looks like.
//!
//! Only the fields the renderer reads are here, with the upstream defaults. The
//! settings file itself belongs to the core crate and is wired in later.

/// `SystemConfig`: window-related settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemConfig {
    pub show_frame_rate: bool,
    pub window_width: u32,
    pub sync_video: bool,
    /// Hard-coded in pooltool: the window is kept at this aspect ratio.
    pub aspect_ratio: f32,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            show_frame_rate: true,
            window_width: 1400,
            sync_video: false,
            aspect_ratio: 1.6,
        }
    }
}

impl SystemConfig {
    /// `SystemConfig.window_height`: `int(window_width / aspect_ratio)`.
    pub fn window_height(&self) -> u32 {
        (self.window_width as f32 / self.aspect_ratio) as u32
    }
}

/// `GraphicsConfig`: what is rendered and how.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphicsConfig {
    pub room: bool,
    pub floor: bool,
    pub table: bool,
    pub shadows: bool,
    pub shader: bool,
    pub lights: bool,
    pub max_lights: u32,
    pub physical_based_rendering: bool,
    pub debug: bool,
    pub fps: u32,
    pub fps_inactive: u32,
    pub hud: bool,
}

impl Default for GraphicsConfig {
    fn default() -> Self {
        Self {
            room: true,
            floor: true,
            table: true,
            shadows: false,
            shader: true,
            lights: true,
            max_lights: 13,
            physical_based_rendering: false,
            debug: false,
            fps: 45,
            fps_inactive: 5,
            hud: true,
        }
    }
}

/// The settings the renderer reads, as one bevy resource.
#[derive(Debug, Clone, Default, PartialEq, bevy::prelude::Resource)]
pub struct Settings {
    pub graphics: GraphicsConfig,
    pub system: SystemConfig,
}
