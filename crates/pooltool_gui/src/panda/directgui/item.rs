//! No Python original (Panda3D `PGItem` and subclasses, panda/src/pgui)
//!
//! A [`PgItem`] is the node every DirectGui widget is built on: a node with a
//! rectangular **frame** (its mouse region), a number of **state definitions**
//! (`state_0`, `state_1`, ...: sub-graphs of which only the one of the current
//! state is drawn) and a **frame style** per state that generates the frame
//! geometry under the state's root.
//!
//! Panda keeps the state roots outside the scene graph. Here they are children
//! of the item (marked by [`PgStateRoot`]); only the root of the current state
//! is visible, and [`tight_bounds`] skips them like Panda's bounds do.
//!
//! The subclasses ([`PgKind`]) carry the state their C++ counterparts have
//! (`PGButton`, `PGEntry`, `PGSliderBar`, `PGScrollFrame`); the logic that Panda
//! runs in `cull_callback` is [`sync_pg_items`].

use bevy::mesh::{Mesh, Mesh3d, VertexAttributeValues};
use bevy::prelude::*;

use super::frame_style::{FrameGeom, FrameStyle};
use crate::panda::gui2d::{ChildSort, Draw2d, update_draw_set};
use crate::panda::messenger::EventParam;
use crate::panda::nodepath::{NodeAttribs, PandaXform, Transparency};
use crate::panda::{NodePath, PandaRuntime};

/// `PGButton::State`.
pub const S_READY: usize = 0;
pub const S_DEPRESSED: usize = 1;
pub const S_ROLLOVER: usize = 2;
pub const S_INACTIVE: usize = 3;

/// `PGEntry::State`.
pub const E_FOCUS: usize = 0;
pub const E_NO_FOCUS: usize = 1;
pub const E_INACTIVE: usize = 2;

/// Marks the root of one state definition of an item.
#[derive(Component, Debug, Clone, Copy)]
pub struct PgStateRoot {
    pub item: Entity,
    pub state: usize,
}

/// The geometry of a frame node (what the oracle dumps as `geom`).
#[derive(Component, Debug, Clone)]
pub struct PgFrameGeom(pub FrameGeom);

/// `ModelNode`: the `canvas_parent` and `canvas` of a scrolled frame.
#[derive(Component, Debug, Clone, Copy)]
pub struct ModelNode;

/// The `ScissorEffect` of a scrolled frame's `canvas_parent`: a rectangle
/// `[left, right, bottom, top]` in the frame of the node that carries it.
#[derive(Component, Debug, Clone, Copy)]
pub struct ScissorRect(pub [f32; 4]);

/// The rectangles `[left, right, bottom, top]` cut together: the overlap (empty
/// when `left > right` or `bottom > top`).
pub fn intersect_rects(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].max(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].min(b[3]),
    ]
}

/// The scissor of the node `entity` (if it carries one) as a rectangle of
/// `render2d`. The rectangle is given in the frame of the node's parent: the
/// canvas parent of a scrolled frame has no transform of its own, and an entry
/// moves its text under a fixed window.
pub fn scissor_in_render2d(world: &World, entity: Entity) -> Option<[f32; 4]> {
    let ScissorRect(r) = *world.get::<ScissorRect>(entity)?;
    let parent = world.get::<ChildOf>(entity).map(|p| p.parent())?;
    let m = NodePath::from_entity(parent).net_mat(world);
    let pts = [
        Vec3::new(r[0], 0.0, r[2]),
        Vec3::new(r[1], 0.0, r[2]),
        Vec3::new(r[0], 0.0, r[3]),
        Vec3::new(r[1], 0.0, r[3]),
    ]
    .map(|p| m.transform_point3(p));
    Some([
        pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
        pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max),
        pts.iter().map(|p| p.z).fold(f32::INFINITY, f32::min),
        pts.iter().map(|p| p.z).fold(f32::NEG_INFINITY, f32::max),
    ])
}

