//! Port of pooltool/ani/utils.py (UI part)
//!
//! `CustomOnscreenText`, `TextOverlay`, `alignTo` and the anchors `LL`, `UL`, `LR`,
//! `UR`, `C`, `CL`, `CR`, `CB`, `CT`, `OO`.

use bevy::prelude::*;

use pooltool::error::{Error, Result};

use crate::fonts::load_font;
use crate::panda::NodePath;
use crate::panda::directgui::item::{self, try_item};
use crate::panda::directgui::widget::{Command, Relief, TextOptions, Widget, WidgetOptions};
use crate::panda::gui2d::{OnscreenText, OnscreenTextOptions, get_tight_bounds};
use crate::panda::text::assembler::Alignment;

/// `CustomOnscreenText(font_name=..., **kwargs)`: an `OnscreenText` whose font
/// comes from the font catalog (`load_font`), by name or the default.
///
/// # Panics
///
/// Like the Python `assert`, when `options.font` is set (use `font_name`).
pub fn custom_onscreen_text(
    world: &mut World,
    font_name: Option<&str>,
    options: OnscreenTextOptions,
) -> OnscreenText {
    assert!(
        options.font.is_none(),
        "Cannot modify 'font', use 'font_name' instead"
    );
    let font = load_font(world, font_name).unwrap_or_else(|e| panic!("{e}"));
    OnscreenText::new(
        world,
        OnscreenTextOptions {
            font: Some(font),
            ..options
        },
    )
}

/// The arguments of `TextOverlay(...)` with their defaults.
#[derive(Debug, Clone)]
pub struct TextOverlayOptions {
    pub title: String,
    pub frame_color: [f32; 4],
    pub title_pos: Vec3,
    pub text_fg: [f32; 4],
    pub text_scale: f32,
    pub font_name: String,
}

impl Default for TextOverlayOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            frame_color: [1.0, 1.0, 1.0, 1.0],
            title_pos: Vec3::new(0.0, 0.0, 0.8),
            text_fg: [0.0, 0.0, 0.0, 1.0],
            text_scale: 0.07,
            font_name: "LABTSECS".to_string(),
        }
    }
}

/// `TextOverlay`: a backdrop over the whole window (`render2d`), a title and, if
/// asked, buttons.
#[derive(Debug, Clone, Copy)]
pub struct TextOverlay {
    pub title_menu_backdrop: Widget,
    pub title_menu: Widget,
    pub title: Widget,
    text_scale: f32,
    move_: f32,
    next_x: f32,
    next_y: f32,
    num_elements: usize,
}

impl TextOverlay {
    /// `TextOverlay(title, frame_color, title_pos, text_fg, text_scale, font_name)`.
    pub fn new(world: &mut World, options: TextOverlayOptions) -> Self {
        let render2d = world.resource::<crate::globals::Global>().render2d;
        let mut bo = WidgetOptions::frame();
        bo.frame_color = vec![options.frame_color];
        bo.frame_size = Some([-1.0, 1.0, -1.0, 1.0]);
        bo.parent = Some(render2d);
        let title_menu_backdrop = Widget::new_frame(world, bo);

        let mut mo = WidgetOptions::frame();
        mo.frame_color = vec![[1.0, 1.0, 1.0, 0.0]];
        let title_menu = Widget::new_frame(world, mo);

        let font = load_font(world, Some(&options.font_name)).unwrap_or_else(|e| panic!("{e}"));
        let mut to = WidgetOptions::label().with_text(&options.title);
        to.text_options = TextOptions {
            font: Some(font),
            fg: Some(options.text_fg),
            ..Default::default()
        };
        to.scale = Some(Vec3::splat(options.text_scale * 1.5));
        to.pos = Some(options.title_pos);
        to.parent = Some(title_menu.0);
        to.relief = Relief::None;
        let title = Widget::new_label(world, to);

        let overlay = Self {
            title_menu_backdrop,
            title_menu,
            title,
            text_scale: options.text_scale,
            move_: 0.12,
            next_x: -0.5,
            next_y: 0.6,
            num_elements: 0,
        };
        overlay.hide(world);
        overlay
    }

    /// `add_button(text, command, **kwargs)`: a button at the next free place; `base`
    /// carries the keyword arguments (`WidgetOptions::button()` by default).
    pub fn add_button(
        &mut self,
        world: &mut World,
        text: &str,
        command: Option<Command>,
        base: Option<WidgetOptions>,
    ) -> Widget {
        let mut o = base.unwrap_or_else(WidgetOptions::button);
        o.text = Some(vec![Some(text.to_string())]);
        o.command = command;
        o.text_options.align = Some(Alignment::Center);
        o.parent = Some(self.title_menu.0);
        let button = Widget::new_button(world, o);
        button.set_pos(world, Vec3::new(self.next_x, 0.0, self.next_y));
        self.get_next_pos();
        button
    }

    fn get_next_pos(&mut self) {
        self.next_y -= self.move_;
        if self.next_y <= -1.0 {
            self.next_y = 0.6;
            self.next_x += 0.5;
        }
        self.num_elements += 1;
    }

    /// `hide()`.
    pub fn hide(&self, world: &mut World) {
        self.title_menu_backdrop.hide(world);
        self.title_menu.hide(world);
    }

    /// `show()`.
    pub fn show(&self, world: &mut World) {
        self.title_menu_backdrop.show(world);
        self.title_menu.show(world);
    }

    /// The text scale the overlay was built with.
    pub fn text_scale(&self) -> f32 {
        self.text_scale
    }
}

