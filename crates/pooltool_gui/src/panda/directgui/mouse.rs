//! No Python original (Panda3D `PGTop`, `MouseWatcher` regions, `PGItem` callbacks)
//!
//! What makes the widgets react: every active [`PgItem`](super::item::PgItem) with a frame is a *region*
//! of the mouse watcher. Each frame the regions under the cursor are sorted the
//! way Panda sorts them (cull bin first, then the draw order or the order of the
//! scene graph walk), the highest one is the *preferred* region and the cursor
//! is *within* every region down to the first one that suppresses the mouse
//! position (every DirectGui widget does). From the changes of that set the
//! events of the items follow:
//!
//! | event | when |
//! |---|---|
//! | `within-<id>`, `without-<id>` | the cursor enters or leaves the set of regions it can see |
//! | `enter-<id>`, `exit-<id>` | the item becomes or stops being the preferred region |
//! | `press-<button>-<id>`, `release-<button>-<id>` | a mouse button goes down on the preferred region; it goes up (the region where it went down gets the release) |
//! | `click-<button>-<id>` | a button item is released while the cursor is still on it |
//!
//! The state changes of a `PGButton` (ready, depressed, rollover), the paging of
//! scroll bars and the focus of entries are done here too.
//!
//! [`install`] adds the two tasks that do it: `pgMouse` reads the raw input before
//! `dataLoop` converts it (so the events reach the `eventManager` of the same
//! frame), `pgSync` is Panda's cull traversal: [`sync_pg_items`](super::item::sync_pg_items).
//!
//! Where this differs from Panda: keyboard events go to the item that has the
//! focus (Panda sends them through regions with the keyboard flag), and a mouse
//! press on anything but the focused entry takes the focus away from it.

use bevy::input::keyboard::{Key, KeyCode};
use bevy::input::mouse::MouseButton;
use bevy::prelude::*;

use super::item::{
    self, FocusItem, PgKind, S_DEPRESSED, S_READY, S_ROLLOVER, item as item_of, item_mut,
    set_focus, set_state, throw_event, try_item,
};
use crate::panda::gui2d::{ChildSort, bin_sort};
use crate::panda::messenger::InputEvent;
use crate::panda::nodepath::NodeAttribs;
use crate::panda::task::{TaskOptions, TaskStatus};
use crate::panda::window::WindowMouseMode;
use crate::panda::{Ctx, NodePath, PandaRuntime};

/// The sort of the `pgMouse` task: before `dataLoop` (-50) drains the input.
pub const SORT_PG_MOUSE: i32 = -60;
/// The sort of the `pgSync` task: with `igLoop`, where Panda renders and culls.
pub const SORT_PG_SYNC: i32 = 50;

/// `MouseWatcher` state for the items.
#[derive(Resource, Default, Debug)]
pub struct PgMouse {
    /// The regions the cursor sees, highest first.
    pub current: Vec<NodePath>,
    pub preferred: NodePath,
    /// The region a mouse button went down on.
    pub down_region: NodePath,
    pub buttons_down: u32,
    /// The cursor in `render2d` coordinates.
    pub mouse: Option<Vec2>,
}

/// One region: an item that can be reached by the cursor.
#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub np: NodePath,
    /// `[left, right, bottom, top]` in `render2d` coordinates.
    pub rect: [f32; 4],
    pub sort: i64,
}

/// Adds the tasks `pgMouse` and `pgSync` to the task manager. Calling it again
/// does nothing: the game does not install them itself, so the first menu does
/// (without `pgSync` the scrolled area of a menu never lays out its canvas and
/// scroll bars, and nothing reacts to the mouse).
pub fn install(world: &mut World) {
    if world.contains_resource::<PgMouse>() {
        return;
    }
    world.init_resource::<PgMouse>();
    let mut rt = world.resource_mut::<PandaRuntime>();
    rt.task_mgr.add(
        "pgMouse",
        TaskOptions::sorted(SORT_PG_MOUSE),
        Box::new(|ctx, _| {
            pg_mouse(ctx);
            TaskStatus::Cont
        }),
    );
    rt.task_mgr.add(
        "pgSync",
        TaskOptions::sorted(SORT_PG_SYNC),
        Box::new(|ctx, _| {
            item::sync_pg_items(ctx.world());
            TaskStatus::Cont
        }),
    );
}

