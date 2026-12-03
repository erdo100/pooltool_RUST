//! No Python original (Panda3D `direct/gui/DirectOptionMenu.py`)
//!
//! `DirectOptionMenu`: a button that shows the selected item and, when pressed,
//! pops up a menu of all items next to it. The popup is a frame in the
//! `gui-popup` bin with one button per item, and a screen-filling `cancelFrame`
//! that catches clicks outside the popup. A small marker frame to the right of
//! the button tells that it is a menu.
//!
//! The constructor order matters for the numbers: the popup items are measured,
//! then the button's frame is derived from them (or taken from `frameSize`).

use bevy::prelude::*;

use super::button::{command_func as button_command, set_command_buttons};
use super::item::{self, PgKind};
use super::widget::{Command, Extra, GuiImage, Relief, Widget, WidgetClass, WidgetOptions, widget};
use crate::panda::messenger::EventParam;
use crate::panda::{Ctx, NodePath};

/// `DGG.WITHIN` and friends: the event prefixes of a `PGButton`.
pub const B1PRESS: &str = "press-mouse1-";
pub const B1RELEASE: &str = "release-mouse1-";
pub const WITHIN: &str = "within-";
pub const WITHOUT: &str = "without-";
pub const ENTER: &str = "enter-";
pub const EXIT: &str = "exit-";

/// The class data of a `DirectOptionMenu`.
#[derive(Clone)]
pub struct OptionMenuData {
    pub items: Vec<String>,
    pub item_buttons: Vec<NodePath>,
    pub popup_marker: NodePath,
    pub popup_menu: NodePath,
    pub cancel_frame: NodePath,
    pub selected_index: Option<usize>,
    pub highlighted_index: Option<usize>,
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
    pub max_width: f32,
    pub max_height: f32,
    pub init_frame_size: Option<[f32; 4]>,
    pub init_popup_marker_pos: Option<Vec3>,
    pub initial_item: Option<usize>,
    pub highlight_color: [f32; 4],
    pub highlight_scale: (f32, f32),
    pub popup_marker_border: (f32, f32),
    pub item_template: WidgetOptions,
    pub prev_item_text_scale: (f32, f32),
}

/// The keyword arguments of `DirectOptionMenu(...)`.
#[derive(Clone)]
pub struct OptionMenuOptions {
    pub base: WidgetOptions,
    pub items: Vec<String>,
    pub initial_item: Option<usize>,
    pub highlight_color: [f32; 4],
    pub highlight_scale: (f32, f32),
    pub popup_marker_border: (f32, f32),
    /// `popupMarker_*`: the frame options of the marker.
    pub popup_marker: WidgetOptions,
    pub popup_marker_pos: Option<Vec3>,
    /// `item_*`: the button options of the items.
    pub item: WidgetOptions,
}

impl Default for OptionMenuOptions {
    fn default() -> Self {
        let mut base = WidgetOptions::button();
        base.press_effect = false;
        base.text_options.align = Some(crate::panda::text::Alignment::Left);
        let mut marker = WidgetOptions::frame();
        marker.frame_size = Some([-0.5, 0.5, -0.2, 0.2]);
        marker.scale = Some(Vec3::splat(0.4));
        marker.relief = Relief::Raised;
        Self {
            base,
            items: Vec::new(),
            initial_item: None,
            highlight_color: [0.5, 0.5, 0.5, 1.0],
            highlight_scale: (1.0, 1.0),
            popup_marker_border: (0.1, 0.1),
            popup_marker: marker,
            popup_marker_pos: None,
            item: WidgetOptions::button(),
        }
    }
}

impl OptionMenuOptions {
    /// `popupMarker_image=...`.
    pub fn with_marker_image(mut self, image: GuiImage) -> Self {
        self.popup_marker.image = Some(vec![Some(image)]);
        self
    }
}

fn data(world: &World, np: NodePath) -> &OptionMenuData {
    match &widget(world, np).extra {
        Extra::OptionMenu(d) => d,
        _ => panic!("not a DirectOptionMenu"),
    }
}

