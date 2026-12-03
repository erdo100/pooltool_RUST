//! No Python original (Panda3D `direct/gui/DirectScrollBar.py`, `DirectScrolledFrame.py`, `PGSliderBar`, `PGScrollFrame`, `PGVirtualFrame`)
//!
//! `DirectScrollBar` (a frame with a thumb and two arrow buttons; `PGSliderBar`
//! lays them out and moves the thumb) and `DirectScrolledFrame` (a frame with a
//! clip rectangle, a virtual canvas that moves with the slider values, and two
//! scroll bars that it shows or hides as the canvas needs).
//!
//! Panda runs the layout in `cull_callback`, i.e. once per rendered frame, parents
//! before children; [`slider_cull`] and [`scroll_frame_cull`] are those callbacks
//! (called by [`super::item::sync_pg_items`]). A change made by one of them marks
//! the neighbour dirty for the *next* frame, so a layout settles over two or three
//! frames exactly as Panda's does.

use bevy::prelude::*;

use super::item::{
    self, PgKind, ScissorRect, SliderData, get_frame, item, item_mut, new_model_node, set_frame,
    throw_event,
};
use super::widget::{Command, Extra, Widget, WidgetClass, WidgetOptions, widget_mut};
use crate::panda::{NodePath, PandaRuntime};

/// `orientation` of a scroll bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
    VerticalInverted,
}

/// `scroll_initial_delay` and `scroll_continued_delay` (Panda's `config_pgui`).
pub const SCROLL_INITIAL_DELAY: f64 = 0.3;
pub const SCROLL_CONTINUED_DELAY: f64 = 0.1;

/// The class data of a `DirectScrollBar`.
#[derive(Clone)]
pub struct ScrollBarData {
    pub orientation: Orientation,
    pub last_orientation: Orientation,
    pub thumb: NodePath,
    pub inc_button: NodePath,
    pub dec_button: NodePath,
}

/// The class data of a `DirectScrolledFrame`.
#[derive(Clone)]
pub struct ScrolledFrameData {
    pub vertical_scroll: NodePath,
    pub horizontal_scroll: NodePath,
    pub canvas_size: [f32; 4],
    pub manage_scroll_bars: bool,
    pub auto_hide_scroll_bars: bool,
    pub scroll_bar_width: f32,
}

/// The keyword arguments of `DirectScrollBar(...)`.
#[derive(Clone)]
pub struct ScrollBarOptions {
    pub base: WidgetOptions,
    pub range: (f32, f32),
    pub value: f32,
    pub scroll_size: f32,
    pub page_size: f32,
    pub orientation: Orientation,
    pub manage_buttons: bool,
    pub resize_thumb: bool,
    pub command: Option<Command>,
}

impl ScrollBarOptions {
    /// The defaults of the class for an orientation.
    pub fn new(orientation: Orientation) -> Self {
        let mut base = WidgetOptions::frame();
        base.state_normal = true;
        base.frame_color = vec![[0.6, 0.6, 0.6, 1.0]];
        base.frame_size = Some(match orientation {
            Orientation::Vertical | Orientation::VerticalInverted => [-0.04, 0.04, -0.5, 0.5],
            Orientation::Horizontal => [-0.5, 0.5, -0.04, 0.04],
        });
        Self {
            base,
            range: (0.0, 1.0),
            value: 0.0,
            scroll_size: 0.01,
            page_size: 0.1,
            orientation,
            manage_buttons: true,
            resize_thumb: true,
            command: None,
        }
    }
}

/// The keyword arguments of `DirectScrolledFrame(...)`.
#[derive(Clone)]
pub struct ScrolledFrameOptions {
    pub base: WidgetOptions,
    pub canvas_size: [f32; 4],
    pub manage_scroll_bars: bool,
    pub auto_hide_scroll_bars: bool,
    pub scroll_bar_width: f32,
    /// `horizontalScroll_frameSize` and `verticalScroll_frameSize`.
    pub horizontal_scroll_frame_size: Option<[f32; 4]>,
    pub vertical_scroll_frame_size: Option<[f32; 4]>,
}

impl Default for ScrolledFrameOptions {
    fn default() -> Self {
        let mut base = WidgetOptions::frame();
        base.frame_size = Some([-0.5, 0.5, -0.5, 0.5]);
        base.border_width = (0.01, 0.01);
        Self {
            base,
            canvas_size: [-1.0, 1.0, -1.0, 1.0],
            manage_scroll_bars: true,
            auto_hide_scroll_bars: true,
            scroll_bar_width: 0.08,
            horizontal_scroll_frame_size: None,
            vertical_scroll_frame_size: None,
        }
    }
}

// ---------------------------------------------------------------------------
// access
// ---------------------------------------------------------------------------

fn slider_mut(world: &mut World, np: NodePath) -> Mut<'_, SliderData> {
    let e = np.entity().expect("a slider bar");
    Mut::map_unchanged(
        world.get_mut::<item::PgItem>(e).expect("a PGItem"),
        |it| match &mut it.kind {
            PgKind::SliderBar(s) => s.as_mut(),
            _ => panic!("not a PGSliderBar"),
        },
    )
}