/// The regions under `render2d`, with the sort Panda gives them.
pub fn collect_regions(world: &World) -> Vec<Region> {
    let Some(root) = world
        .get_resource::<crate::globals::Global>()
        .map(|g| g.render2d)
    else {
        return Vec::new();
    };
    let mut regions = Vec::new();
    // (node, inherited bin and order, scissor above the node)
    let mut stack = vec![(root, ("unsorted".to_string(), 0_i32), None::<[f32; 4]>)];
    let mut sort_index: i64 = 0;
    while let Some((np, inherited_bin, outer_clip)) = stack.pop() {
        let Some(e) = np.entity() else { continue };
        if matches!(world.get::<Visibility>(e), Some(Visibility::Hidden)) {
            continue;
        }
        // A region is cut to the scissors above it: what a scrolled frame hides
        // cannot be clicked either.
        let clip = match (outer_clip, item::scissor_in_render2d(world, e)) {
            (Some(a), Some(b)) => Some(item::intersect_rects(a, b)),
            (a, b) => a.or(b),
        };
        let bin = world
            .get::<NodeAttribs>(e)
            .and_then(|a| a.bin.clone())
            .unwrap_or(inherited_bin);
        if let Some(it) = try_item(world, np)
            && it.active
            && it.has_frame
        {
            let (bin_name, order) = (&bin.0, bin.1);
            let local = if bin_name == "fixed" {
                i64::from(order)
            } else if bin_name == "unsorted" || bin_name == "gui-popup" {
                let s = sort_index;
                sort_index += 1;
                s
            } else {
                0
            };
            let sort = (i64::from(bin_sort(bin_name)) << 16) | ((local + 0x8000) & 0xffff);
            let f = it.frame;
            let m = np.get_mat_of(world, world.resource::<crate::globals::Global>().render2d);
            let pts = [
                Vec3::new(f[0], 0.0, f[2]),
                Vec3::new(f[1], 0.0, f[2]),
                Vec3::new(f[0], 0.0, f[3]),
                Vec3::new(f[1], 0.0, f[3]),
            ]
            .map(|p| m.transform_point3(p));
            let mut rect = [
                pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
                pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max),
                pts.iter().map(|p| p.z).fold(f32::INFINITY, f32::min),
                pts.iter().map(|p| p.z).fold(f32::NEG_INFINITY, f32::max),
            ];
            if let Some(c) = clip {
                rect = item::intersect_rects(rect, c);
            }
            // sort_index above has advanced already: the order of the others is kept
            if rect[0] <= rect[1] && rect[2] <= rect[3] {
                regions.push(Region { np, rect, sort });
            }
        }
        // children in traversal order: by sort, then attachment
        let mut kids: Vec<(i32, usize, NodePath)> = np
            .get_children(world)
            .into_iter()
            .enumerate()
            .map(|(i, k)| {
                (
                    k.entity()
                        .and_then(|e| world.get::<ChildSort>(e).map(|s| s.0))
                        .unwrap_or(0),
                    i,
                    k,
                )
            })
            .collect();
        kids.sort_by_key(|&(s, i, _)| (s, i));
        for (_, _, k) in kids.into_iter().rev() {
            stack.push((k, bin.clone(), clip));
        }
    }
    regions
}

/// The regions that contain the point, highest first, cut after the first that
/// suppresses the mouse position.
pub fn regions_at(world: &World, regions: &[Region], p: Vec2) -> Vec<NodePath> {
    let mut over: Vec<&Region> = regions
        .iter()
        .filter(|r| p.x >= r.rect[0] && p.x <= r.rect[1] && p.y >= r.rect[2] && p.y <= r.rect[3])
        .collect();
    over.sort_by_key(|r| std::cmp::Reverse(r.sort));
    let mut out = Vec::new();
    for r in over {
        out.push(r.np);
        if item_of(world, r.np).suppress_mouse {
            break;
        }
    }
    out
}

fn button_name(button: MouseButton) -> Option<&'static str> {
    crate::panda::messenger::mouse_button_name(button)
}

fn is_click_button(world: &World, np: NodePath, name: &str) -> bool {
    match &item_of(world, np).kind {
        PgKind::Button(b) => b.click_buttons.contains(&name),
        _ => false,
    }
}

fn mouse_bit(name: &str) -> u32 {
    match name {
        "mouse1" => 1,
        "mouse2" => 2,
        _ => 4,
    }
}

/// `enter_region`.
fn enter_region(world: &mut World, np: NodePath) {
    if let PgKind::Button(b) = &item_of(world, np).kind {
        let down = b.button_down;
        if item_of(world, np).active {
            set_state(world, np, if down { S_DEPRESSED } else { S_ROLLOVER });
        }
    }
    let ev = item_of(world, np).event("enter-");
    throw_event(world, &ev, vec![]);
}