fn data_mut(world: &mut World, np: NodePath) -> &mut OptionMenuData {
    // the borrow of the world ends with the returned reference
    let e = np.entity().expect("option menu");
    let w = world
        .get_mut::<super::widget::GuiWidget>(e)
        .expect("widget");
    let w = w.into_inner();
    match &mut w.extra {
        Extra::OptionMenu(d) => d,
        _ => panic!("not a DirectOptionMenu"),
    }
}

impl Widget {
    /// `DirectOptionMenu(**options)`.
    pub fn new_option_menu(world: &mut World, o: OptionMenuOptions) -> Widget {
        let mut base = o.base.clone();
        base.press_effect = false;
        let init_frame_size = base.frame_size;
        let w = Widget::create_base(
            world,
            WidgetClass::OptionMenu,
            PgKind::Button(Default::default()),
            base,
            Extra::OptionMenu(Box::new(OptionMenuData {
                items: o.items.clone(),
                item_buttons: Vec::new(),
                popup_marker: NodePath::empty(),
                popup_menu: NodePath::empty(),
                cancel_frame: NodePath::empty(),
                selected_index: None,
                highlighted_index: None,
                min_x: 0.0,
                max_x: 0.0,
                min_z: 0.0,
                max_z: 0.0,
                max_width: 0.0,
                max_height: 0.0,
                init_frame_size,
                init_popup_marker_pos: o.popup_marker_pos,
                initial_item: o.initial_item,
                highlight_color: o.highlight_color,
                highlight_scale: o.highlight_scale,
                popup_marker_border: o.popup_marker_border,
                item_template: o.item.clone(),
                prev_item_text_scale: (1.0, 1.0),
            })),
        );
        let np = w.0;
        set_command_buttons(world, np);
        // the marker
        let mut mo = o.popup_marker.clone();
        mo.parent = Some(np);
        let marker = Widget::new_frame(world, mo).0;
        marker_bind(world, marker, np);
        // the screen-filling frame that catches clicks outside the popup
        let mut co = WidgetOptions::frame();
        co.parent = Some(np);
        co.frame_size = Some([-1.0, 1.0, -1.0, 1.0]);
        co.relief = Relief::None;
        co.state_normal = true;
        let cancel = Widget::new_frame(world, co).0;
        cancel.set_bin(world, "gui-popup", 0);
        {
            let d = data_mut(world, np);
            d.popup_marker = marker;
            d.cancel_frame = cancel;
        }
        let entity = np.entity().expect("menu");
        Widget(cancel).bind(
            world,
            B1PRESS,
            Box::new(move |ctx, _| hide_popup_menu(ctx.world(), NodePath::from_entity(entity))),
        );
        Widget(np).bind(
            world,
            B1PRESS,
            Box::new(move |ctx, _| show_popup_menu(ctx.world(), NodePath::from_entity(entity))),
        );
        Widget(np).bind(
            world,
            B1RELEASE,
            Box::new(move |ctx, _| {
                select_highlighted_index(ctx, NodePath::from_entity(entity));
            }),
        );
        // the handlers: `items` first, then the rest
        set_items(world, np);
        w.apply_options(world);
        let w = w.finish(world);
        // Need to call this since the frame size was set explicitly
        w.reset_frame_size(world);
        w
    }

    /// `menu.get()`: the selected item.
    pub fn get_selected(&self, world: &World) -> Option<String> {
        let d = data(world, self.0);
        d.selected_index.and_then(|i| d.items.get(i).cloned())
    }

    /// `menu.set(index, fCommand=0)` for an index.
    pub fn set_selected(&self, world: &mut World, index: usize) {
        set_index(world, self.0, index);
    }

    /// `menu.showPopupMenu()`.
    pub fn show_popup_menu(&self, world: &mut World) {
        show_popup_menu(world, self.0);
    }

    /// `menu.hidePopupMenu()`.
    pub fn hide_popup_menu(&self, world: &mut World) {
        hide_popup_menu(world, self.0);
    }

    /// `menu._highlightItem(item, index)`.
    pub fn highlight_item(&self, world: &mut World, index: usize) {
        let item = data(world, self.0).item_buttons[index];
        highlight_item(world, self.0, item, index);
    }

    /// `menu.component('popupMenu')`.
    pub fn popup_menu(&self, world: &World) -> NodePath {
        data(world, self.0).popup_menu
    }

