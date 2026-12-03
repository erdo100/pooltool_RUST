//! No Python original (Panda3D `direct/gui/DirectEntry.py`, `PGEntry`)
//!
//! `DirectEntry`: a text field. The `PGEntry` keeps the text and the cursor and
//! reacts to typed characters and to the keys Enter, Backspace, Delete, Left,
//! Right, Home and End while it has the focus; it throws the events `accept`,
//! `acceptfailed`, `overflow`, `type`, `erase` and `cursormove`.
//!
//! The text is drawn under a `text_root` node that Panda keeps outside the scene
//! graph and renders with the item (here a child marked [`PgInternal`], which
//! dumps and bounds skip). Its style is the one of a hidden `OnscreenText` (the
//! entry's text definition): font, color, alignment and transform. In overflow
//! mode with one line the text scrolls so that the cursor stays inside the width.

use bevy::prelude::*;

use super::item::{
    self, EntryData, PgInternal, PgKind, item as item_of, item_mut, set_focus, throw_event,
};
use super::widget::{Command, Extra, Widget, WidgetClass, WidgetOptions, widget, widget_mut};
use crate::panda::gui2d::{
    ChildSort, LineSegs, OnscreenText, OnscreenTextOptions, update_draw_set,
};
use crate::panda::messenger::EventParam;
use crate::panda::text::assembler::Alignment;
use crate::panda::text::{FontPool, TextNode};
use crate::panda::{Ctx, NodePath, PandaRuntime};

/// The keyword arguments of `DirectEntry(...)`.
#[derive(Clone)]
pub struct EntryOptions {
    pub base: WidgetOptions,
    pub width: f32,
    pub num_lines: usize,
    pub focus: bool,
    pub cursor_keys: bool,
    pub obscured: bool,
    pub background_focus: bool,
    pub initial_text: String,
    pub overflow: bool,
    /// `command(text, *extraArgs)` on Enter (`base.command` is not used).
    pub command: Option<Command>,
    pub failed_command: Option<Command>,
    pub focus_in_command: Option<Command>,
    pub focus_out_command: Option<Command>,
}

impl Default for EntryOptions {
    fn default() -> Self {
        let mut base = WidgetOptions::frame();
        base.state_normal = true;
        base.num_states = 3;
        Self {
            base,
            width: 10.0,
            num_lines: 1,
            focus: false,
            cursor_keys: true,
            obscured: false,
            background_focus: false,
            initial_text: String::new(),
            overflow: false,
            command: None,
            failed_command: None,
            focus_in_command: None,
            focus_out_command: None,
        }
    }
}

/// The class data of a `DirectEntry`: its callbacks.
#[derive(Clone, Default)]
pub struct EntryCommands {
    pub command: Option<Command>,
    pub failed_command: Option<Command>,
    pub focus_in_command: Option<Command>,
    pub focus_out_command: Option<Command>,
    /// The hidden `OnscreenText` whose style the entry draws with.
    pub text_def: Option<TextNode>,
}

fn entry(world: &World, np: NodePath) -> &EntryData {
    match &item_of(world, np).kind {
        PgKind::Entry(e) => e,
        _ => panic!("not a PGEntry"),
    }
}

fn entry_mut(world: &mut World, np: NodePath) -> &mut EntryData {
    let e = np.entity().expect("an entry");
    let it = world
        .get_mut::<item::PgItem>(e)
        .expect("a PGItem")
        .into_inner();
    match &mut it.kind {
        PgKind::Entry(d) => d,
        _ => panic!("not a PGEntry"),
    }
}

fn commands(world: &World, np: NodePath) -> &EntryCommands {
    match &widget(world, np).extra {
        Extra::Entry(c) => c,
        _ => panic!("not a DirectEntry"),
    }
}

