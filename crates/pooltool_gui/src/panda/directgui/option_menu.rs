//! No Python original (Panda3D `direct/gui/DirectOptionMenu.py`)
//!
//! `DirectOptionMenu`: a button that shows the selected item and, when pressed,
//! pops up a menu of all items next to it. The popup is a frame in the
//! `gui-popup` bin with one button per item, and a screen-filling `cancelFrame`
//! that catches clicks outside the popup. A small marker frame to the right of
//! the button tells that it is a menu.
//!
//! **Deviation P10 (CONTRACT.md section 12, D entry "Readable menus"):** with
//! `OptionMenuOptions::readable` the menu looks and behaves like a normal
//! dropdown: a box with the value and a down arrow, a popup list directly below
//! the box (above when there is no room, scrolling when neither fits), as wide as
//! the box at least, hover highlight, the current value marked by a tint and an
//! accent bar, click to choose, click outside or Escape to close, Up/Down/Enter
//! on the keyboard and the mouse wheel for a long list. Without the option the
//! widget is the `DirectOptionMenu` of Panda3D, which the widget tests compare.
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
    /// P10: the readable look (see the module doc).
    pub readable: Option<Readable>,
    /// P10: the first item shown in the popup, the number of rows shown, the popup
    /// is open, the accent bar of the selected item, the keys are accepted.
    pub first_visible: usize,
    pub visible_rows: usize,
    pub open: bool,
    pub accent: NodePath,
    pub keys_accepted: bool,
}

/// P10: the colors of the readable dropdown.
#[derive(Debug, Clone, Copy)]
pub struct Readable {
    /// The popup border.
    pub border_color: [f32; 4],
    /// An item at rest.
    pub item_color: [f32; 4],
    /// The item with the current value.
    pub selected_color: [f32; 4],
    /// The accent bar at the left of the current value.
    pub accent_color: [f32; 4],
    /// The width of the popup border in popup units.
    pub border: f32,
}

impl Default for Readable {
    fn default() -> Self {
        Self {
            border_color: [0.18, 0.18, 0.2, 1.0],
            item_color: [0.98, 0.98, 0.98, 1.0],
            selected_color: [0.84, 0.90, 0.98, 1.0],
            accent_color: [0.12, 0.33, 0.70, 1.0],
            border: 0.04,
        }
    }
}

/// P10: the keys that work while a readable popup is open.
const KEY_UP: &str = "arrow_up";
const KEY_DOWN: &str = "arrow_down";
const KEY_ENTER: &str = "enter";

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
    /// P10: `Some` gives the readable look (see the module doc).
    pub readable: Option<Readable>,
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
            readable: None,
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
                readable: o.readable,
                first_visible: 0,
                visible_rows: 0,
                open: false,
                accent: NodePath::empty(),
                keys_accepted: false,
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
    let readable = data(world, np).readable;
    po.relief = if readable.is_some() {
        Relief::Flat
    } else {
        Relief::Raised
    };
    if let Some(r) = readable {
        po.frame_color = vec![r.border_color];
    }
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
    // The marker width and the box (the frame of the button) come first: the readable
    // popup is at least as wide as the box.
    let marker = data(world, np).popup_marker;
    let border = data(world, np).popup_marker_border;
    let init_frame = data(world, np).init_frame_size;
    let init_marker_pos = data(world, np).init_popup_marker_pos;
    let pmw = widget(world, marker).bounds[1] * marker.get_scale(world).x
        - widget(world, marker).bounds[0] * marker.get_scale(world).x
        + 2.0 * border.0;
    let mut bounds = init_frame.unwrap_or([min_x, max_x, min_z, max_z]);
    let (item_max_x, item_min_x) = (max_x, min_x);
    let max_x = if readable.is_some() {
        // P10: as wide as the box including its arrow
        item_max_x.max(item_min_x + (bounds[1] + pmw - bounds[0]))
    } else {
        item_max_x
    };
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
                let np = NodePath::from_entity(entity);
                let fc = rest_color(ctx.world(), np, i).unwrap_or_else(|| fc.clone());
                unhighlight_item(ctx.world(), np, item_np, &fc)
            }),
        );
    }
    // Set the popup menu frame size to encompass all items
    if let Some(r) = readable {
        // P10: the accent bar of the current value, above the items
        let mut ao = WidgetOptions::frame();
        ao.parent = Some(popup);
        ao.relief = Relief::Flat;
        ao.frame_color = vec![r.accent_color];
        ao.frame_size = Some([min_x, min_x + 0.16 * max_height, min_z, max_z]);
        let accent = Widget::new_frame(world, ao).0;
        data_mut(world, np).accent = accent;
        data_mut(world, np).visible_rows = buttons.len();
        layout_window(world, np);
    } else {
        Widget(popup).set_frame_size_option(
            world,
            Some([0.0, max_width, -max_height * buttons.len() as f32, 0.0]),
        );
    }
    // Determine what initial item to display and set the text accordingly
    let initial = data(world, np).initial_item.unwrap_or(0);
    set_index(world, np, initial);
    // Position the popup marker to the right of the button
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