fn slider(world: &World, np: NodePath) -> &SliderData {
    match &item(world, np).kind {
        PgKind::SliderBar(s) => s,
        _ => panic!("not a PGSliderBar"),
    }
}

fn scroll_mut(world: &mut World, np: NodePath) -> Mut<'_, item::ScrollData> {
    let e = np.entity().expect("a scroll frame");
    Mut::map_unchanged(
        world.get_mut::<item::PgItem>(e).expect("a PGItem"),
        |it| match &mut it.kind {
            PgKind::ScrollFrame(s) => s.as_mut(),
            _ => panic!("not a PGScrollFrame"),
        },
    )
}

fn scroll(world: &World, np: NodePath) -> &item::ScrollData {
    match &item(world, np).kind {
        PgKind::ScrollFrame(s) => s,
        _ => panic!("not a PGScrollFrame"),
    }
}

/// `set_overall_hidden(flag)`: the node and everything below it is not drawn.
pub fn set_overall_hidden(world: &mut World, np: NodePath, hidden: bool) {
    item_mut(world, np).overall_hidden = hidden;
    if hidden {
        np.hide(world);
    } else {
        np.show(world);
    }
    // the parent learns about it through `item_draw_mask_changed`
    let parent = np.get_parent(world);
    if let Some(p) = parent.entity()
        && let Some(mut it) = world.get_mut::<item::PgItem>(p)
    {
        match &mut it.kind {
            PgKind::SliderBar(s) => s.needs_recompute = true,
            PgKind::ScrollFrame(s) => {
                s.needs_remanage = true;
                s.needs_recompute_clip = true;
            }
            _ => {}
        }
    }
}

/// Sets the local position of a managed piece; the owner learns of it
/// (`item_transform_changed`).
fn set_piece_pos(world: &mut World, piece: NodePath, pos: Vec3) {
    piece.set_pos(world, pos);
    item::notify_item_frame_changed(world, piece);
}

/// `reduce_region(frame, obscurer)`: the largest part of `frame` that the
/// obscuring child item does not cover.
fn reduce_region(world: &World, this: NodePath, frame: &mut [f32; 4], obscurer: NodePath) {
    if obscurer.is_empty() || item(world, obscurer).overall_hidden {
        return;
    }
    let of = get_relative_frame(world, this, obscurer);
    let right = [frame[0].max(of[1]), frame[1], frame[2], frame[3]];
    let left = [frame[0], frame[1].min(of[0]), frame[2], frame[3]];
    let above = [frame[0], frame[1], frame[2].max(of[3]), frame[3]];
    let below = [frame[0], frame[1], frame[2], frame[3].min(of[2])];
    let area = |f: &[f32; 4]| (f[1] - f[0]) * (f[3] - f[2]);
    let mut largest = right;
    let mut largest_area = area(&largest);
    for f in [left, above, below] {
        let a = area(&f);
        if a > largest_area {
            largest = f;
            largest_area = a;
        }
    }
    *frame = largest;
}

/// `get_relative_frame(item)`: the item's frame in this item's coordinate space.
fn get_relative_frame(world: &World, this: NodePath, other: NodePath) -> [f32; 4] {
    let f = get_frame(world, other);
    let m = other.get_mat_of(world, this);
    let pts = [
        Vec3::new(f[0], 0.0, f[2]),
        Vec3::new(f[1], 0.0, f[2]),
        Vec3::new(f[0], 0.0, f[3]),
        Vec3::new(f[1], 0.0, f[3]),
    ]
    .map(|p| m.transform_point3(p));
    [
        pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
        pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max),
        pts.iter().map(|p| p.z).fold(f32::INFINITY, f32::min),
        pts.iter().map(|p| p.z).fold(f32::NEG_INFINITY, f32::max),
    ]
}

// ---------------------------------------------------------------------------
// PGSliderBar
// ---------------------------------------------------------------------------

/// `set_range(min, max)`.
pub fn slider_set_range(world: &mut World, np: NodePath, min: f32, max: f32) {
    assert!(min != max, "set_range: min_value == max_value");
    let mut s = slider_mut(world, np);
    s.min_value = min;
    s.max_value = max;
    s.needs_recompute = true;
}

/// `set_scroll_size(value)`.
pub fn slider_set_scroll_size(world: &mut World, np: NodePath, value: f32) {
    let mut s = slider_mut(world, np);
    s.scroll_value = value;
    s.needs_recompute = true;
}

/// `set_page_size(value)`.
pub fn slider_set_page_size(world: &mut World, np: NodePath, value: f32) {
    let mut s = slider_mut(world, np);
    s.page_value = value;
    s.needs_recompute = true;
}

/// `get_page_size()`.
pub fn slider_get_page_size(world: &World, np: NodePath) -> f32 {
    slider(world, np).page_value
}

/// `set_resize_thumb(flag)`.
pub fn slider_set_resize_thumb(world: &mut World, np: NodePath, flag: bool) {
    let mut s = slider_mut(world, np);
    s.resize_thumb = flag;
    s.needs_recompute = true;
}

