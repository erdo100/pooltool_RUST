//! stub
use bevy::prelude::*;
use crate::panda::NodePath;
#[derive(Clone, Default)]
pub struct EntryOptions;
pub fn entry_cull(_w: &mut World, _n: NodePath) {}
pub fn get_bounds(_w: &mut World, _n: NodePath) -> [f32; 4] { [0.0; 4] }