/// P10: the color of an item at rest: the tint of the current value or the item color.
fn rest_color(world: &World, np: NodePath, index: usize) -> Option<Vec<[f32; 4]>> {
    let d = data(world, np);
    let r = d.readable?;
    Some(vec![if d.selected_index == Some(index) {
        r.selected_color
    } else {
        r.item_color
    }])
}

/// P10: shows the rows `first_visible..first_visible + visible_rows` of the readable
/// popup from its top, sizes the popup (border included) and puts the accent bar at
/// the current value.
fn layout_window(world: &mut World, np: NodePath) {
    let (r, popup, accent, buttons, first, rows, selected, min_x, max_width, max_height, max_z) = {
        let d = data(world, np);
        let Some(r) = d.readable else { return };
        (
            r,
            d.popup_menu,
            d.accent,
            d.item_buttons.clone(),
            d.first_visible,
            d.visible_rows,
            d.selected_index,
            d.min_x,
            d.max_width,
            d.max_height,
            d.max_z,
        )
    };
    for (i, b) in buttons.iter().enumerate() {
        if i >= first && i < first + rows {
            b.show(world);
            b.set_pos(
                world,
                Vec3::new(-min_x, 0.0, -max_z - (i - first) as f32 * max_height),
            );
        } else {
            b.hide(world);
        }
    }
    Widget(popup).set_frame_size_option(
        world,
        Some([
            -r.border,
            max_width + r.border,
            -max_height * rows as f32 - r.border,
            r.border,
        ]),
    );
    match selected {
        Some(s) if s >= first && s < first + rows && !accent.is_empty() => {
            accent.show(world);
            accent.set_pos(
                world,
                Vec3::new(-min_x, 0.0, -max_z - (s - first) as f32 * max_height),
            );
        }
        _ => {
            if !accent.is_empty() {
                accent.hide(world);
            }
        }
    }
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
    if data(world, np).readable.is_some() {
        show_readable_popup(world, np);
        return;
    }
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
    if data(world, np).readable.is_some() {
        data_mut(world, np).open = false;
        ignore_keys(world, np);
    }
}

/// P10: whether the readable popup of the menu is open.
pub fn is_popup_open(world: &World, np: NodePath) -> bool {
    data(world, np).open
}

/// P10: `showPopupMenu()` of the readable menu: directly below the box, aligned to
/// its left edge; above when there is no room below; with as many rows as fit when
/// neither side has room for all.
fn show_readable_popup(world: &mut World, np: NodePath) {
    let (popup, cancel, selected, n, h, r) = {
        let d = data(world, np);
        (
            d.popup_menu,
            d.cancel_frame,
            d.selected_index.unwrap_or(0),
            d.items.len(),
            d.max_height,
            d.readable.expect("readable"),
        )
    };
    let render2d = world.resource::<crate::globals::Global>().render2d;
    let b = Widget(np).get_bounds(world, 0);
    // the box in the screen frame of render2d: z of its lower and upper edge
    let zb = render2d
        .get_relative_point(world, np, Vec3::new(0.0, 0.0, b[2]))
        .z;
    let zt = render2d
        .get_relative_point(world, np, Vec3::new(0.0, 0.0, b[3]))
        .z;
    let k = ((zt - zb) / (b[3] - b[2])).abs().max(f32::EPSILON);
    const MARGIN: f32 = 0.03;
    let space_below = zb - (-1.0 + MARGIN);
    let space_above = (1.0 - MARGIN) - zt;
    let full = (n as f32 * h + 2.0 * r.border) * k;
    let below = full <= space_below || (full > space_above && space_below >= space_above);
    let space = if below { space_below } else { space_above };
    let rows = (((space / k - 2.0 * r.border) / h).floor().max(1.0) as usize).min(n);
    {
        let d = data_mut(world, np);
        d.visible_rows = rows;
        d.first_visible = if selected < rows {
            0
        } else {
            (selected + 1 - rows).min(n - rows)
        };
        d.highlighted_index = None;
        d.open = true;
    }
    layout_window(world, np);
    popup.set_scale(world, Vec3::ONE);
    let fb = Widget(popup).get_bounds(world, 0);
    popup.set_x(world, b[0] - fb[0]);
    if below {
        popup.set_z(world, b[2] - fb[3]);
    } else {
        popup.set_z(world, b[3] - fb[2]);
    }
    // restore the colors: the items rest, the current value is tinted
    let items = data(world, np).item_buttons.clone();
    for (i, it) in items.iter().enumerate() {
        if let Some(c) = rest_color(world, np, i) {
            Widget(*it).set_frame_color(world, &c);
        }
    }
    cancel.show(world);
    set_to_world_identity(world, cancel, render2d);
    accept_keys(world, np);
}