/// One state definition.
#[derive(Debug, Clone)]
pub struct StateDef {
    pub root: NodePath,
    pub frame_node: NodePath,
    pub style: FrameStyle,
    pub frame_stale: bool,
}

impl Default for StateDef {
    fn default() -> Self {
        Self {
            root: NodePath::empty(),
            frame_node: NodePath::empty(),
            style: FrameStyle::default(),
            frame_stale: true,
        }
    }
}

/// `PGButton` state.
#[derive(Debug, Clone, Default)]
pub struct ButtonData {
    pub button_down: bool,
    /// The mouse buttons that click (`MouseButton::one()` by default).
    pub click_buttons: Vec<&'static str>,
}

/// `PGSliderBar` state.
#[derive(Debug, Clone)]
pub struct SliderData {
    pub min_value: f32,
    pub max_value: f32,
    pub scroll_value: f32,
    pub scroll_ratio: f32,
    pub page_value: f32,
    pub page_ratio: f32,
    pub ratio: f32,
    pub resize_thumb: bool,
    pub manage_pieces: bool,
    pub axis: Vec3,
    pub thumb: NodePath,
    pub left: NodePath,
    pub right: NodePath,
    pub needs_remanage: bool,
    pub needs_recompute: bool,
    pub needs_reposition: bool,
    pub min_x: f32,
    pub max_x: f32,
    pub thumb_width: f32,
    pub range_x: f32,
    pub thumb_start: Vec3,
    pub dragging: bool,
    pub drag_start_x: f32,
    pub mouse_button_page: bool,
    pub scroll_button_held: NodePath,
    pub next_advance_time: f64,
    pub mouse_pos: Vec2,
    /// The scroll frame that listens to this bar (`PGSliderBarNotify`).
    pub owner: NodePath,
}

impl Default for SliderData {
    fn default() -> Self {
        Self {
            min_value: 0.0,
            max_value: 1.0,
            scroll_value: 0.01,
            scroll_ratio: 0.0,
            page_value: 0.1,
            page_ratio: 0.0,
            ratio: 0.0,
            resize_thumb: false,
            manage_pieces: false,
            axis: Vec3::X,
            thumb: NodePath::empty(),
            left: NodePath::empty(),
            right: NodePath::empty(),
            needs_remanage: false,
            needs_recompute: true,
            needs_reposition: false,
            min_x: 0.0,
            max_x: 0.0,
            thumb_width: 0.1,
            range_x: 0.0,
            thumb_start: Vec3::ZERO,
            dragging: false,
            drag_start_x: 0.0,
            mouse_button_page: false,
            scroll_button_held: NodePath::empty(),
            next_advance_time: 0.0,
            mouse_pos: Vec2::ZERO,
            owner: NodePath::empty(),
        }
    }
}

/// `PGScrollFrame` (with its `PGVirtualFrame` base) state.
#[derive(Debug, Clone)]
pub struct ScrollData {
    pub canvas_parent: NodePath,
    pub canvas: NodePath,
    pub has_clip_frame: bool,
    pub clip_frame: [f32; 4],
    pub has_virtual_frame: bool,
    pub virtual_frame: [f32; 4],
    pub manage_pieces: bool,
    pub auto_hide: bool,
    pub needs_remanage: bool,
    pub needs_recompute_clip: bool,
    pub canvas_computed: bool,
    pub h_slider: NodePath,
    pub v_slider: NodePath,
}

/// `PGEntry` state (the text itself lives in [`super::entry`]).
#[derive(Debug, Clone)]
pub struct EntryData {
    pub text: Vec<char>,
    pub cursor_position: usize,
    pub max_chars: usize,
    pub max_width: f32,
    pub num_lines: usize,
    pub accept_enabled: bool,
    pub cursor_keys_active: bool,
    pub obscure_mode: bool,
    pub overflow_mode: bool,
    pub blink_start: f64,
    pub blink_rate: f32,
    pub cursor_visible: bool,
    pub text_defs: Vec<Option<crate::panda::text::TextNode>>,
    pub text_stale: bool,
    pub background_focus: bool,
    /// `text_root` (holds the rendered text and the cursor, outside the state defs).
    pub text_root: NodePath,
    pub cursor_scale: NodePath,
    pub cursor_def: NodePath,
    pub current_text: NodePath,
    pub current_padding: f32,
    pub cursor_stale: bool,
    /// `_last_text_def`: the text def node the text was assembled for.
    pub last_text_def: Option<crate::panda::text::TextNode>,
}