impl Widget {
    /// `DirectEntry(**options)`.
    pub fn new_entry(world: &mut World, o: EntryOptions) -> Widget {
        let mut base = o.base.clone();
        base.num_states = 3;
        let data = EntryData {
            max_width: o.width,
            num_lines: o.num_lines,
            ..Default::default()
        };
        let w = Widget::create_base(
            world,
            WidgetClass::Entry,
            PgKind::Entry(Box::new(data)),
            base,
            Extra::Entry(Box::new(EntryCommands {
                command: o.command.clone(),
                failed_command: o.failed_command.clone(),
                focus_in_command: o.focus_in_command.clone(),
                focus_out_command: o.focus_out_command.clone(),
                text_def: None,
            })),
        );
        let np = w.0;
        // PGEntry's constructor: text_root with the cursor nodes
        let text_root = np.attach_new_node(world, "text_root");
        let cursor_scale = text_root.attach_new_node(world, "cursor_scale");
        let cursor_def = cursor_scale.attach_new_node(world, "cursor_def");
        if let Some(e) = text_root.entity() {
            world.entity_mut(e).insert((PgInternal, ChildSort(1000)));
        }
        {
            let d = entry_mut(world, np);
            d.text_root = text_root;
            d.cursor_scale = cursor_scale;
            d.cursor_def = cursor_def;
        }
        // the hidden OnscreenText that holds the style of the text
        let t = &o.base.text_options;
        let font = t.font;
        let onscreen = OnscreenText::new(
            world,
            OnscreenTextOptions {
                text: String::new(),
                align: Some(Alignment::Left),
                font,
                fg: t.fg,
                shadow: t.shadow,
                scale: Some((1.0, 1.0)),
                may_change: true,
                ..Default::default()
            },
        );
        onscreen.np.detach_node(world);
        if let Extra::Entry(c) = &mut widget_mut(world, np).extra {
            c.text_def = Some(onscreen.text_node);
        }
        // the events
        bind_events(world, np);
        // the handlers: width, numLines, focus, cursorKeys, obscured, backgroundFocus, overflow
        {
            let d = entry_mut(world, np);
            d.max_width = o.width;
            d.num_lines = o.num_lines;
            d.text_stale = true;
            d.cursor_keys_active = o.cursor_keys;
            d.obscure_mode = o.obscured;
            d.background_focus = o.background_focus;
            d.overflow_mode = o.overflow;
        }
        if o.focus {
            set_focus(world, np, true);
        }
        w.apply_options(world);
        let w = w.finish(world);
        // setTextDef for every state, then setup()
        let text_def = commands(world, np).text_def;
        for i in 0..3 {
            entry_mut(world, np).text_defs[i] = text_def;
        }
        setup_minimal(world, np);
        if !o.initial_text.is_empty() {
            w.enter_text(world, &o.initial_text);
        }
        w
    }

    /// `entry.get()`: the text in the field.
    pub fn get_entry_text(&self, world: &World) -> String {
        entry(world, self.0).text.iter().collect()
    }

    /// `entry.set(text)`: changes the text, not the cursor position.
    pub fn set_entry_text(&self, world: &mut World, text: &str) {
        set_wtext(world, self.0, text.chars().collect());
    }

    /// `entry.enterText(text)`: sets the text and moves the cursor to its end.
    pub fn enter_text(&self, world: &mut World, text: &str) {
        self.set_entry_text(world, text);
        let n = entry(world, self.0).text.len();
        set_cursor_position(world, self.0, n);
    }

    /// `entry.getCursorPosition()`.
    pub fn get_cursor_position(&self, world: &World) -> usize {
        entry(world, self.0).cursor_position
    }

    /// `entry['focus'] = flag`.
    pub fn set_entry_focus(&self, world: &mut World, focus: bool) {
        set_focus(world, self.0, focus);
    }

    /// `entry['command'] = command`.
    pub fn set_entry_command(&self, world: &mut World, command: Option<Command>) {
        if let Extra::Entry(c) = &mut widget_mut(world, self.0).extra {
            c.command = command;
        }
    }

    /// `entry['focusInCommand'] = command`.
    pub fn set_focus_in_command(&self, world: &mut World, command: Option<Command>) {
        if let Extra::Entry(c) = &mut widget_mut(world, self.0).extra {
            c.focus_in_command = command;
        }
    }

    /// `entry['focusOutCommand'] = command`.
    pub fn set_focus_out_command(&self, world: &mut World, command: Option<Command>) {
        if let Extra::Entry(c) = &mut widget_mut(world, self.0).extra {
            c.focus_out_command = command;
        }
    }
}