/// `set_manage_pieces(flag)`.
pub fn slider_set_manage_pieces(world: &mut World, np: NodePath, flag: bool) {
    let mut s = slider_mut(world, np);
    s.manage_pieces = flag;
    s.needs_remanage = true;
    s.needs_recompute = true;
}

/// `set_axis(axis)`.
pub fn slider_set_axis(world: &mut World, np: NodePath, axis: Vec3) {
    let mut s = slider_mut(world, np);
    s.axis = axis;
    s.needs_remanage = true;
    s.needs_recompute = true;
}

/// `get_axis()`.
pub fn slider_get_axis(world: &World, np: NodePath) -> Vec3 {
    slider(world, np).axis
}

/// `set_value(value)`.
pub fn slider_set_value(world: &mut World, np: NodePath, value: f32) {
    let (min, max) = {
        let s = slider(world, np);
        (s.min_value, s.max_value)
    };
    slider_set_ratio(world, np, (value - min) / (max - min));
}

/// `get_value()`.
pub fn slider_get_value(world: &World, np: NodePath) -> f32 {
    let s = slider(world, np);
    s.ratio * (s.max_value - s.min_value) + s.min_value
}

/// `get_ratio()`.
pub fn slider_get_ratio(world: &World, np: NodePath) -> f32 {
    slider(world, np).ratio
}

/// `set_ratio(ratio)`: ignored while a mouse button holds the bar.
pub fn slider_set_ratio(world: &mut World, np: NodePath, ratio: f32) {
    if !slider_button_down(world, np) {
        internal_set_ratio(world, np, ratio);
    }
}

/// `is_button_down()`.
pub fn slider_button_down(world: &World, np: NodePath) -> bool {
    let s = slider(world, np);
    s.dragging || s.mouse_button_page || !s.scroll_button_held.is_empty()
}

fn internal_set_ratio(world: &mut World, np: NodePath, ratio: f32) {
    {
        let mut s = slider_mut(world, np);
        s.ratio = ratio.clamp(0.0, 1.0);
        s.needs_reposition = true;
    }
    adjust(world, np);
}

/// `adjust()`: the event, and the scroll frame that listens.
fn adjust(world: &mut World, np: NodePath) {
    let ev = item(world, np).event("adjust-");
    throw_event(world, &ev, vec![]);
    let owner = slider(world, np).owner;
    if !owner.is_empty()
        && owner
            .entity()
            .is_some_and(|e| world.get::<item::PgItem>(e).is_some())
        && let PgKind::ScrollFrame(sf) = &mut item_mut(world, owner).kind
    {
        // slider_bar_adjust: recompute_canvas() is due
        sf.canvas_computed = false;
    }
}

/// `set_thumb_button`, `set_left_button`, `set_right_button`.
pub fn slider_set_pieces(
    world: &mut World,
    np: NodePath,
    thumb: NodePath,
    left: NodePath,
    right: NodePath,
) {
    for p in [thumb, left, right] {
        item_mut(world, p).notify = np;
    }
    let mut s = slider_mut(world, np);
    s.thumb = thumb;
    s.left = left;
    s.right = right;
    s.needs_remanage = true;
    s.needs_recompute = true;
}

/// `remanage()`.
fn slider_remanage(world: &mut World, np: NodePath) {
    slider_mut(world, np).needs_remanage = false;
    let frame = get_frame(world, np);
    let axis = slider(world, np).axis;
    let (width, length) = if axis.x.abs() > (axis.y + axis.z).abs() {
        (frame[3] - frame[2], frame[1] - frame[0])
    } else {
        (frame[1] - frame[0], frame[3] - frame[2])
    };
    let center = Vec3::new(
        (frame[0] + frame[1]) / 2.0,
        0.0,
        (frame[2] + frame[3]) / 2.0,
    );
    let (thumb, left, right) = {
        let s = slider(world, np);
        (s.thumb, s.left, s.right)
    };
    if !left.is_empty() {
        set_frame(
            world,
            left,
            [-width / 2.0, width / 2.0, -width / 2.0, width / 2.0],
        );
        set_piece_pos(world, left, center + ((width - length) / 2.0) * axis);
    }
    if !right.is_empty() {
        set_frame(
            world,
            right,
            [-width / 2.0, width / 2.0, -width / 2.0, width / 2.0],
        );
        set_piece_pos(world, right, center + ((length - width) / 2.0) * axis);
    }
    if !thumb.is_empty() {
        set_frame(
            world,
            thumb,
            [-width / 2.0, width / 2.0, -width / 2.0, width / 2.0],
        );
        set_piece_pos(world, thumb, center);
    }
    slider_recompute(world, np);
}

