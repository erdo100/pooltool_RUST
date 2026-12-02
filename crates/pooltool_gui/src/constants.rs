//! Port of pooltool/ani/constants.py
//!
//! The numbers of `ani/constants.py` first (python floats are `f64`), then the
//! constants the renderer took from `animate.py`, `camera/_camera.py` and
//! `objects/ball/render.py` (they have no home of their own in Python).
//!
//! `model_dir` and `logo_dir` come from `pooltool::assets` (C01): [`model_dir`],
//! and [`logo_path`] for the entries of `logo_paths`; the logo `"smaller"` of
//! the Python dict names a file that does not exist upstream and is left out
//! (deviation D8).

pub const MENU_TEXT_SCALE: f64 = 0.07;
pub const MENU_TEXT_SCALE_SMALL: f64 = 0.04;
pub const ZOOM_SENSITIVITY: f64 = 0.3;
pub const MIN_CAMERA: f64 = 2.0;
pub const MAX_ENGLISH: f64 = 6.0 / 10.0;
pub const POWER_SENSITIVITY: f64 = 2.0;
pub const ELEVATE_SENSITIVITY: f64 = 13.0;
pub const ENGLISH_SENSITIVITY: f64 = 0.1;
pub const ROTATE_SENSITIVITY_X: f64 = 19.0;
pub const ROTATE_SENSITIVITY_Y: f64 = 5.0;
pub const ROTATE_FINE_SENSITIVITY_X: f64 = 2.0;
pub const ROTATE_FINE_SENSITIVITY_Y: f64 = 0.0;
pub const MOVE_SENSITIVITY: f64 = 0.6;
pub const STROKE_SENSITIVITY: f64 = 0.4;
/// m/s
pub const MIN_STROKE_SPEED: f64 = 0.05;
/// m/s
pub const MAX_STROKE_SPEED: f64 = 7.0;
/// Max backstroke length, as fraction of cue stick length.
pub const BACKSTROKE_FRACTION: f64 = 0.5;
/// Max masse angle.
pub const MAX_ELEVATE: f64 = 89.9;
/// Number of seconds that camera rotation is disabled when shot is being calculated.
pub const ROTATE_DOWNTIME: f64 = 0.3;

/// The `ball_highlight` dict.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallHighlight {
    pub ball_offset: f64,
    pub ball_amplitude: f64,
    pub ball_frequency: f64,
    pub ball_factor: f64,
    pub shadow_alpha_offset: f64,
    pub shadow_alpha_amplitude: f64,
    pub shadow_scale_offset: f64,
    pub shadow_scale_amplitude: f64,
}

/// `ball_highlight`.
pub const BALL_HIGHLIGHT: BallHighlight = BallHighlight {
    ball_offset: 0.12,
    ball_amplitude: 0.03,
    ball_frequency: 4.0,
    ball_factor: 1.3,
    shadow_alpha_offset: 0.27,
    shadow_alpha_amplitude: 0.07,
    shadow_scale_offset: 2.2,
    shadow_scale_amplitude: 0.4,
};

/// `logo_paths`: key and file name under `logo_dir` (`"smaller"` is left out, D8).
pub const LOGO_FILES: [(&str, &str); 4] = [
    ("default", "logo.png"),
    ("small", "logo_small.png"),
    ("pt", "logo_pt.png"),
    ("pt_smaller", "logo_pt_smaller.png"),
];

/// Looks up `logo_paths[key]`.
pub fn logo_file(key: &str) -> Option<&'static str> {
    LOGO_FILES.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

/// `logo_paths[key]`: the full path of the logo file.
pub fn logo_path(key: &str) -> Option<std::path::PathBuf> {
    logo_file(key).map(|file| pooltool::assets::logo_dir().join(file))
}

/// `model_dir`.
pub fn model_dir() -> std::path::PathBuf {
    pooltool::assets::model_dir()
}

// -- constants of the renderer that other Python modules define ---------------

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_match_constants_py() {
        assert_eq!(MENU_TEXT_SCALE, 0.07);
        assert_eq!(MAX_ENGLISH, 0.6);
        assert_eq!(BALL_HIGHLIGHT.ball_frequency, 4.0);
        assert_eq!(BALL_HIGHLIGHT.shadow_scale_offset, 2.2);
        assert_eq!(logo_file("pt_smaller"), Some("logo_pt_smaller.png"));
        assert_eq!(logo_file("smaller"), None);
        for (key, _) in LOGO_FILES {
            let path = logo_path(key).unwrap();
            assert!(path.is_file(), "{}", path.display());
        }
        assert!(model_dir().join("room").is_dir());
    }
}
