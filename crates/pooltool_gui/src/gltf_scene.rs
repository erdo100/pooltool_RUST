//! (spike, absorbed by [`crate::panda::loader`] and [`crate::simplepbr::update`])
//!
//! The rendering spike's glTF loader lived here. `loader.loadModel` is now
//! [`crate::panda::loader::load_model`], and the replacement of the glTF
//! materials by simplepbr materials is [`crate::simplepbr::update_materials`].
//! Only the marker of a loaded model stays reachable under the old name, for
//! the spike's screenshot code.

pub use crate::panda::loader::PandaModel;