/// `recompute()`: the size and the start of the thumb.
fn slider_recompute(world: &mut World, np: NodePath) {
    {
        let mut s = slider_mut(world, np);
        s.needs_recompute = false;
        if s.min_value != s.max_value {
            s.scroll_ratio = (s.scroll_value / (s.max_value - s.min_value)).abs();
            s.page_ratio = (s.page_value / (s.max_value - s.min_value)).abs();
        } else {
            s.scroll_ratio = 0.0;
            s.page_ratio = 0.0;
        }
    }
    if !item(world, np).has_frame {
        let mut s = slider_mut(world, np);
        s.min_x = 0.0;
        s.max_x = 0.0;
        s.thumb_width = 0.0;
        s.range_x = 0.0;
        s.thumb_start = Vec3::ZERO;
    } else {
        let mut frame = get_frame(world, np);
        let (thumb, left, right, axis, resize, page_ratio) = {
            let s = slider(world, np);
            (
                s.thumb,
                s.left,
                s.right,
                s.axis,
                s.resize_thumb,
                s.page_ratio,
            )
        };
        reduce_region(world, np, &mut frame, left);
        reduce_region(world, np, &mut frame, right);
        let x_dominant = axis.x.abs() > (axis.y + axis.z).abs();
        let (min_x, max_x) = if x_dominant {
            (frame[0], frame[1])
        } else {
            (frame[2], frame[3])
        };
        let trough = max_x - min_x;
        let mut thumb_width = 0.0;
        let mut range_x = 0.0;
        let mut thumb_start = Vec3::ZERO;
        if !thumb.is_empty() {
            let tf = get_frame(world, thumb);
            if x_dominant {
                if resize {
                    thumb_width = trough * 1.0_f32.min(page_ratio);
                    set_frame(
                        world,
                        thumb,
                        [-thumb_width / 2.0, thumb_width / 2.0, tf[2], tf[3]],
                    );
                } else {
                    thumb_width = tf[1] - tf[0];
                }
                range_x = trough - thumb_width;
                thumb_start = if axis.x >= 0.0 {
                    (min_x - tf[0]) * axis
                } else {
                    (tf[1] - max_x) * axis
                };
                thumb_start += Vec3::new(0.0, 0.0, (frame[2] + frame[3]) / 2.0);
            } else {
                if resize {
                    thumb_width = trough * 1.0_f32.min(page_ratio);
                    set_frame(
                        world,
                        thumb,
                        [tf[0], tf[1], -thumb_width / 2.0, thumb_width / 2.0],
                    );
                } else {
                    thumb_width = tf[3] - tf[2];
                }
                range_x = trough - thumb_width;
                thumb_start = if axis.y >= 0.0 && axis.z >= 0.0 {
                    (min_x - tf[2]) * axis
                } else {
                    (tf[3] - max_x) * axis
                };
                thumb_start += Vec3::new((frame[0] + frame[1]) / 2.0, 0.0, 0.0);
            }
        }
        let mut s = slider_mut(world, np);
        s.min_x = min_x;
        s.max_x = max_x;
        s.thumb_width = thumb_width;
        s.range_x = range_x;
        s.thumb_start = thumb_start;
    }
    slider_reposition(world, np);
}

/// `reposition()`: moves the thumb.
fn slider_reposition(world: &mut World, np: NodePath) {
    let (thumb, pos) = {
        let mut s = slider_mut(world, np);
        s.needs_reposition = false;
        let t = s.ratio;
        (s.thumb, (t * s.range_x) * s.axis + s.thumb_start)
    };
    if !thumb.is_empty() && thumb.get_pos(world) != pos {
        set_piece_pos(world, thumb, pos);
    }
}

fn advance_scroll(world: &mut World, np: NodePath, now: f64) {
    let (held, left, right, ratio, scroll_ratio) = {
        let s = slider(world, np);
        (
            s.scroll_button_held,
            s.left,
            s.right,
            s.ratio,
            s.scroll_ratio,
        )
    };
    if held == left && !left.is_empty() {
        internal_set_ratio(world, np, (ratio - scroll_ratio).max(0.0));
    } else if held == right && !right.is_empty() {
        internal_set_ratio(world, np, (ratio + scroll_ratio).min(1.0));
    }
    slider_mut(world, np).next_advance_time = now + SCROLL_CONTINUED_DELAY;
}

fn advance_page(world: &mut World, np: NodePath, now: f64) {
    let (mouse, thumb_start, axis, range_x, ratio, page_ratio, scroll_ratio) = {
        let s = slider(world, np);
        (
            s.mouse_pos,
            s.thumb_start,
            s.axis,
            s.range_x,
            s.ratio,
            s.page_ratio,
            s.scroll_ratio,
        )
    };
    let local = mouse_to_local(world, np, mouse) - thumb_start;
    let target = local.dot(axis) / range_x;
    let t = if target < ratio {
        (ratio - page_ratio + scroll_ratio).max(target)
    } else {
        (ratio + page_ratio - scroll_ratio).min(target)
    };
    internal_set_ratio(world, np, t);
    if t == target {
        begin_drag(world, np);
    }
    slider_mut(world, np).next_advance_time = now + SCROLL_CONTINUED_DELAY;
}

/// `mouse_to_local(point)`: from render2d coordinates to the item's frame.
pub fn mouse_to_local(world: &World, np: NodePath, mouse: Vec2) -> Vec3 {
    let render2d = world.resource::<crate::globals::Global>().render2d;
    let m = np.get_mat_of(world, render2d).inverse();
    m.transform_point3(Vec3::new(mouse.x, 0.0, mouse.y))
}