/// `bind(ACCEPT, commandFunc)` and the focus events.
fn bind_events(world: &mut World, np: NodePath) {
    let entity = np.entity().expect("entry");
    let id = item_of(world, np).id.clone();
    let rt = &mut world.resource_mut::<PandaRuntime>().messenger;
    for (event, which) in [
        (format!("accept-enter-{id}"), 0),
        (format!("acceptfailed-enter-{id}"), 1),
        (format!("focus_in-{id}"), 2),
        (format!("focus_out-{id}"), 3),
    ] {
        rt.accept(
            &event,
            Box::new(move |ctx, _| {
                let np = NodePath::from_entity(entity);
                let (command, args) = {
                    let world = ctx.world();
                    if !world.entities().contains(entity) {
                        return;
                    }
                    let c = commands(world, np);
                    let command = match which {
                        0 => c.command.clone(),
                        1 => c.failed_command.clone(),
                        2 => c.focus_in_command.clone(),
                        _ => c.focus_out_command.clone(),
                    };
                    let args = if which < 2 {
                        vec![EventParam::Str(entry(world, np).text.iter().collect())]
                    } else {
                        Vec::new()
                    };
                    (command, args)
                };
                if let Some(c) = command {
                    c(ctx, &args);
                }
            }),
        );
    }
}

/// `setup_minimal(width, num_lines)`: empty text, the cursor graphic.
fn setup_minimal(world: &mut World, np: NodePath) {
    {
        let d = entry_mut(world, np);
        d.text.clear();
        d.cursor_position = 0;
        d.max_chars = 0;
        d.text_stale = true;
        d.accept_enabled = true;
    }
    update_text(world, np);
    let (line_height, color) = text_def_style(world, np);
    // a default cursor: a vertical bar
    let cursor_def = entry(world, np).cursor_def;
    for c in cursor_def.get_children(world) {
        c.remove_node(world);
    }
    let mut ls = LineSegs::new("");
    ls.set_color(color);
    ls.move_to(0.0, 0.0, -0.15 * line_height);
    ls.draw_to(0.0, 0.0, 0.70 * line_height);
    let lines = ls.create(world);
    lines.reparent_to(world, cursor_def);
}

/// The line height and the color of the text definition of the current state.
fn text_def_style(world: &mut World, np: NodePath) -> (f32, [f32; 4]) {
    let def = commands(world, np).text_def.expect("text def");
    let (font, scale, color) = def.read(world, |d| {
        (
            d.get_font(),
            d.props.glyph_scale * d.props.text_scale,
            d.get_text_color(),
        )
    });
    let font = match font {
        Some(f) => f,
        None => TextNode::get_default_font(world),
    };
    let lh = world.resource::<FontPool>().get(font).get_line_height() * scale;
    (lh, color)
}

/// `DirectEntry.getBounds(state)`: the box of the text field.
pub fn get_bounds(world: &mut World, np: NodePath) -> [f32; 4] {
    let def = commands(world, np).text_def.expect("text def");
    let (mat, align) = def.read(world, |d| (d.get_transform(), d.props.align));
    let (line_height, _) = text_def_style(world, np);
    let (num_lines, width) = {
        let d = entry(world, np);
        (d.num_lines, d.max_width)
    };
    let (left, right) = match align {
        Alignment::Center | Alignment::BoxedCenter => (-width / 2.0, width / 2.0),
        Alignment::Right | Alignment::BoxedRight => (-width, 0.0),
        _ => (0.0, width),
    };
    let bottom = -0.3 * line_height - (line_height * (num_lines as f32 - 1.0));
    let top = line_height;
    let ll = mat.transform_point3(Vec3::new(left, 0.0, bottom));
    let ur = mat.transform_point3(Vec3::new(right, 0.0, top));
    let w = widget_mut(world, np);
    let mut w = w;
    w.ll = Vec3::new(ll.x, 0.0, ll.z);
    w.ur = Vec3::new(ur.x, 0.0, ur.z);
    let pad = w.opts.pad;
    let bw = w.opts.border_width;
    w.bounds = [
        ll.x - pad.0 - bw.0,
        ur.x + pad.0 + bw.0,
        ll.z - pad.1 - bw.1,
        ur.z + pad.1 + bw.1,
    ];
    w.bounds
}