    /// `menu.component('item<i>')`.
    pub fn item_button(&self, world: &World, index: usize) -> NodePath {
        data(world, self.0).item_buttons[index]
    }
}

fn marker_bind(world: &mut World, marker: NodePath, menu: NodePath) {
    let entity = menu.entity().expect("menu");
    Widget(marker).bind(
        world,
        B1PRESS,
        Box::new(move |ctx, _| show_popup_menu(ctx.world(), NodePath::from_entity(entity))),
    );
    Widget(marker).bind(
        world,
        B1RELEASE,
        Box::new(move |ctx, _| select_highlighted_index(ctx, NodePath::from_entity(entity))),
    );
}

/// `setItems()`: creates the popup and positions the marker.
fn set_items(world: &mut World, np: NodePath) {
    let old = data(world, np).popup_menu;
    if !old.is_empty() {
        super::widget::destroy_widget(world, old);
    }
    let mut po = WidgetOptions::frame();
    po.parent = Some(np);
    po.relief = Relief::Raised;
    let popup = Widget::new_frame(world, po).0;
    popup.set_bin(world, "gui-popup", 0);
    {
        let d = data_mut(world, np);
        d.popup_menu = popup;
        d.highlighted_index = None;
        d.item_buttons.clear();
    }
    let items = data(world, np).items.clone();
    if items.is_empty() {
        return;
    }
    let template = data(world, np).item_template.clone();
    let entity = np.entity().expect("menu");
    let (mut min_x, mut max_x, mut min_z, mut max_z) =
        (None::<f32>, None::<f32>, None::<f32>, None::<f32>);
    let mut buttons = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let mut bo = template.clone();
        bo.parent = Some(popup);
        bo.text = Some(vec![Some(item.clone())]);
        bo.text_options.align = Some(crate::panda::text::Alignment::Left);
        let cmd: Command = std::sync::Arc::new(move |ctx: &mut Ctx, _: &[EventParam]| {
            set_item(ctx, NodePath::from_entity(entity), i, true);
        });
        bo.command = Some(cmd);
        let c = Widget::new_button(world, bo);
        let b = c.get_bounds(world, 0);
        min_x = Some(min_x.map_or(b[0], |m| m.min(b[0])));
        max_x = Some(max_x.map_or(b[1], |m| m.max(b[1])));
        min_z = Some(min_z.map_or(b[2], |m| m.min(b[2])));
        max_z = Some(max_z.map_or(b[3], |m| m.max(b[3])));
        buttons.push(c.0);
    }
    let (min_x, max_x, min_z, max_z) = (
        min_x.expect("items"),
        max_x.expect("items"),
        min_z.expect("items"),
        max_z.expect("items"),
    );
    let max_width = max_x - min_x;
    let max_height = max_z - min_z;
    {
        let d = data_mut(world, np);
        d.min_x = min_x;
        d.max_x = max_x;
        d.min_z = min_z;
        d.max_z = max_z;
        d.max_width = max_width;
        d.max_height = max_height;
        d.item_buttons = buttons.clone();
    }
    let (hl_color, hl_scale) = {
        let d = data(world, np);
        (d.highlight_color, d.highlight_scale)
    };
    for (i, item_np) in buttons.iter().enumerate() {
        let item_w = Widget(*item_np);
        // So the entire extent of the item's slot on the popup is reactive to the mouse
        item_w.set_frame_size_option(world, Some([min_x, max_x, min_z, max_z]));
        item_np.set_pos(
            world,
            Vec3::new(-min_x, 0.0, -max_z - i as f32 * max_height),
        );
        item_w.bind(
            world,
            B1RELEASE,
            Box::new(move |ctx, _| hide_popup_menu(ctx.world(), NodePath::from_entity(entity))),
        );
        let item_np = *item_np;
        item_w.bind(
            world,
            WITHIN,
            Box::new(move |ctx, _| {
                highlight_item(ctx.world(), NodePath::from_entity(entity), item_np, i)
            }),
        );
        let fc = widget(world, item_np).opts.frame_color.clone();
        item_w.bind(
            world,
            WITHOUT,
            Box::new(move |ctx, _| {
                unhighlight_item(ctx.world(), NodePath::from_entity(entity), item_np, &fc)
            }),
        );
    }
    let _ = (hl_color, hl_scale);
    // Set the popup menu frame size to encompass all items
    Widget(popup).set_frame_size_option(
        world,
        Some([0.0, max_width, -max_height * buttons.len() as f32, 0.0]),
    );
    // Determine what initial item to display and set the text accordingly
    let initial = data(world, np).initial_item.unwrap_or(0);
    set_index(world, np, initial);
    // Position the popup marker to the right of the button
    let marker = data(world, np).popup_marker;
    let border = data(world, np).popup_marker_border;
    let init_frame = data(world, np).init_frame_size;
    let init_marker_pos = data(world, np).init_popup_marker_pos;
    let pmw = widget(world, marker).bounds[1] * marker.get_scale(world).x
        - widget(world, marker).bounds[0] * marker.get_scale(world).x
        + 2.0 * border.0;
    let mut bounds = init_frame.unwrap_or([min_x, max_x, min_z, max_z]);
    let pm_pos = match init_marker_pos {
        Some(p) => p,
        None => Vec3::new(
            bounds[1] + pmw / 2.0,
            0.0,
            bounds[2] + (bounds[3] - bounds[2]) / 2.0,
        ),
    };
    marker.set_pos(world, pm_pos);
    // Adjust the popup menu button to fit all items (or use the user specified frame size)
    bounds[1] += pmw;
    Widget(np).set_frame_size_option(world, Some(bounds));
    // Set the initial state
    hide_popup_menu(world, np);
}