fn begin_drag(world: &mut World, np: NodePath) {
    if slider(world, np).needs_recompute {
        slider_recompute(world, np);
    }
    let (range_x, mouse, axis, ratio) = {
        let s = slider(world, np);
        (s.range_x, s.mouse_pos, s.axis, s.ratio)
    };
    if range_x != 0.0 {
        let current = mouse_to_local(world, np, mouse).dot(axis);
        let mut s = slider_mut(world, np);
        s.drag_start_x = current - ratio * range_x;
        s.dragging = true;
    }
}

fn continue_drag(world: &mut World, np: NodePath) {
    if slider(world, np).needs_recompute {
        slider_recompute(world, np);
    }
    let (range_x, mouse, axis, start) = {
        let s = slider(world, np);
        (s.range_x, s.mouse_pos, s.axis, s.drag_start_x)
    };
    if range_x != 0.0 {
        let current = mouse_to_local(world, np, mouse).dot(axis);
        internal_set_ratio(world, np, (current - start) / range_x);
    }
}

/// A press on the track (`PGSliderBar::press`).
pub fn slider_press(world: &mut World, np: NodePath, mouse: Option<Vec2>, button1: bool, now: f64) {
    if let Some(m) = mouse {
        slider_mut(world, np).mouse_pos = m;
    }
    if item(world, np).active && button1 {
        if slider(world, np).needs_recompute {
            slider_recompute(world, np);
        }
        if slider(world, np).range_x != 0.0 {
            {
                let mut s = slider_mut(world, np);
                s.mouse_button_page = true;
                s.scroll_button_held = NodePath::empty();
            }
            advance_page(world, np, now);
            slider_mut(world, np).next_advance_time = now + SCROLL_INITIAL_DELAY;
        }
    }
}

/// A release on the track or the thumb (`PGSliderBar::release`).
pub fn slider_release(world: &mut World, np: NodePath) {
    let mut s = slider_mut(world, np);
    s.mouse_button_page = false;
    s.dragging = false;
}

/// The mouse moved over the track (`PGSliderBar::move`).
pub fn slider_move(world: &mut World, np: NodePath, mouse: Vec2) {
    slider_mut(world, np).mouse_pos = mouse;
    if slider(world, np).dragging {
        continue_drag(world, np);
    }
}

/// `item_press(item, param)`: a press on the thumb or an arrow button.
pub fn slider_item_press(
    world: &mut World,
    np: NodePath,
    piece: NodePath,
    mouse: Option<Vec2>,
    now: f64,
) {
    if let Some(m) = mouse {
        slider_mut(world, np).mouse_pos = m;
    }
    let (left, right, thumb) = {
        let s = slider(world, np);
        (s.left, s.right, s.thumb)
    };
    if piece == left || piece == right {
        {
            let mut s = slider_mut(world, np);
            s.scroll_button_held = piece;
            s.mouse_button_page = false;
        }
        advance_scroll(world, np, now);
        slider_mut(world, np).next_advance_time = now + SCROLL_INITIAL_DELAY;
    } else if piece == thumb {
        slider_mut(world, np).scroll_button_held = NodePath::empty();
        begin_drag(world, np);
    }
}

/// `item_release(item, param)`.
pub fn slider_item_release(world: &mut World, np: NodePath, piece: NodePath) {
    let (held, thumb) = {
        let s = slider(world, np);
        (s.scroll_button_held, s.thumb)
    };
    if piece == held {
        slider_mut(world, np).scroll_button_held = NodePath::empty();
    } else if piece == thumb {
        let mut s = slider_mut(world, np);
        s.scroll_button_held = NodePath::empty();
        s.dragging = false;
    }
}

/// `cull_callback` of a `PGSliderBar`.
pub fn slider_cull(world: &mut World, np: NodePath) {
    let now = world
        .resource::<PandaRuntime>()
        .task_mgr
        .clock()
        .frame_time();
    let (manage, remanage) = {
        let s = slider(world, np);
        (s.manage_pieces, s.needs_remanage)
    };
    if manage && remanage {
        slider_remanage(world, np);
    }
    if slider(world, np).needs_recompute {
        slider_recompute(world, np);
    }
    {
        let s = slider(world, np);
        if !s.scroll_button_held.is_empty() && s.next_advance_time <= now {
            advance_scroll(world, np, now);
        }
    }
    {
        let s = slider(world, np);
        if s.mouse_button_page && s.next_advance_time <= now {
            advance_page(world, np, now);
        }
    }
    if slider(world, np).needs_reposition {
        slider_reposition(world, np);
    }
}

// ---------------------------------------------------------------------------
// PGScrollFrame
// ---------------------------------------------------------------------------

/// `set_virtual_frame`.
pub fn scroll_set_virtual_frame(world: &mut World, np: NodePath, frame: [f32; 4]) {
    let mut s = scroll_mut(world, np);
    s.has_virtual_frame = true;
    s.virtual_frame = frame;
    if s.auto_hide {
        s.needs_remanage = true;
    }
    s.needs_recompute_clip = true;
}