impl Default for EntryData {
    fn default() -> Self {
        Self {
            text: Vec::new(),
            cursor_position: 0,
            max_chars: 0,
            max_width: 10.0,
            num_lines: 1,
            accept_enabled: true,
            cursor_keys_active: true,
            obscure_mode: false,
            overflow_mode: false,
            blink_start: 0.0,
            blink_rate: 1.0,
            cursor_visible: true,
            text_defs: vec![None; 3],
            text_stale: true,
            background_focus: false,
            text_root: NodePath::empty(),
            cursor_scale: NodePath::empty(),
            cursor_def: NodePath::empty(),
            current_text: NodePath::empty(),
            current_padding: 0.0,
            cursor_stale: true,
            last_text_def: None,
        }
    }
}

/// Marks a node that Panda keeps outside the scene graph but that must be drawn
/// with its item (the text and the cursor of a `PGEntry`): dumps and bounds of
/// the graph skip it.
#[derive(Component, Debug, Clone, Copy)]
pub struct PgInternal;

/// The variants of `PGItem`.
#[derive(Debug, Clone)]
pub enum PgKind {
    Item,
    Button(ButtonData),
    Entry(Box<EntryData>),
    SliderBar(Box<SliderData>),
    ScrollFrame(Box<ScrollData>),
}

/// `PGItem`.
#[derive(Component, Debug, Clone)]
pub struct PgItem {
    /// `get_id()`: `pg<N>`, unique per item.
    pub id: String,
    pub frame: [f32; 4],
    pub has_frame: bool,
    pub active: bool,
    pub focus: bool,
    pub state: usize,
    pub states: Vec<StateDef>,
    pub kind: PgKind,
    /// `suppress_flags`: mouse buttons and position are not passed on to other regions.
    pub suppress_mouse: bool,
    pub suppress_keys: bool,
    /// The item is part of a managed assembly that Panda hides (`set_overall_hidden`).
    pub overall_hidden: bool,
    /// The slider bar or scroll frame that listens to this item (`PGItemNotify`).
    pub notify: NodePath,
}

#[derive(Resource, Default)]
pub struct PgCounter(pub u64);

impl PgItem {
    fn new(id: String, kind: PgKind) -> Self {
        Self {
            id,
            frame: [0.0; 4],
            has_frame: false,
            active: false,
            focus: false,
            state: 0,
            states: Vec::new(),
            kind,
            suppress_mouse: false,
            suppress_keys: false,
            overall_hidden: false,
            notify: NodePath::empty(),
        }
    }

    /// The event name `prefix + id` (`get_enter_event()` and friends).
    pub fn event(&self, prefix: &str) -> String {
        format!("{prefix}{}", self.id)
    }
}

// ---------------------------------------------------------------------------
// creation and access
// ---------------------------------------------------------------------------

/// Creates a node holding a new item (`parent.attachNewNode(PGItem(...), sort)`).
pub fn new_item(
    world: &mut World,
    parent: NodePath,
    name: &str,
    sort: i32,
    kind: PgKind,
) -> NodePath {
    let n = {
        let mut counter = world.get_resource_or_insert_with(PgCounter::default);
        counter.0 += 1;
        counter.0
    };
    let mut item = PgItem::new(format!("pg{n}"), kind);
    if matches!(item.kind, PgKind::Button(_)) {
        item.active = true;
        if let PgKind::Button(b) = &mut item.kind {
            b.click_buttons = vec!["mouse1"];
        }
    }
    if matches!(item.kind, PgKind::SliderBar(_) | PgKind::Entry(_)) {
        item.active = true;
    }
    let np = parent.attach_new_node(world, name);
    let e = np.entity().expect("a new node");
    world.entity_mut(e).insert(item);
    if sort != 0 {
        world.entity_mut(e).insert(ChildSort(sort));
    }
    if let PgKind::Entry(_) = &world.get::<PgItem>(e).expect("item").kind {
        // PGEntry's constructor calls update_state()
        update_entry_state(world, np);
    }
    np
}