// ---------------------------------------------------------------------------
// alignTo
// ---------------------------------------------------------------------------

/// A position on a box for [`align_to`]: the indices of the frame `[left, right,
/// bottom, top]` it takes its x and z from; a negative index is the center.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    At(i32, i32),
    /// `OO`: the origin of the node.
    Origin,
}

/// `LL` (lower left).
pub const LL: Anchor = Anchor::At(0, 2);
/// `UL` (upper left).
pub const UL: Anchor = Anchor::At(0, 3);
/// `LR` (lower right).
pub const LR: Anchor = Anchor::At(1, 2);
/// `UR` (upper right).
pub const UR: Anchor = Anchor::At(1, 3);
/// `C` (center).
pub const C: Anchor = Anchor::At(-1, -1);
/// `CL` (center left).
pub const CL: Anchor = Anchor::At(0, -1);
/// `CR` (center right).
pub const CR: Anchor = Anchor::At(1, -1);
/// `CB` (center bottom).
pub const CB: Anchor = Anchor::At(-1, 2);
/// `CT` (center top).
pub const CT: Anchor = Anchor::At(-1, 3);
/// `OO` (origin).
pub const OO: Anchor = Anchor::Origin;

/// The box of a node in its own frame, `[left, right, bottom, top]`, and the
/// anchor as indices: a PGItem's frame, else the tight bounds, else the origin
/// point.
///
/// # Errors
///
/// `TypeError` as in Python, where `OO` is the int `0` and a `PGItem` indexes it.
fn node_box(world: &World, np: NodePath, pos: Anchor) -> Result<([f32; 4], (i32, i32))> {
    if try_item(world, np).is_some() {
        return match pos {
            Anchor::At(x, z) => Ok((item::get_frame(world, np), (x, z))),
            Anchor::Origin => Err(Error::Type("'int' object is not subscriptable".to_string())),
        };
    }
    let is_origin = pos == Anchor::Origin;
    let bounds = if is_origin {
        None
    } else {
        get_tight_bounds(world, np)
    };
    // `any point is OK` for the origin
    let a = match pos {
        Anchor::At(x, z) => (x, z),
        Anchor::Origin => (0, 0),
    };
    let (minb, maxb) = match bounds {
        // tight bounds are in the node's own frame (Python: parent space, brought back)
        Some((lo, hi)) => (lo, hi),
        None => {
            let p = np.get_pos(world);
            let parent = np.get_parent(world);
            let q = np.get_relative_point(world, parent, p);
            (q, q)
        }
    };
    Ok(([minb.x, maxb.x, minb.z, maxb.z], a))
}

/// `alignTo(obj, other, selfPos, otherPos=None, gap=(0, 0))`: moves `obj` so that
/// its anchor `self_pos` sits on the anchor `other_pos` of `other` (the same
/// anchor if `None`), `gap` away from it in the coordinate space of `obj`.
pub fn align_to(
    world: &mut World,
    obj: NodePath,
    other: NodePath,
    self_pos: Anchor,
    other_pos: Option<Anchor>,
    gap: (f32, f32),
) -> Result<()> {
    let other_pos = other_pos.unwrap_or(self_pos);
    let (mut w_b, mut s) = node_box(world, obj, self_pos)?;
    let (mut o_b, mut o) = node_box(world, other, other_pos)?;
    if s.0 < 0 {
        // center
        s = (0, s.1);
        w_b[0] = 0.5 * (w_b[0] + w_b[1]);
    }
    if s.1 < 0 {
        s = (s.0, 2);
        w_b[2] = 0.5 * (w_b[2] + w_b[3]);
    }
    if o.0 < 0 {
        o = (0, o.1);
        o_b[0] = 0.5 * (o_b[0] + o_b[1]);
    }
    if o.1 < 0 {
        o = (o.0, 2);
        o_b[2] = 0.5 * (o_b[2] + o_b[3]);
    }
    let mut x_sign: i32 = 1 - 2 * i32::from(s.0 == o.0);
    if (x_sign == -1 && s.0 == 1) || (x_sign == 1 && s.0 == 0) {
        x_sign *= -1;
    }
    let mut z_sign: i32 = 1 - 2 * i32::from(s.1 == o.1);
    if (z_sign == -1 && s.1 == 3) || (z_sign == 1 && s.1 == 2) {
        z_sign *= -1;
    }
    // Python evaluates this in double precision from the single precision values
    let sx = f64::from(obj.get_scale_of(world, other).x);
    let sz = f64::from(obj.get_scale_of(world, other).z);
    let x = f64::from(o_b[o.0 as usize])
        - (f64::from(w_b[s.0 as usize]) + f64::from(gap.0) * f64::from(x_sign)) * sx;
    let z = f64::from(o_b[o.1 as usize])
        - (f64::from(w_b[s.1 as usize]) + f64::from(gap.1) * f64::from(z_sign)) * sz;
    set_component_of(world, obj, other, 0, x as f32);
    set_component_of(world, obj, other, 2, z as f32);
    Ok(())
}

/// `setX(other, v)` / `setZ(other, v)`: sets one component of the position as seen
/// from `other`.
fn set_component_of(world: &mut World, np: NodePath, other: NodePath, axis: usize, value: f32) {
    let mut p = np.get_pos_of(world, other);
    p[axis] = value;
    let parent = np.get_parent(world);
    let local = parent
        .get_mat_of(world, other)
        .inverse()
        .transform_point3(p);
    np.set_pos(world, local);
}