/// `get_virtual_frame()`.
pub fn scroll_get_virtual_frame(world: &World, np: NodePath) -> [f32; 4] {
    let s = scroll(world, np);
    if s.has_virtual_frame {
        s.virtual_frame
    } else {
        s.clip_frame
    }
}

/// `set_manage_pieces`.
pub fn scroll_set_manage_pieces(world: &mut World, np: NodePath, flag: bool) {
    let mut s = scroll_mut(world, np);
    s.manage_pieces = flag;
    s.needs_remanage = true;
    s.needs_recompute_clip = true;
}

/// `set_auto_hide`.
pub fn scroll_set_auto_hide(world: &mut World, np: NodePath, flag: bool) {
    scroll_mut(world, np).auto_hide = flag;
    if flag {
        scroll_set_manage_pieces(world, np, true);
        scroll_mut(world, np).needs_remanage = true;
    }
}

/// `set_clip_frame(frame)`: the scissor of the canvas parent.
fn scroll_set_clip_frame(world: &mut World, np: NodePath, frame: [f32; 4]) {
    let (changed, canvas_parent) = {
        let mut s = scroll_mut(world, np);
        let changed = !s.has_clip_frame || s.clip_frame != frame;
        if changed {
            s.has_clip_frame = true;
            s.clip_frame = frame;
        }
        (changed, s.canvas_parent)
    };
    if changed && let Some(e) = canvas_parent.entity() {
        world.entity_mut(e).insert(ScissorRect(frame));
    }
}

fn scroll_remanage(world: &mut World, np: NodePath) {
    scroll_mut(world, np).needs_remanage = false;
    let frame = get_frame(world, np);
    let state = item(world, np).state;
    let clip = item::get_frame_style(world, np, state).get_internal_frame(frame);
    let (hs, vs, auto_hide) = {
        let s = scroll(world, np);
        (s.h_slider, s.v_slider, s.auto_hide)
    };
    let mut got_h = false;
    let mut h_width = 0.0;
    if !hs.is_empty() {
        got_h = true;
        let f = get_frame(world, hs);
        h_width = f[3] - f[2];
    }
    let mut got_v = false;
    let mut v_width = 0.0;
    if !vs.is_empty() {
        got_v = true;
        let f = get_frame(world, vs);
        v_width = f[1] - f[0];
    }
    if auto_hide {
        let clip_width = clip[1] - clip[0];
        let clip_height = clip[3] - clip[2];
        let vf = scroll_get_virtual_frame(world, np);
        let virtual_width = vf[1] - vf[0];
        let virtual_height = vf[3] - vf[2];
        if virtual_width <= clip_width && virtual_height <= clip_height {
            got_h = false;
            got_v = false;
        } else {
            if virtual_width <= clip_width - v_width {
                got_h = false;
            }
            if virtual_height <= clip_height - h_width {
                got_v = false;
                if virtual_width <= clip_width {
                    got_h = false;
                }
            }
        }
        if !hs.is_empty() {
            if got_h {
                set_overall_hidden(world, hs, false);
            } else {
                set_overall_hidden(world, hs, true);
                slider_set_ratio(world, hs, 0.0);
                h_width = 0.0;
            }
        }
        if !vs.is_empty() {
            if got_v {
                set_overall_hidden(world, vs, false);
            } else {
                set_overall_hidden(world, vs, true);
                slider_set_ratio(world, vs, 0.0);
                v_width = 0.0;
            }
        }
        // Showing or hiding one of the scroll bars might have set this flag
        // again indirectly; it is cleared to avoid a feedback loop.
        scroll_mut(world, np).needs_remanage = false;
    }
    if got_h && item(world, hs).overall_hidden {
        got_h = false;
        h_width = 0.0;
    }
    if got_v && item(world, vs).overall_hidden {
        got_v = false;
        v_width = 0.0;
    }
    if got_h {
        set_frame(
            world,
            hs,
            [clip[0], clip[1] - v_width, clip[2], clip[2] + h_width],
        );
        hs.set_pos(world, Vec3::ZERO);
    }
    if got_v {
        set_frame(
            world,
            vs,
            [clip[1] - v_width, clip[1], clip[2] + h_width, clip[3]],
        );
        vs.set_pos(world, Vec3::ZERO);
    }
    scroll_recompute(world, np);
}

/// `recompute()` of the scroll frame: the clip and the canvas.
fn scroll_recompute(world: &mut World, np: NodePath) {
    scroll_recompute_clip(world, np);
    scroll_recompute_canvas(world, np);
}