/// The item of a node.
pub fn item(world: &World, np: NodePath) -> &PgItem {
    np.entity()
        .and_then(|e| world.get::<PgItem>(e))
        .expect("a PGItem node")
}

/// The item of a node, if it is one.
pub fn try_item(world: &World, np: NodePath) -> Option<&PgItem> {
    np.entity().and_then(|e| world.get::<PgItem>(e))
}

pub fn item_mut(world: &mut World, np: NodePath) -> Mut<'_, PgItem> {
    np.entity()
        .and_then(|e| world.get_mut::<PgItem>(e))
        .expect("a PGItem node")
}

/// `messenger.send` as `throw_event`: queued for the next `eventManager` step.
pub fn throw_event(world: &mut World, name: &str, params: Vec<EventParam>) {
    world
        .resource_mut::<PandaRuntime>()
        .input
        .throw_event(name, params);
}

// ---------------------------------------------------------------------------
// frame and state definitions
// ---------------------------------------------------------------------------

/// `get_frame()`.
pub fn get_frame(world: &World, np: NodePath) -> [f32; 4] {
    item(world, np).frame
}

/// `set_frame(l, r, b, t)`.
pub fn set_frame(world: &mut World, np: NodePath, frame: [f32; 4]) {
    {
        let mut it = item_mut(world, np);
        // `if (!_has_frame || _frame != frame)`: the same frame changes nothing
        if it.has_frame && it.frame == frame {
            return;
        }
        it.has_frame = true;
        it.frame = frame;
    }
    frame_changed(world, np);
}

/// `frame_changed()`: the frames of all states are regenerated on demand, and the
/// subclasses notice.
fn frame_changed(world: &mut World, np: NodePath) {
    mark_frames_stale(world, np);
    let mut it = item_mut(world, np);
    match &mut it.kind {
        PgKind::SliderBar(s) => {
            s.needs_remanage = true;
            s.needs_recompute = true;
        }
        PgKind::ScrollFrame(s) => {
            s.needs_remanage = true;
            s.needs_recompute_clip = true;
        }
        _ => {}
    }
    notify_item_frame_changed(world, np);
}

/// The parent slider or scroll frame learns that one of its pieces changed
/// (`item_frame_changed` / `item_transform_changed`).
pub fn notify_item_frame_changed(world: &mut World, np: NodePath) {
    let parent = np.get_parent(world);
    if let Some(p) = parent.entity()
        && let Some(mut it) = world.get_mut::<PgItem>(p)
    {
        match &mut it.kind {
            PgKind::SliderBar(s) => s.needs_recompute = true,
            PgKind::ScrollFrame(s) => s.needs_recompute_clip = true,
            _ => {}
        }
    }
}

/// `mark_frames_stale()`: removes the frame geometry of every state; it is
/// generated again when the state is asked for.
pub fn mark_frames_stale(world: &mut World, np: NodePath) {
    let nodes: Vec<NodePath> = {
        let mut it = item_mut(world, np);
        it.states
            .iter_mut()
            .map(|d| {
                d.frame_stale = true;
                std::mem::take(&mut d.frame_node)
            })
            .collect()
    };
    for n in nodes {
        n.remove_node(world);
    }
}

