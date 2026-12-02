//! Port of `pooltool/ani/constants.py` (the subset the renderer needs so far).

/// `pooltool.ani.animate._init_simplepbr` leaves simplepbr's `msaa_samples` at
/// its default of 4.
pub const MSAA_SAMPLES: u32 = 4;

/// The color `Interface.__init__` passes to `setBackgroundColor`.
pub const BACKGROUND_COLOR: [f32; 3] = [0.04, 0.04, 0.04];

/// `Camera.init`: `self.lens.setNear(0.02)`.
pub const CAMERA_NEAR: f32 = 0.02;

/// Panda3D's default lens far plane, which pooltool does not change.
pub const CAMERA_FAR: f32 = 100_000.0;

/// Panda3D's default camera lens has a vertical field of view of 30 degrees
/// (the horizontal one follows from the window's aspect ratio).
pub const CAMERA_VFOV_DEGREES: f32 = 30.0;

/// `pooltool.ani.constants.ball_highlight` is not needed by the spike.
///
/// Distance (meters) of the first layer of a ball's blob shadow above the
/// table, and the number of layers: see `BallRender.init_shadow`.
pub const SHADOW_LAYERS: usize = 20;
/// `BallRender.init_shadow`: layer scales run from `start` to `stop` times the
/// ball radius.
pub const SHADOW_SCALE_START: f32 = 0.4;
pub const SHADOW_SCALE_STOP: f32 = 0.9;