// ---------------------------------------------------------------------------
// the text
// ---------------------------------------------------------------------------

/// `set_wtext(text)`: the text is cut at `max_chars`; `set_cursor_position`
/// keeps the cursor inside.
fn set_wtext(world: &mut World, np: NodePath, mut text: Vec<char>) -> bool {
    let mut accepted = true;
    {
        let d = entry(world, np);
        if d.max_chars > 0 && text.len() > d.max_chars {
            text.truncate(d.max_chars);
            accepted = false;
        }
    }
    let d = entry_mut(world, np);
    d.text = text;
    d.text_stale = true;
    let pos = d.cursor_position.min(d.text.len());
    set_cursor_position(world, np, pos);
    accepted
}

fn set_cursor_position(world: &mut World, np: NodePath, pos: usize) {
    let d = entry_mut(world, np);
    let pos = pos.min(d.text.len());
    if d.cursor_position != pos || !d.cursor_stale {
        d.cursor_position = pos;
        d.cursor_stale = true;
        d.text_stale = true;
    }
    cursormove(world, np);
}

/// Whether `text` fits: the rows stay within `num_lines` when wrapped at `max_width`.
fn fits(world: &mut World, np: NodePath, text: &[char]) -> bool {
    let (max_width, num_lines, overflow) = {
        let d = entry(world, np);
        (
            d.max_width,
            d.num_lines,
            d.overflow_mode && d.num_lines == 1,
        )
    };
    if overflow {
        return true;
    }
    let def = commands(world, np).text_def.expect("text def");
    let (font, props) = def.read(world, |d| (d.get_font(), d.props.clone()));
    let probe = TextNode::new(world, "");
    probe.edit(world, |d| {
        if let Some(f) = font {
            d.set_font(f);
        }
        d.props = props;
        d.set_wordwrap(Some(max_width));
        d.props.preserve_trailing_whitespace = true;
        d.set_text(&text.iter().collect::<String>());
    });
    let rows = probe.read(world, |d| d.get_num_rows());
    probe.node_path().remove_node(world);
    rows <= num_lines
}

/// `update_text()`: rebuilds the node that draws the text.
pub fn update_text(world: &mut World, np: NodePath) {
    if !entry(world, np).text_stale {
        return;
    }
    let def = commands(world, np).text_def.expect("text def");
    let (font, props, color, transform) = def.read(world, |d| {
        (
            d.get_font(),
            d.props.clone(),
            d.get_text_color(),
            d.get_transform(),
        )
    });
    let (text, obscure, max_width, overflow, cursor_pos, root, old) = {
        let d = entry(world, np);
        (
            d.text.clone(),
            d.obscure_mode,
            d.max_width,
            d.overflow_mode && d.num_lines == 1,
            d.cursor_position,
            d.text_root,
            d.current_text,
        )
    };
    old.remove_node(world);
    let shown: String = if obscure {
        std::iter::repeat_n('*', text.len()).collect()
    } else {
        text.iter().collect()
    };
    let node = TextNode::new(world, "");
    node.edit(world, |d| {
        if let Some(f) = font {
            d.set_font(f);
        }
        d.props = props;
        d.set_wordwrap(if overflow { None } else { Some(max_width) });
        d.props.preserve_trailing_whitespace = true;
        d.set_text_color(color);
        d.set_transform(transform);
        d.set_text(&shown);
    });
    let tnp = node.node_path();
    tnp.reparent_to(world, root);
    let mut padding = entry(world, np).current_padding;
    if overflow {
        let prefix: String = shown.chars().take(cursor_pos).collect();
        let cursor_graphic_pos = if prefix.is_empty() {
            0.0
        } else {
            node.calc_width(world, &prefix)
        };
        let min_padding = cursor_graphic_pos - max_width;
        if padding < min_padding || padding > cursor_graphic_pos {
            padding = min_padding + (cursor_graphic_pos - min_padding) * 0.5;
        }
        if padding < 0.0 {
            padding = 0.0;
        }
        tnp.set_x(world, tnp.get_x(world) - padding);
        if let Some(e) = tnp.entity() {
            world
                .entity_mut(e)
                .insert(item::ScissorRect([0.0, max_width, -0.5, 1.5]));
        }
    } else {
        padding = 0.0;
    }
    let d = entry_mut(world, np);
    d.current_text = tnp;
    d.current_padding = padding;
    d.last_text_def = Some(def);
    d.text_stale = false;
    d.cursor_stale = true;
}