/// `set_frame_style(state, style)`.
pub fn set_frame_style(world: &mut World, np: NodePath, state: usize, style: FrameStyle) {
    slot_state_def(world, np, state);
    {
        let mut it = item_mut(world, np);
        it.states[state].style = style;
        it.states[state].frame_stale = true;
    }
    let old = std::mem::take(&mut item_mut(world, np).states[state].frame_node);
    old.remove_node(world);
    // The Panda 1.11 build the oracle ran generates the new frame at once (a frame
    // whose item has no frame yet draws nothing); `set_frame` only removes frames.
    update_frame(world, np, state);
}

/// `get_frame_style(state)`.
pub fn get_frame_style(world: &World, np: NodePath, state: usize) -> FrameStyle {
    item(world, np)
        .states
        .get(state)
        .map(|d| d.style.clone())
        .unwrap_or_default()
}

fn slot_state_def(world: &mut World, np: NodePath, state: usize) {
    while item(world, np).states.len() <= state {
        item_mut(world, np).states.push(StateDef::default());
    }
    if item(world, np).states[state].root.is_empty() {
        let e = np.entity().expect("item");
        let root = np.attach_new_node(world, &format!("state_{state}"));
        let root_e = root.entity().expect("root");
        let current = item(world, np).state;
        world
            .entity_mut(root_e)
            .insert(PgStateRoot { item: e, state });
        if current != state {
            root.hide(world);
        }
        let mut it = item_mut(world, np);
        it.states[state].root = root;
        it.states[state].frame_stale = true;
    }
}

/// `get_state_def(state)`: the root of the state's sub-graph, created on first use
/// and with its frame geometry up to date.
pub fn get_state_def(world: &mut World, np: NodePath, state: usize) -> NodePath {
    slot_state_def(world, np, state);
    if item(world, np).states[state].frame_stale {
        update_frame(world, np, state);
    }
    item(world, np).states[state].root
}

/// `has_state_def(state)`.
pub fn has_state_def(world: &World, np: NodePath, state: usize) -> bool {
    item(world, np)
        .states
        .get(state)
        .map(|d| !d.root.is_empty())
        .unwrap_or(false)
}

/// `update_frame(state)`: generates the frame geometry under the state root.
fn update_frame(world: &mut World, np: NodePath, state: usize) {
    let old = std::mem::take(&mut item_mut(world, np).states[state].frame_node);
    old.remove_node(world);
    item_mut(world, np).states[state].frame_stale = false;
    let (has_frame, frame, style, root) = {
        let it = item(world, np);
        (
            it.has_frame,
            it.frame,
            it.states[state].style.clone(),
            it.states[state].root,
        )
    };
    if !has_frame {
        return;
    }
    let Some(geom) = style.generate(frame) else {
        return;
    };
    let node = root.attach_new_node(world, geom.name);
    let e = node.entity().expect("frame node");
    world
        .entity_mut(e)
        .insert((ChildSort(0), PgFrameGeom(geom.clone())));
    if geom.transparent {
        node.set_transparency(world, Transparency::Alpha);
    }
    update_draw_set(world, node, vec![geom.batch()]);
    item_mut(world, np).states[state].frame_node = node;
}

/// `set_state(state)` of `PGItem`: which state definition is drawn.
pub fn set_state(world: &mut World, np: NodePath, state: usize) {
    let (old, roots): (usize, Vec<(usize, NodePath)>) = {
        let mut it = item_mut(world, np);
        let old = it.state;
        it.state = state;
        (
            old,
            it.states
                .iter()
                .enumerate()
                .map(|(i, d)| (i, d.root))
                .collect(),
        )
    };
    let _ = old;
    for (i, root) in roots {
        if root.is_empty() {
            continue;
        }
        if i == state {
            root.show(world);
        } else {
            root.hide(world);
        }
    }
}

/// `get_state()`.
pub fn get_state(world: &World, np: NodePath) -> usize {
    item(world, np).state
}