/// `set(index, fCommand=0)`: records the item and shows its text.
fn set_index(world: &mut World, np: NodePath, index: usize) {
    let item = {
        let d = data(world, np);
        match d.items.get(index) {
            Some(i) => i.clone(),
            None => return,
        }
    };
    data_mut(world, np).selected_index = Some(index);
    Widget(np).set_text_str(world, &item);
}

/// `set(index)` with the command: `command(item, *extraArgs)`.
pub fn set_item(ctx: &mut Ctx, np: NodePath, index: usize, f_command: bool) {
    let (item, command, args) = {
        let world = ctx.world();
        if !world.entities().contains(np.entity().expect("menu")) {
            return;
        }
        set_index(world, np, index);
        let item = data(world, np).items.get(index).cloned();
        let w = widget(world, np);
        (item, w.opts.command.clone(), w.opts.extra_args.clone())
    };
    if f_command && let (Some(item), Some(c)) = (item, command) {
        let mut params = vec![EventParam::Str(item)];
        params.extend(args);
        c(ctx, &params);
    }
}

/// `commandFunc`: the click on the button itself does nothing (the command runs
/// when an item is selected).
pub fn command_func(_ctx: &mut Ctx, _np: NodePath) {
    let _ = button_command;
}

/// `showPopupMenu()`: the popup next to the button, the selected item over it.
pub fn show_popup_menu(world: &mut World, np: NodePath) {
    let (popup, cancel, selected, min_z, max_height) = {
        let d = data(world, np);
        assert!(
            !d.items.is_empty(),
            "Cannot show an empty popup menu! You must add items!"
        );
        (
            d.popup_menu,
            d.cancel_frame,
            d.selected_index.unwrap_or(0),
            d.min_z,
            d.max_height,
        )
    };
    popup.show(world);
    // Make sure it is at the right scale (setScale(self, 1): the popup is a child of the button)
    popup.set_scale(world, Vec3::ONE);
    let b = Widget(np).get_bounds(world, 0);
    let fb = Widget(popup).get_bounds(world, 0);
    // Position the menu at the midpoint of the button
    let x_pos = (b[1] - b[0]) / 2.0 - fb[0];
    popup.set_x(world, x_pos);
    // Try to set the height to line up the selected item with the button
    popup.set_z(world, min_z + (selected as f32 + 1.0) * max_height);
    // Make sure the whole popup menu is visible
    let render2d = world.resource::<crate::globals::Global>().render2d;
    let pos = popup.get_pos_of(world, render2d);
    let scale = popup.get_scale_of(world, render2d);
    let max_x = pos.x + fb[1] * scale.x;
    if max_x > 1.0 {
        // Need to move the menu to the left
        set_pos_component_rel(world, popup, render2d, 0, pos.x + (1.0 - max_x));
    }
    let min_z2 = pos.z + fb[2] * scale.z;
    let max_z2 = pos.z + fb[3] * scale.z;
    if min_z2 < -1.0 {
        // The menu is too low, move it up
        set_pos_component_rel(world, popup, render2d, 2, pos.z + (-1.0 - min_z2));
    } else if max_z2 > 1.0 {
        // The menu is too high, move it down
        set_pos_component_rel(world, popup, render2d, 2, pos.z + (1.0 - max_z2));
    }
    // Also display the cancel frame to catch clicks outside of the popup
    cancel.show(world);
    // Position and scale the cancel frame to fill the entire window
    set_to_world_identity(world, cancel, render2d);
}

