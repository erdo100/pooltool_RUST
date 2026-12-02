//! Port of pooltool/ani/image/__init__.py
//!
//! Image export. This module holds the file formats (package G17): [`io`] has
//! the storage methods for image stacks, [`utils`] has `ImageExt`, `gif` and
//! `rgb2gray`. [`interface`] (package G20) renders the stacks offscreen.
//!
//! The Python `__init__` re-exports the names below; the same names are
//! re-exported here. `get_graphics_texture`, `image_array_from_texture`,
//! `image_stack` and `save_images` come with `interface` (G20).

pub mod interface;
pub mod io;
pub mod utils;

pub use io::{GzipArrayImages, HDF5Images, ImageIoError, ImageStorageMethod, ImageZip, NpyImages};
pub use utils::{ImageArray, ImageExt, gif, rgb2gray};