/// `set_active(active)`, including the overrides of `PGButton`, `PGSliderBar`
/// and `PGEntry`.
pub fn set_active(world: &mut World, np: NodePath, active: bool) {
    let was = item(world, np).active;
    match &item(world, np).kind {
        PgKind::Button(_) => {
            if active != was {
                item_mut(world, np).active = active;
                if !active && item(world, np).focus {
                    set_focus(world, np, false);
                }
                set_state(world, np, if active { S_READY } else { S_INACTIVE });
            }
        }
        PgKind::SliderBar(s) => {
            let pieces = [s.thumb, s.left, s.right];
            item_mut(world, np).active = active;
            for p in pieces {
                if !p.is_empty() {
                    set_active(world, p, active);
                }
            }
        }
        PgKind::Entry(_) => {
            item_mut(world, np).active = active;
            if !active && item(world, np).focus {
                set_focus(world, np, false);
            }
            update_entry_state(world, np);
        }
        _ => {
            item_mut(world, np).active = active;
            if !active && item(world, np).focus {
                set_focus(world, np, false);
            }
        }
    }
}

/// `get_active()`.
pub fn get_active(world: &World, np: NodePath) -> bool {
    item(world, np).active
}

/// `PGEntry::update_state()`.
pub fn update_entry_state(world: &mut World, np: NodePath) {
    let it = item(world, np);
    let state = if it.active {
        if it.focus { E_FOCUS } else { E_NO_FOCUS }
    } else {
        E_INACTIVE
    };
    set_state(world, np, state);
}

/// The item that has the keyboard focus (`PGItem::_focus_item`).
#[derive(Resource, Default)]
pub struct FocusItem(pub NodePath);

/// `set_focus(focus)`: only one item has the focus at a time.
pub fn set_focus(world: &mut World, np: NodePath, focus: bool) {
    world.init_resource::<FocusItem>();
    if focus {
        if !item(world, np).active {
            return;
        }
        let current = world.resource::<FocusItem>().0;
        if current != np {
            if !current.is_empty()
                && current
                    .entity()
                    .is_some_and(|e| world.get::<PgItem>(e).is_some())
            {
                set_focus(world, current, false);
            }
            world.resource_mut::<FocusItem>().0 = np;
        }
        if !item(world, np).focus {
            let ev = item(world, np).event("focus_in-");
            throw_event(world, &ev, vec![]);
            item_mut(world, np).focus = true;
        }
    } else {
        if world.resource::<FocusItem>().0 == np {
            world.resource_mut::<FocusItem>().0 = NodePath::empty();
        }
        if item(world, np).focus {
            let ev = item(world, np).event("focus_out-");
            throw_event(world, &ev, vec![]);
            item_mut(world, np).focus = false;
        }
    }
    if matches!(item(world, np).kind, PgKind::Entry(_)) {
        let now = world
            .resource::<PandaRuntime>()
            .task_mgr
            .clock()
            .frame_time();
        if let PgKind::Entry(e) = &mut item_mut(world, np).kind {
            e.blink_start = now;
        }
        update_entry_state(world, np);
    }
}

// ---------------------------------------------------------------------------
// bounds
// ---------------------------------------------------------------------------

/// `NodePath.get_tight_bounds()` / `calc_tight_bounds()` of the 2D layer in the
/// node's own frame: meshes and poly-lines, **without** the state definitions of
/// the items below (Panda keeps those outside the graph). `include_self_states`
/// starts the walk inside a state root.
pub fn tight_bounds(world: &World, np: NodePath) -> Option<(Vec3, Vec3)> {
    tight_bounds_rel(world, np, np)
}