/// `setX(other, v)` and `setZ(other, v)`: sets one component of the position as
/// seen from `other`.
fn set_pos_component_rel(
    world: &mut World,
    np: NodePath,
    other: NodePath,
    axis: usize,
    value: f32,
) {
    let mut p = np.get_pos_of(world, other);
    p[axis] = value;
    let parent = np.get_parent(world);
    let local = parent
        .get_mat_of(world, other)
        .inverse()
        .transform_point3(p);
    np.set_pos(world, local);
}

/// `setPos(render2d, 0, 0, 0)` and `setScale(render2d, 1, 1, 1)`.
fn set_to_world_identity(world: &mut World, np: NodePath, other: NodePath) {
    let parent = np.get_parent(world);
    let m = parent.get_mat_of(world, other);
    let inv = m.inverse();
    let (scale, _, _) = m.to_scale_rotation_translation();
    np.set_pos(world, inv.transform_point3(Vec3::ZERO));
    np.set_scale(world, Vec3::ONE / scale);
}

/// `hidePopupMenu()`.
pub fn hide_popup_menu(world: &mut World, np: NodePath) {
    let (popup, cancel) = {
        let d = data(world, np);
        (d.popup_menu, d.cancel_frame)
    };
    popup.hide(world);
    cancel.hide(world);
}

/// `_highlightItem(item, index)`: the highlight color, the highlight scale.
pub fn highlight_item(world: &mut World, np: NodePath, item_np: NodePath, index: usize) {
    let (color, hscale, min_x, max_x, min_z, max_z) = {
        let d = data(world, np);
        (
            d.highlight_color,
            d.highlight_scale,
            d.min_x,
            d.max_x,
            d.min_z,
            d.max_z,
        )
    };
    let prev = widget(world, item_np)
        .opts
        .text_options
        .scale
        .unwrap_or((1.0, 1.0));
    data_mut(world, np).prev_item_text_scale = prev;
    let w = Widget(item_np);
    w.set_frame_color(world, &[color]);
    w.set_frame_size_option(
        world,
        Some([
            hscale.0 * min_x,
            hscale.0 * max_x,
            hscale.1 * min_z,
            hscale.1 * max_z,
        ]),
    );
    w.set_text_scale(world, hscale);
    data_mut(world, np).highlighted_index = Some(index);
}

/// `_unhighlightItem(item, frameColor)`.
pub fn unhighlight_item(
    world: &mut World,
    np: NodePath,
    item_np: NodePath,
    frame_color: &[[f32; 4]],
) {
    let (min_x, max_x, min_z, max_z, prev) = {
        let d = data(world, np);
        (d.min_x, d.max_x, d.min_z, d.max_z, d.prev_item_text_scale)
    };
    let w = Widget(item_np);
    w.set_frame_color(world, frame_color);
    w.set_frame_size_option(world, Some([min_x, max_x, min_z, max_z]));
    w.set_text_scale(world, prev);
    data_mut(world, np).highlighted_index = None;
}

/// `selectHighlightedIndex()`: selects the item under the cursor, if any.
pub fn select_highlighted_index(ctx: &mut Ctx, np: NodePath) {
    let highlighted = {
        let world = ctx.world();
        if !world.entities().contains(np.entity().expect("menu")) {
            return;
        }
        data(world, np).highlighted_index
    };
    if let Some(i) = highlighted {
        set_item(ctx, np, i, true);
        hide_popup_menu(ctx.world(), np);
    }
}

#[allow(dead_code)]
fn unused(_: item::StateDef) {}