fn scroll_recompute_clip(world: &mut World, np: NodePath) {
    {
        let mut s = scroll_mut(world, np);
        s.needs_recompute_clip = false;
        s.canvas_computed = false;
    }
    let frame = get_frame(world, np);
    let state = item(world, np).state;
    let mut clip = item::get_frame_style(world, np, state).get_internal_frame(frame);
    let (hs, vs, vf) = {
        let s = scroll(world, np);
        (s.h_slider, s.v_slider, s.virtual_frame)
    };
    if !hs.is_empty() {
        reduce_region(world, np, &mut clip, hs);
    }
    if !vs.is_empty() {
        reduce_region(world, np, &mut clip, vs);
    }
    scroll_set_clip_frame(world, np, clip);
    if !hs.is_empty() {
        slider_set_page_size(world, hs, (clip[1] - clip[0]) / (vf[1] - vf[0]));
    }
    if !vs.is_empty() {
        slider_set_page_size(world, vs, (clip[3] - clip[2]) / (vf[3] - vf[2]));
    }
}

fn interpolate_canvas(
    world: &World,
    clip_min: f32,
    clip_max: f32,
    canvas_min: f32,
    canvas_max: f32,
    slider_np: NodePath,
) -> f32 {
    let t = if slider_np.is_empty() {
        0.0
    } else {
        slider_get_ratio(world, slider_np)
    };
    let min = clip_min - canvas_min;
    let max = clip_max - canvas_max;
    min + t * (max - min)
}

fn scroll_recompute_canvas(world: &mut World, np: NodePath) {
    scroll_mut(world, np).canvas_computed = true;
    let (clip, vf, hs, vs, canvas) = {
        let s = scroll(world, np);
        let clip = if s.has_clip_frame {
            s.clip_frame
        } else {
            get_frame(world, np)
        };
        (clip, s.virtual_frame, s.h_slider, s.v_slider, s.canvas)
    };
    let cx = interpolate_canvas(world, clip[0], clip[1], vf[0], vf[1], hs);
    let cy = interpolate_canvas(world, clip[3], clip[2], vf[3], vf[2], vs);
    canvas.set_pos(world, Vec3::new(cx, 0.0, cy));
}

/// `cull_callback` of a `PGScrollFrame`.
pub fn scroll_frame_cull(world: &mut World, np: NodePath) {
    let (manage, remanage) = {
        let s = scroll(world, np);
        (s.manage_pieces, s.needs_remanage)
    };
    if manage && remanage {
        scroll_remanage(world, np);
    }
    if scroll(world, np).needs_recompute_clip {
        scroll_recompute_clip(world, np);
    }
    if !scroll(world, np).canvas_computed {
        scroll_recompute_canvas(world, np);
    }
}

// ---------------------------------------------------------------------------
// the widgets
// ---------------------------------------------------------------------------

fn axis_of(o: Orientation) -> Vec3 {
    match o {
        Orientation::Horizontal => Vec3::new(1.0, 0.0, 0.0),
        Orientation::Vertical => Vec3::new(0.0, 0.0, -1.0),
        Orientation::VerticalInverted => Vec3::new(0.0, 0.0, 1.0),
    }
}

impl Widget {
    /// `DirectScrollBar(**options)`.
    pub fn new_scroll_bar(world: &mut World, o: ScrollBarOptions) -> Widget {
        let data = ScrollBarData {
            orientation: o.orientation,
            last_orientation: o.orientation,
            thumb: NodePath::empty(),
            inc_button: NodePath::empty(),
            dec_button: NodePath::empty(),
        };
        let mut base = o.base.clone();
        base.command = o.command.clone();
        let border = base.border_width;
        let w = Widget::create(
            world,
            WidgetClass::ScrollBar,
            PgKind::SliderBar(Box::default()),
            base,
            Extra::ScrollBar(Box::new(data)),
        );
        let np = w.0;
        // the three buttons (components), created before the options are applied
        let mk = |world: &mut World| {
            let mut b = WidgetOptions::button();
            b.parent = Some(np);
            b.border_width = border;
            Widget::new_button(world, b).0
        };
        let thumb = mk(world);
        let inc = mk(world);
        let dec = mk(world);
        for b in [dec, inc] {
            let bw = super::widget::widget(world, b);
            if bw.opts.frame_size.is_none() && bw.bounds == [0.0; 4] {
                let f = o.base.frame_size.unwrap_or([0.0; 4]);
                let fs = if o.orientation == Orientation::Horizontal {
                    [f[0] * 0.05, f[1] * 0.05, f[2], f[3]]
                } else {
                    [f[0], f[1], f[2] * 0.05, f[3] * 0.05]
                };
                Widget(b).set_frame_size_option(world, Some(fs));
            }
        }
        if let Extra::ScrollBar(d) = &mut widget_mut(world, np).extra {
            d.thumb = thumb;
            d.inc_button = inc;
            d.dec_button = dec;
        }
        slider_set_pieces(world, np, thumb, dec, inc);
        // adjust event -> command
        let name = item(world, np).event("adjust-");
        let entity = np.entity().expect("scroll bar");
        world.resource_mut::<PandaRuntime>().messenger.accept(
            &name,
            Box::new(move |ctx, _| {
                let command = {
                    let world = ctx.world();
                    if !world.entities().contains(entity) {
                        return;
                    }
                    super::widget::widget(world, NodePath::from_entity(entity))
                        .opts
                        .command
                        .clone()
                };
                if let Some(c) = command {
                    c(ctx, &[]);
                }
            }),
        );
        // the handlers, in the order of the options
        slider_set_range(world, np, o.range.0, o.range.1);
        slider_set_value(world, np, o.value);
        slider_set_scroll_size(world, np, o.scroll_size);
        slider_set_page_size(world, np, o.page_size);
        slider_set_axis(world, np, axis_of(o.orientation));
        slider_set_manage_pieces(world, np, o.manage_buttons);
        slider_set_resize_thumb(world, np, o.resize_thumb);
        w.finish(world)
    }