/// P10: Up, Down and Enter while the readable popup is open.
fn accept_keys(world: &mut World, np: NodePath) {
    if data(world, np).keys_accepted {
        return;
    }
    data_mut(world, np).keys_accepted = true;
    let entity = np.entity().expect("menu");
    for key in [KEY_UP, KEY_DOWN, KEY_ENTER] {
        let handler: crate::panda::messenger::Handler = Box::new(move |ctx, _| {
            let np = NodePath::from_entity(entity);
            if !ctx.world().entities().contains(entity) || !data(ctx.world(), np).open {
                return;
            }
            match key {
                KEY_UP => move_highlight(ctx.world(), np, -1),
                KEY_DOWN => move_highlight(ctx.world(), np, 1),
                _ => select_by_key(ctx, np),
            }
        });
        world
            .resource_mut::<crate::panda::PandaRuntime>()
            .messenger
            .accept(key, handler);
    }
}

fn ignore_keys(world: &mut World, np: NodePath) {
    if !data(world, np).keys_accepted {
        return;
    }
    data_mut(world, np).keys_accepted = false;
    let m = &mut world.resource_mut::<crate::panda::PandaRuntime>().messenger;
    for key in [KEY_UP, KEY_DOWN, KEY_ENTER] {
        m.ignore(key);
    }
}

/// P10: moves the highlight of the open readable popup by `delta` items (the first
/// press without highlight starts at the current value), scrolling the window.
pub fn move_highlight(world: &mut World, np: NodePath, delta: i32) {
    let (n, current, selected, first, rows) = {
        let d = data(world, np);
        (
            d.items.len() as i32,
            d.highlighted_index,
            d.selected_index.unwrap_or(0),
            d.first_visible,
            d.visible_rows,
        )
    };
    if n == 0 {
        return;
    }
    let target = match current {
        Some(c) => (c as i32 + delta).clamp(0, n - 1) as usize,
        None => selected,
    };
    if let Some(c) = current {
        let it = data(world, np).item_buttons[c];
        let fc = rest_color(world, np, c).unwrap_or_default();
        unhighlight_item(world, np, it, &fc);
    }
    if target < first {
        data_mut(world, np).first_visible = target;
    } else if target >= first + rows {
        data_mut(world, np).first_visible = target + 1 - rows;
    }
    layout_window(world, np);
    let it = data(world, np).item_buttons[target];
    highlight_item(world, np, it, target);
}

/// P10: Enter or Space: chooses the highlighted item of the open popup.
fn select_by_key(ctx: &mut Ctx, np: NodePath) {
    let h = data(ctx.world(), np).highlighted_index;
    match h {
        Some(i) => {
            set_item(ctx, np, i, true);
            hide_popup_menu(ctx.world(), np);
        }
        None => hide_popup_menu(ctx.world(), np),
    }
}

/// P10: the wheel over the open readable popup: scrolls the rows by `delta`.
pub fn scroll_popup(world: &mut World, np: NodePath, delta: i32) {
    let (n, rows, first) = {
        let d = data(world, np);
        (d.items.len(), d.visible_rows, d.first_visible)
    };
    let max_first = n.saturating_sub(rows) as i32;
    data_mut(world, np).first_visible = (first as i32 + delta).clamp(0, max_first) as usize;
    layout_window(world, np);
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