/// `exit_region`.
fn exit_region(world: &mut World, np: NodePath) {
    if matches!(item_of(world, np).kind, PgKind::Button(_)) && item_of(world, np).active {
        set_state(world, np, S_READY);
    }
    let ev = item_of(world, np).event("exit-");
    throw_event(world, &ev, vec![]);
}

/// A press of mouse button `name` on region `np`.
fn press_region(world: &mut World, np: NodePath, name: &str, mouse: Option<Vec2>, now: f64) {
    if is_click_button(world, np, name) && item_of(world, np).active {
        if let PgKind::Button(b) = &mut item_mut(world, np).kind {
            b.button_down = true;
        }
        set_state(world, np, S_DEPRESSED);
    }
    match item_of(world, np).kind {
        PgKind::Entry(_) => super::entry::press_mouse(world, np, false),
        PgKind::SliderBar(_) => {
            super::scroll::slider_press(world, np, mouse, name == "mouse1", now);
        }
        _ => {}
    }
    let ev = item_of(world, np).event(&format!("press-{name}-"));
    throw_event(world, &ev, vec![]);
    let owner = item_of(world, np).notify;
    if !owner.is_empty() && matches!(item_of(world, owner).kind, PgKind::SliderBar(_)) {
        super::scroll::slider_item_press(world, owner, np, mouse, now);
    }
}

/// A release of mouse button `name` on the region it went down on; `outside`
/// when the cursor is no longer on it.
fn release_region(world: &mut World, np: NodePath, name: &str, outside: bool) {
    if is_click_button(world, np, name) {
        if let PgKind::Button(b) = &mut item_mut(world, np).kind {
            b.button_down = false;
        }
        if item_of(world, np).active {
            if outside {
                set_state(world, np, S_READY);
            } else {
                set_state(world, np, S_ROLLOVER);
                let ev = item_of(world, np).event(&format!("click-{name}-"));
                throw_event(world, &ev, vec![]);
            }
        }
    }
    if matches!(item_of(world, np).kind, PgKind::SliderBar(_)) {
        super::scroll::slider_release(world, np);
    }
    let ev = item_of(world, np).event(&format!("release-{name}-"));
    throw_event(world, &ev, vec![]);
    let owner = item_of(world, np).notify;
    if !owner.is_empty() && matches!(item_of(world, owner).kind, PgKind::SliderBar(_)) {
        super::scroll::slider_item_release(world, owner, np);
    }
}

/// Moves the cursor: `within`/`without`, `enter`/`exit`, slider drags.
fn update_regions(world: &mut World, mouse: Option<Vec2>) {
    let regions = collect_regions(world);
    let new_current = match mouse {
        Some(p) => regions_at(world, &regions, p),
        None => Vec::new(),
    };
    let new_preferred = new_current.first().copied().unwrap_or(NodePath::empty());
    let (old_current, old_preferred) = {
        let s = world.resource::<PgMouse>();
        (s.current.clone(), s.preferred)
    };
    // the regions that have been removed from the scene since the last frame
    let alive = |world: &World, np: NodePath| {
        np.entity()
            .is_some_and(|e| world.get::<item::PgItem>(e).is_some())
    };
    for r in &old_current {
        if !new_current.contains(r) && alive(world, *r) {
            let ev = item_of(world, *r).event("without-");
            throw_event(world, &ev, vec![]);
        }
    }
    if old_preferred != new_preferred && !old_preferred.is_empty() && alive(world, old_preferred) {
        exit_region(world, old_preferred);
    }
    if old_preferred != new_preferred && !new_preferred.is_empty() {
        enter_region(world, new_preferred);
    }
    for r in &new_current {
        if !old_current.contains(r) {
            let ev = item_of(world, *r).event("within-");
            throw_event(world, &ev, vec![]);
        }
    }
    {
        let mut s = world.resource_mut::<PgMouse>();
        s.current = new_current;
        s.preferred = new_preferred;
        s.mouse = mouse;
    }
    // slider bars follow the cursor while they are dragged
    if let Some(p) = mouse {
        for r in &regions {
            if matches!(item_of(world, r.np).kind, PgKind::SliderBar(_)) {
                super::scroll::slider_move(world, r.np, p);
            } else {
                let owner = item_of(world, r.np).notify;
                if !owner.is_empty() && matches!(item_of(world, owner).kind, PgKind::SliderBar(_)) {
                    super::scroll::slider_move(world, owner, p);
                }
            }
        }
    }
}