/// `update_cursor()`: moves the cursor graphic and blinks it.
pub fn update_cursor(world: &mut World, np: NodePath) {
    let def = commands(world, np).text_def.expect("text def");
    let (mat, color) = def.read(world, |d| (d.get_transform(), d.get_text_color()));
    let (cursor_scale, cursor_def) = {
        let d = entry(world, np);
        (d.cursor_scale, d.cursor_def)
    };
    cursor_scale.set_mat(world, mat);
    cursor_scale.set_color(world, Vec4::from(color));
    if entry(world, np).cursor_stale {
        update_text(world, np);
        let (text, obscure, pos, padding) = {
            let d = entry(world, np);
            (
                d.text.clone(),
                d.obscure_mode,
                d.cursor_position,
                d.current_padding,
            )
        };
        let pos = pos.min(text.len());
        entry_mut(world, np).cursor_position = pos;
        let shown: String = if obscure {
            std::iter::repeat_n('*', text.len()).collect()
        } else {
            text.iter().collect()
        };
        let prefix: String = shown.chars().take(pos).collect();
        let xpos = if prefix.is_empty() {
            0.0
        } else {
            def.calc_width(world, &prefix)
        };
        cursor_def.set_pos(world, Vec3::new(xpos - padding, 0.0, 0.0));
        entry_mut(world, np).cursor_stale = false;
    }
    // Should the cursor be visible?
    let focus = item_of(world, np).focus;
    if !focus {
        show_hide_cursor(world, np, false);
    } else {
        let now = world
            .resource::<PandaRuntime>()
            .task_mgr
            .clock()
            .frame_time();
        let d = entry(world, np);
        let elapsed = now - d.blink_start;
        let cycle = (elapsed * f64::from(d.blink_rate) * 2.0) as i64;
        show_hide_cursor(world, np, cycle & 1 == 0);
    }
}

fn show_hide_cursor(world: &mut World, np: NodePath, visible: bool) {
    let (cursor_scale, now_visible) = {
        let d = entry(world, np);
        (d.cursor_scale, d.cursor_visible)
    };
    if visible != now_visible {
        if visible {
            cursor_scale.show(world);
        } else {
            cursor_scale.hide(world);
        }
        entry_mut(world, np).cursor_visible = visible;
    }
}

/// The cull callback of a `PGEntry`.
pub fn entry_cull(world: &mut World, np: NodePath) {
    update_text(world, np);
    update_cursor(world, np);
    let _ = update_draw_set;
}

// ---------------------------------------------------------------------------
// events and keys
// ---------------------------------------------------------------------------

fn event(world: &World, np: NodePath, prefix: &str) -> String {
    item_of(world, np).event(prefix)
}

fn cursormove(world: &mut World, np: NodePath) {
    let ev = event(world, np, "cursormove-");
    throw_event(world, &ev, vec![]);
}

fn overflow(world: &mut World, np: NodePath) {
    let ev = event(world, np, "overflow-");
    throw_event(world, &ev, vec![]);
}

fn typed(world: &mut World, np: NodePath) {
    let ev = event(world, np, "type-");
    throw_event(world, &ev, vec![]);
}

fn erased(world: &mut World, np: NodePath) {
    let ev = event(world, np, "erase-");
    throw_event(world, &ev, vec![]);
}

