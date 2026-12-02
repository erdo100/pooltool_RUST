//! Interactive front end of pooltool_RUST: a port of the Python package
//! `pooltool.ani` (menus, HUD, game modes, camera, playback, image export).
//!
//! The look follows the original: same models, textures, fonts, layout and
//! key bindings. See `CONTRACT.md` at the repository root.
//!
//! # Module map
//!
//! | module | Python original |
//! |---|---|
//! | [`settings`] | `pooltool/config/__init__.py` (graphics and window settings) |
//! | [`constants`] | `pooltool/ani/constants.py` |
//! | [`panda`] | Panda3D conventions (z up, HPR angles) that pooltool's scene code relies on |
//! | [`camera`] | `pooltool/ani/camera/` |
//! | [`environment`] | `pooltool/ani/environment.py` (room, floor, lights) |
//! | [`scene`] | `pooltool/ani/scene.py` and the `render.py` modules of the table, balls and cue |
//! | [`simplepbr`] | the `panda3d-simplepbr` shader pipeline that `pooltool/ani/animate.py` installs |
//! | [`gltf_scene`] | `panda3d-gltf`: loading `.glb` models and mapping their materials |
//! | [`mipmaps`] | the mip chains Panda3D builds when it uploads a texture |
//! | [`screenshot`] | `pooltool/ani/image/` (rendering a frame to a PNG) |
//!
//! Menus and the HUD (`pooltool/ani/menu`, `pooltool/ani/hud.py`) belong in a
//! `ui` module built on `bevy_ui` with pooltool's own textures and fonts; they
//! are not part of the rendering spike.

pub mod assets;
pub mod camera;
pub mod constants;
pub mod environment;
pub mod gltf_scene;
pub mod mipmaps;
pub mod panda;
pub mod scene;
pub mod screenshot;
pub mod settings;
pub mod simplepbr;
pub mod spike_data;
