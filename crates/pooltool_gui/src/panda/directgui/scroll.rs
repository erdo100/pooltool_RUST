//! stub
use bevy::prelude::*;
use crate::panda::NodePath;
#[derive(Clone, Default)]
pub struct ScrolledFrameData;
#[derive(Clone, Default)]
pub struct ScrollBarData;
pub fn slider_cull(_w: &mut World, _n: NodePath) {}
pub fn scroll_frame_cull(_w: &mut World, _n: NodePath) {}