    /// `scrollBar['value'] = value`.
    pub fn set_scroll_value(&self, world: &mut World, value: f32) {
        slider_set_value(world, self.0, value);
    }

    /// `scrollBar.getValue()`.
    pub fn get_scroll_value(&self, world: &World) -> f32 {
        slider_get_value(world, self.0)
    }

    /// `scrollBar['pageSize'] = value`.
    pub fn set_page_size(&self, world: &mut World, value: f32) {
        slider_set_page_size(world, self.0, value);
    }

    /// `DirectScrolledFrame(**options)`.
    pub fn new_scrolled_frame(world: &mut World, o: ScrolledFrameOptions) -> Widget {
        let mut base = o.base.clone();
        base.num_states = 1;
        let w = Widget::create(
            world,
            WidgetClass::ScrolledFrame,
            PgKind::ScrollFrame(Box::new(item::ScrollData {
                canvas_parent: NodePath::empty(),
                canvas: NodePath::empty(),
                has_clip_frame: false,
                clip_frame: [0.0; 4],
                has_virtual_frame: false,
                virtual_frame: [0.0; 4],
                manage_pieces: false,
                auto_hide: false,
                needs_remanage: false,
                needs_recompute_clip: false,
                canvas_computed: true,
                h_slider: NodePath::empty(),
                v_slider: NodePath::empty(),
            })),
            base,
            Extra::None,
        );
        let np = w.0;
        let canvas_parent = new_model_node(world, np, "canvas_parent");
        let canvas = new_model_node(world, canvas_parent, "canvas");
        {
            let mut s = scroll_mut(world, np);
            s.canvas_parent = canvas_parent;
            s.canvas = canvas;
        }
        let width = o.scroll_bar_width;
        let border = o.base.border_width;
        let mut vo = ScrollBarOptions::new(Orientation::Vertical);
        vo.base.parent = Some(np);
        vo.base.border_width = border;
        vo.base.frame_size =
            Some(
                o.vertical_scroll_frame_size
                    .unwrap_or([-width / 2.0, width / 2.0, -1.0, 1.0]),
            );
        let vertical = Widget::new_scroll_bar(world, vo);
        let mut ho = ScrollBarOptions::new(Orientation::Horizontal);
        ho.base.parent = Some(np);
        ho.base.border_width = border;
        ho.base.frame_size =
            Some(
                o.horizontal_scroll_frame_size
                    .unwrap_or([-1.0, 1.0, -width / 2.0, width / 2.0]),
            );
        let horizontal = Widget::new_scroll_bar(world, ho);
        widget_mut(world, np).extra = Extra::ScrolledFrame(Box::new(ScrolledFrameData {
            vertical_scroll: vertical.0,
            horizontal_scroll: horizontal.0,
            canvas_size: o.canvas_size,
            manage_scroll_bars: o.manage_scroll_bars,
            auto_hide_scroll_bars: o.auto_hide_scroll_bars,
            scroll_bar_width: o.scroll_bar_width,
        }));
        // setVerticalSlider / setHorizontalSlider
        for (s, is_h) in [(vertical.0, false), (horizontal.0, true)] {
            slider_mut(world, s).owner = np;
            let mut sf = scroll_mut(world, np);
            if is_h {
                sf.h_slider = s;
            } else {
                sf.v_slider = s;
            }
            sf.needs_recompute_clip = true;
        }
        // the handlers: canvasSize, manageScrollBars, autoHideScrollBars
        scroll_set_virtual_frame(world, np, o.canvas_size);
        scroll_set_manage_pieces(world, np, o.manage_scroll_bars);
        scroll_set_auto_hide(world, np, o.auto_hide_scroll_bars);
        w.finish(world)
    }

    /// `scrolledFrame.getCanvas()`.
    pub fn get_canvas(&self, world: &World) -> NodePath {
        scroll(world, self.0).canvas
    }

    /// `scrolledFrame.verticalScroll`.
    pub fn vertical_scroll(&self, world: &World) -> Widget {
        match &super::widget::widget(world, self.0).extra {
            Extra::ScrolledFrame(d) => Widget(d.vertical_scroll),
            _ => panic!("not a DirectScrolledFrame"),
        }
    }

    /// `scrolledFrame.horizontalScroll`.
    pub fn horizontal_scroll(&self, world: &World) -> Widget {
        match &super::widget::widget(world, self.0).extra {
            Extra::ScrolledFrame(d) => Widget(d.horizontal_scroll),
            _ => panic!("not a DirectScrolledFrame"),
        }
    }
}
