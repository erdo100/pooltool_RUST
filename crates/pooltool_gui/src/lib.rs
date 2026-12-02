//! Interactive front end of pooltool_RUST: a port of the Python package
//! `pooltool.ani` (menus, HUD, game modes, camera, playback, image export).
//!
//! The look follows the original: same models, textures, fonts, layout and
//! key bindings. See `CONTRACT.md` at the repository root and `port/gui.md`.
//!
//! # Runtime
//!
//! The crate runs on a small Panda3D that [`panda`] re-creates on top of Bevy:
//! one exclusive frame system with Panda's task order, a task manager, a
//! messenger with the key names of `ButtonThrower`, `NodePath` handles with
//! `f32` transforms and HPR angles, a clock with the frame limiter, intervals
//! and the window. [`globals`] is `ani/globals.py` (the `Global` resource),
//! [`tasks`] is `ani/tasks.py`, [`mouse`] is `ani/mouse.py`. The whole runtime
//! works without a window or a GPU, which is how the headless tests drive it.
//!
//! Add [`PooltoolGuiPlugin`] to an `App` with `DefaultPlugins` for the game
//! (window of 1400x875, input, frame limiter), or [`panda::PandaRuntimePlugin`]
//! alone for a headless test.
//!
//! # Module map
//!
//! The tree mirrors `pooltool/ani` (one Python file, one Rust file; a package
//! `__init__.py` is `mod.rs`); `port/gui.md` section 2 names the owner of every
//! file. The files below the line were written by the rendering spike and are
//! absorbed by their owners: `gltf_scene` and `mipmaps` by `panda::loader` (G03),
//! `scene` by `scene` (G11), `screenshot` by `image` (G17/G20), `spike_data` goes away.
//!
//! | module | Python original | package |
//! |---|---|---|
//! | [`action`], [`constants`], [`globals`], [`tasks`], [`mouse`] | `ani/action.py`, `constants.py`, `globals.py`, `tasks.py`, `mouse.py` | G01 |
//! | [`panda`] | none (Panda3D) | G01 (and G02, G03, G05, G10 inside it) |
//! | [`fonts`] | `ani/fonts/` | G02 |
//! | [`environment`], [`simplepbr`] | `ani/environment.py`, simplepbr | G03 |
//! | [`table_box`], [`utils`] | `ani/table_box.py`, `ani/utils.py` | G04, G05 |
//! | [`camera`] | `ani/camera/` | G06 |
//! | [`menu`] | `ani/menu/` | G07 |
//! | [`hud`] | `ani/hud.py` | G08 |
//! | [`objects`] | `objects/*/render.py` | G09, G10 |
//! | [`scene`], [`playback`], [`off_table`], [`system`] | `ani/scene.py`, `playback.py`, `off_table.py`, `system/render.py` | G11 |
//! | [`modes`], [`collision`] | `ani/modes/`, `ani/collision.py` | G12 to G15 |
//! | [`animate`], [`interact`] | `ani/animate.py`, `interact.py` | G16 |
//! | [`image`] | `ani/image/` | G17, G20 |
//! | [`carom`] | none (deviation D1) | G18 |
//! | [`settings`], [`assets`] | (spike) the graphics settings and the asset folder, until the core crate's | - |
//! | [`gltf_scene`], [`mipmaps`], [`screenshot`], [`spike_data`] | (spike) | - |

// Python names are kept exactly (fields such as `R`, `M`, `V0`, functions with
// many positional arguments, index loops that mirror numpy code). The lints
// below would push the code away from the original; CONTRACT.md section 2.9
// lists them and nobody adds others without a contract change.
#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::needless_range_loop)]
#![allow(clippy::upper_case_acronyms)]
#![allow(clippy::excessive_precision)]
#![allow(clippy::neg_multiply)]
#![allow(clippy::type_complexity)]
#![allow(clippy::module_inception)]

use bevy::prelude::*;

// G01
pub mod action;
pub mod constants;
pub mod globals;
pub mod mouse;
pub mod panda;
pub mod tasks;

// Other packages (stubs and the spike's files).
pub mod animate;
pub mod camera;
pub mod carom;
pub mod collision;
pub mod environment;
pub mod fonts;
pub mod hud;
pub mod image;
pub mod interact;
pub mod menu;
pub mod modes;
pub mod objects;
pub mod off_table;
pub mod parity;
pub mod playback;
pub mod scene;
pub mod simplepbr;
pub mod system;
pub mod table_box;
pub mod utils;

// The spike.
pub mod assets;
pub mod gltf_scene;
pub mod mipmaps;
pub mod screenshot;
pub mod settings;
pub mod spike_data;

/// The Panda runtime with the window and the input of a real program: the
/// headless [`panda::PandaRuntimePlugin`] plus [`panda::window::PandaWindowPlugin`]
/// (Bevy's input and window messages become Panda events). Needs `DefaultPlugins`
/// whose primary window is [`panda::window::primary_window`].
pub struct PooltoolGuiPlugin;

impl Plugin for PooltoolGuiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((panda::PandaRuntimePlugin, panda::window::PandaWindowPlugin));
    }
}
