//! No Python original (Panda3D `FrameRateMeter`, `ShowBase.setFrameRateMeter`)
//!
//! The `show-frame-rate-meter` text at the top right corner of the window:
//! `"{fps:.1f} fps"`, updated every 1.5 seconds, in Panda's default font, white,
//! right aligned, on a card of `(0, 0, 0, 0.4)`.
//!
//! Panda draws the meter in its own display region with an orthographic lens over
//! x and z in [-2, 0] (so the text's origin is the upper right corner of the
//! window) and scales x by `height / width`. Here the meter is a text node under
//! `render2d`, placed at (1, 0, 1) with that scale, in the `gui-popup` bin at a
//! draw order above everything else (the display region's sort is 1000).
//!
//! The text transform is the constructor's: `scale(s) * translate(-m * s, 0, -s * h)`
//! with `s = frame-rate-meter-scale` (0.05), `m = frame-rate-meter-side-margins`
//! (0.5) and `h` the top of the first line (0.8 times the font's line height); the
//! card margins are `(m, m, 0.1, 0)`.

use bevy::prelude::*;

use super::nodepath::NodePath;
use super::text::{FontPool, TextNode};
use crate::globals::Global;

/// `frame-rate-meter-update-interval`.
pub const UPDATE_INTERVAL: f64 = 1.5;
/// `frame-rate-meter-scale`.
pub const SCALE: f32 = 0.05;
/// `frame-rate-meter-side-margins`.
pub const SIDE_MARGINS: f32 = 0.5;
/// `frame-rate-meter-layer-sort`: the display region's sort, used as the draw order here.
pub const LAYER_SORT: i32 = 1000;

/// `FrameRateMeter`: the text node and the time of its last update.
#[derive(Resource, Debug)]
pub struct FrameRateMeter {
    pub text_node: TextNode,
    /// The node the text hangs under (it carries the aspect scale).
    pub root: NodePath,
    last_update: f64,
}

/// `ShowBase.setFrameRateMeter(flag)`: creates or removes the meter.
pub fn set_frame_rate_meter(world: &mut World, flag: bool) {
    if flag {
        if !world.contains_resource::<FrameRateMeter>() {
            let meter = FrameRateMeter::new(world);
            world.insert_resource(meter);
        }
    } else if let Some(meter) = world.remove_resource::<FrameRateMeter>() {
        meter.root.remove_node(world);
    }
}

impl FrameRateMeter {
    /// `FrameRateMeter(name)` and `setup_window`: the node for the main window.
    pub fn new(world: &mut World) -> Self {
        let text_node = TextNode::new(world, "meter");
        let font = TextNode::get_default_font(world);
        let height = world.resource::<FontPool>().get(font).get_line_height() * 0.8;
        text_node.edit(world, |d| {
            d.set_font(font);
            d.set_align(super::text::Alignment::Right);
            d.set_transform(
                Mat4::from_translation(Vec3::new(-SIDE_MARGINS * SCALE, 0.0, -SCALE * height))
                    * Mat4::from_scale(Vec3::splat(SCALE)),
            );
            d.set_card_color([0.0, 0.0, 0.0, 0.4]);
            d.set_card_as_margin(SIDE_MARGINS, SIDE_MARGINS, 0.1, 0.0);
            d.set_bin("gui-popup", LAYER_SORT);
        });
        let render2d = world.resource::<Global>().render2d;
        let root = render2d.attach_new_node(world, "frame_rate_root");
        text_node.node_path().reparent_to(world, root);
        let mut meter = Self {
            text_node,
            root,
            last_update: 0.0,
        };
        meter.do_update(world);
        meter.place(world);
        meter
    }

    /// The text for a frame rate (`"%0.1f fps"`).
    pub fn text_for(value: f64) -> String {
        format!("{value:.1} fps")
    }

    /// Puts the meter at the upper right corner with the window's aspect.
    fn place(&self, world: &mut World) {
        let (w, h) = world.resource::<Global>().win.size();
        let aspect_ratio = if w != 0 && h != 0 {
            h as f32 / w as f32
        } else {
            1.0
        };
        self.root.set_pos(world, Vec3::new(1.0, 0.0, 1.0));
        self.root
            .set_scale(world, Vec3::new(aspect_ratio, 1.0, 1.0));
    }

    /// `do_update`: reads the clock's average frame rate and sets the text.
    pub fn do_update(&mut self, world: &mut World) {
        let (now, rate) = {
            let clock = &world.resource::<super::PandaRuntime>().task_mgr;
            let clock = clock.clock();
            (clock.frame_time(), clock.average_frame_rate())
        };
        self.last_update = now;
        let text = Self::text_for(rate);
        self.text_node.edit(world, |d| {
            if d.get_text() != text {
                d.set_text(&text);
            }
        });
    }
}

/// The per-frame part of the cull callback: aspect scale and the interval check.
pub fn update_frame_rate_meter(world: &mut World) {
    let Some(mut meter) = world.remove_resource::<FrameRateMeter>() else {
        return;
    };
    meter.place(world);
    let now = world
        .resource::<super::PandaRuntime>()
        .task_mgr
        .clock()
        .frame_time();
    let elapsed = now - meter.last_update;
    if !(0.0..UPDATE_INTERVAL).contains(&elapsed) {
        meter.do_update(world);
    }
    world.insert_resource(meter);
}