/// `keystroke(param)`: a typed character.
pub fn keystroke(world: &mut World, np: NodePath, ch: char) {
    if !item_of(world, np).active {
        return;
    }
    update_text(world, np);
    let printable = !ch.is_ascii() || (ch.is_ascii() && !ch.is_ascii_control());
    if !printable || ch == '\t' {
        return;
    }
    let (max_chars, len, pos, obscure, overflow_mode) = {
        let d = entry(world, np);
        (
            d.max_chars,
            d.text.len(),
            d.cursor_position,
            d.obscure_mode,
            d.overflow_mode && d.num_lines == 1,
        )
    };
    if max_chars > 0 && len >= max_chars {
        overflow(world, np);
        return;
    }
    let pos = pos.min(len);
    let mut candidate = entry(world, np).text.clone();
    candidate.insert(pos, ch);
    let too_long = !obscure && !overflow_mode && !fits(world, np, &candidate);
    if too_long {
        overflow(world, np);
    } else {
        let d = entry_mut(world, np);
        d.text = candidate;
        d.cursor_position = pos + 1;
        d.cursor_stale = true;
        d.text_stale = true;
        typed(world, np);
    }
}

/// `press(param)` of a keyboard button (not a mouse button).
pub fn press_key(world: &mut World, np: NodePath, button: &str, background: bool, now: f64) {
    if !item_of(world, np).active {
        return;
    }
    let (focus, background_focus) =
        { (item_of(world, np).focus, entry(world, np).background_focus) };
    if !((!background && focus) || (background && background_focus)) {
        return;
    }
    update_text(world, np);
    let (cursor_keys, overflow_mode, accept_enabled) = {
        let d = entry(world, np);
        (
            d.cursor_keys_active,
            d.overflow_mode && d.num_lines == 1,
            d.accept_enabled,
        )
    };
    {
        let d = entry_mut(world, np);
        d.cursor_position = d.cursor_position.min(d.text.len());
        d.blink_start = now;
    }
    match button {
        "enter" => {
            let ev = if accept_enabled {
                event(world, np, "accept-enter-")
            } else {
                event(world, np, "acceptfailed-enter-")
            };
            throw_event(world, &ev, vec![]);
        }
        "backspace" => {
            let d = entry_mut(world, np);
            if d.cursor_position > 0 {
                let p = d.cursor_position - 1;
                d.text.remove(p);
                d.cursor_position = p;
                d.cursor_stale = true;
                d.text_stale = true;
                erased(world, np);
            }
        }
        "delete" => {
            let d = entry_mut(world, np);
            if d.cursor_position < d.text.len() {
                let p = d.cursor_position;
                d.text.remove(p);
                d.text_stale = true;
                erased(world, np);
            }
        }
        "arrow_left" if cursor_keys => {
            let at_start = entry(world, np).cursor_position == 0;
            if at_start {
                overflow(world, np);
            } else {
                entry_mut(world, np).cursor_position -= 1;
                typed(world, np);
            }
            let d = entry_mut(world, np);
            d.cursor_stale = true;
            if overflow_mode {
                d.text_stale = true;
            }
        }
        "arrow_right" if cursor_keys => {
            let at_end = entry(world, np).cursor_position >= entry(world, np).text.len();
            if at_end {
                overflow(world, np);
            } else {
                entry_mut(world, np).cursor_position += 1;
                typed(world, np);
            }
            let d = entry_mut(world, np);
            d.cursor_stale = true;
            if overflow_mode {
                d.text_stale = true;
            }
        }
        "home" if cursor_keys => {
            let d = entry_mut(world, np);
            d.cursor_position = 0;
            d.cursor_stale = true;
            if overflow_mode {
                d.text_stale = true;
            }
            typed(world, np);
        }
        "end" if cursor_keys => {
            let d = entry_mut(world, np);
            d.cursor_position = d.text.len();
            d.cursor_stale = true;
            if overflow_mode {
                d.text_stale = true;
            }
            typed(world, np);
        }
        _ => {}
    }
}

/// A mouse button went down on (or, as a background press, outside) the entry:
/// a click on the entry gives it the focus.
pub fn press_mouse(world: &mut World, np: NodePath, background: bool) {
    if !item_of(world, np).active {
        return;
    }
    update_text(world, np);
    if !background {
        set_focus(world, np, true);
    } else if item_of(world, np).focus {
        // a click elsewhere takes the focus away
        set_focus(world, np, false);
    }
    let _ = item_mut;
}

/// `entry.guiItem.getWtext()` for the tests.
pub fn entry_text(world: &World, np: NodePath) -> String {
    entry(world, np).text.iter().collect()
}

#[allow(dead_code)]
fn unused(_: &mut Ctx) {}