fn key_button_name(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::Enter | KeyCode::NumpadEnter => "enter",
        KeyCode::Backspace => "backspace",
        KeyCode::Delete => "delete",
        KeyCode::ArrowLeft => "arrow_left",
        KeyCode::ArrowRight => "arrow_right",
        KeyCode::Home => "home",
        KeyCode::End => "end",
        _ => return None,
    })
}

/// The task `pgMouse`.
fn pg_mouse(ctx: &mut Ctx) {
    let world = ctx.world();
    world.init_resource::<PgMouse>();
    world.init_resource::<FocusItem>();
    let pending: Vec<InputEvent> = world.resource::<PandaRuntime>().input.pending.clone();
    let now = world
        .resource::<PandaRuntime>()
        .task_mgr
        .clock()
        .frame_time();
    let (absolute, size, watcher) = {
        let g = world.resource::<crate::globals::Global>();
        (
            g.win.mouse_mode == WindowMouseMode::Absolute,
            g.win.size(),
            g.mouse.watcher,
        )
    };
    // where the cursor is now: the last position the data loop saw, moved by the events
    let mut cursor: Option<Vec2> = if absolute && watcher.has_mouse {
        Some(Vec2::new(watcher.x, watcher.y))
    } else {
        None
    };
    for event in &pending {
        match event {
            InputEvent::CursorMoved { x, y } if absolute => {
                cursor = Some(Vec2::new(
                    2.0 * x / size.0 as f32 - 1.0,
                    1.0 - 2.0 * y / size.1 as f32,
                ));
                update_regions(world, cursor);
            }
            InputEvent::CursorLeft => {
                cursor = None;
                update_regions(world, None);
            }
            InputEvent::MouseButton { button, pressed } => {
                let Some(name) = button_name(*button) else {
                    continue;
                };
                // make sure the regions are current
                update_regions(world, cursor);
                if *pressed {
                    mouse_press(world, name, cursor, now);
                } else {
                    mouse_release(world, name);
                }
            }
            InputEvent::Key {
                logical,
                code,
                pressed: true,
                repeat,
            } => key_press(world, logical, *code, *repeat, now),
            _ => {}
        }
    }
    update_regions(world, cursor);
}

fn mouse_press(world: &mut World, name: &str, mouse: Option<Vec2>, now: f64) {
    let preferred = world.resource::<PgMouse>().preferred;
    {
        let mut s = world.resource_mut::<PgMouse>();
        if s.buttons_down == 0 {
            s.down_region = preferred;
        }
        s.buttons_down |= mouse_bit(name);
    }
    // a press somewhere else takes the focus away from the entry that has it
    let focused = world.resource::<FocusItem>().0;
    if !focused.is_empty()
        && focused != preferred
        && focused
            .entity()
            .is_some_and(|e| world.get::<item::PgItem>(e).is_some())
    {
        set_focus(world, focused, false);
    }
    if !preferred.is_empty() {
        press_region(world, preferred, name, mouse, now);
    }
}

fn mouse_release(world: &mut World, name: &str) {
    let (down, preferred) = {
        let s = world.resource::<PgMouse>();
        (s.down_region, s.preferred)
    };
    {
        let mut s = world.resource_mut::<PgMouse>();
        s.buttons_down &= !mouse_bit(name);
        if s.buttons_down == 0 {
            s.down_region = NodePath::empty();
        }
    }
    if !down.is_empty()
        && down
            .entity()
            .is_some_and(|e| world.get::<item::PgItem>(e).is_some())
    {
        release_region(world, down, name, down != preferred);
    }
}

fn key_press(world: &mut World, logical: &Key, code: KeyCode, repeat: bool, now: f64) {
    let focused = world.resource::<FocusItem>().0;
    if focused.is_empty()
        || !focused
            .entity()
            .is_some_and(|e| world.get::<item::PgItem>(e).is_some())
        || !matches!(item_of(world, focused).kind, PgKind::Entry(_))
    {
        return;
    }
    let preferred = world.resource::<PgMouse>().preferred;
    let _ = repeat;
    if let Some(name) = key_button_name(code) {
        super::entry::press_key(world, focused, name, focused != preferred, now);
    }
    match logical {
        Key::Character(s) => {
            for c in s.chars() {
                super::entry::keystroke(world, focused, c);
            }
        }
        Key::Space => super::entry::keystroke(world, focused, ' '),
        _ => {}
    }
}