/// [`tight_bounds`] of the subtree of `np`, measured in the frame of `rel`
/// (`getTightBounds(rel)`).
pub fn tight_bounds_rel(world: &World, np: NodePath, rel: NodePath) -> Option<(Vec3, Vec3)> {
    let meshes = world.get_resource::<Assets<Mesh>>()?;
    let inverse = rel.net_mat(world).inverse();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let start = np.entity()?;
    let mut stack = vec![start];
    while let Some(e) = stack.pop() {
        if e != start
            && (world.get::<PgStateRoot>(e).is_some() || world.get::<PgInternal>(e).is_some())
        {
            continue;
        }
        let m = inverse * NodePath::from_entity(e).net_mat(world);
        let mut add = |p: Vec3| {
            let q = m.transform_point3(p);
            min = min.min(q);
            max = max.max(q);
        };
        match world.get::<Draw2d>(e).and_then(|d| d.lines.as_ref()) {
            Some(lines) => {
                for p in lines.strips.iter().flatten() {
                    add(Vec3::from(*p));
                }
            }
            None => {
                if let Some(handle) = world.get::<Mesh3d>(e)
                    && let Some(mesh) = meshes.get(&handle.0)
                    && let Some(VertexAttributeValues::Float32x3(positions)) =
                        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                {
                    for p in positions {
                        add(Vec3::from(*p));
                    }
                }
            }
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    (min.x <= max.x).then_some((min, max))
}

/// The state roots, `PGItem`s and other nodes a node may be: used by the dumps.
pub fn is_item(world: &World, np: NodePath) -> bool {
    try_item(world, np).is_some()
}

/// Spawns a plain `ModelNode` child (the canvas of a scrolled frame).
pub fn new_model_node(world: &mut World, parent: NodePath, name: &str) -> NodePath {
    let np = parent.attach_new_node(world, name);
    world
        .entity_mut(np.entity().expect("node"))
        .insert(ModelNode);
    np
}

/// A default node for tests and the dumps.
pub fn is_default_xform(world: &World, np: NodePath) -> bool {
    np.entity()
        .and_then(|e| world.get::<PandaXform>(e))
        .is_none_or(|x| x.hpr.is_none())
}

/// Silences the unused import of `NodeAttribs` in builds without tests.
#[allow(dead_code)]
fn _attribs(_: &NodeAttribs) {}

// ---------------------------------------------------------------------------
// the cull-time logic of the subclasses
// ---------------------------------------------------------------------------

/// What `cull_callback` does for every item before it is drawn: regenerate
/// stale frames; for a scroll frame `remanage`, `recompute_clip`,
/// `recompute_canvas`; for a slider bar `remanage`, `recompute`, key repeat and
/// `reposition`. Parents come before children, as in the traversal. Call it
/// once per frame (the task `pgSync` does) or twice in a test.
pub fn sync_pg_items(world: &mut World) {
    let Some(root) = world
        .get_resource::<crate::globals::Global>()
        .map(|g| g.render2d)
    else {
        return;
    };
    let mut order = Vec::new();
    let mut stack = vec![root];
    while let Some(np) = stack.pop() {
        if try_item(world, np).is_some() {
            order.push(np);
        }
        let mut kids = np.get_children(world);
        kids.reverse();
        // children sorted by ChildSort, stable
        let mut keyed: Vec<(i32, usize, NodePath)> = kids
            .iter()
            .rev()
            .enumerate()
            .map(|(i, k)| {
                (
                    k.entity()
                        .and_then(|e| world.get::<ChildSort>(e).map(|s| s.0))
                        .unwrap_or(0),
                    i,
                    *k,
                )
            })
            .collect();
        keyed.sort_by_key(|&(s, i, _)| (s, i));
        for (_, _, k) in keyed.into_iter().rev() {
            stack.push(k);
        }
    }
    for np in order {
        if !world.entities().contains(np.entity().expect("item entity")) {
            continue;
        }
        sync_item(world, np);
    }
}

fn sync_item(world: &mut World, np: NodePath) {
    // The frame of the current state is regenerated when it is stale.
    let state = item(world, np).state;
    if has_state_def(world, np, state) && item(world, np).states[state].frame_stale {
        get_state_def(world, np, state);
    }
    let kind = match &item(world, np).kind {
        PgKind::SliderBar(_) => 1,
        PgKind::ScrollFrame(_) => 2,
        PgKind::Entry(_) => 3,
        _ => 0,
    };
    match kind {
        1 => super::scroll::slider_cull(world, np),
        2 => super::scroll::scroll_frame_cull(world, np),
        3 => super::entry::entry_cull(world, np),
        _ => {}
    }
}
