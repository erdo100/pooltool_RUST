//! Port of pooltool/ani/modes/datatypes.py
//!
//! `Mode`, `BaseMode` and `ModeManager`, plus the helpers every mode shares.
//!
//! | Python | Rust |
//! |---|---|
//! | `Mode` (`StrEnum`) | [`Mode`] |
//! | `BaseMode.default_keymap`, `name`, `keymap` | [`ModeBase`] (the data), [`KeymapHandle`] (the keymap, shared with event handlers and tasks) |
//! | `BaseMode` (ABC) | trait [`BaseMode`] (`enter`, `exit`, `base`) |
//! | `enter(**kwargs)`, `exit(**kwargs)` | [`ModeArgs`]: a small struct per mode, taken out with [`ModeArgs::take`] |
//! | `BaseMode.shared_task` | [`shared_task`] |
//! | `ModeManager` | [`ModeManager`] (the state, registered as a slot of `Global`) and the free functions [`change_mode`], [`end_mode`], [`start_mode`], [`init_modes`], [`update_event_baseline`], [`remove_mode_events`] |
//! | `Global.mode_mgr.modes[Mode.shot].view_only = True` | [`with_mode`] and [`BaseMode::as_any_mut`] |
//!
//! ## Why free functions
//!
//! A mode calls `change_mode` from inside its own tasks and from its own
//! `enter` and `exit` (`cam_load` even reads and writes `last_mode` in `enter`).
//! So the manager's state must stay readable while a mode runs. The modes are
//! therefore taken out of the manager one at a time for the call (like
//! `Ctx::slot_scope` does for a slot), and the manager is never taken out.
//! A nested call that reaches the mode that is currently running (Q-GU12:
//! `ShotMode.exit` changes into `game_over` while `change_mode(aim)` is in
//! progress) finds its slot empty; the state changes are made, the call into
//! the mode is skipped. PREWORK(G12): the real agent checks this against the
//! trace `game_over` of package O03 when G15 lands.
//!
//! ## The keymap
//!
//! Python's keymap is a dict that the mode's event handlers and tasks share
//! through `self`. In Rust the dict lives behind an `Arc<Mutex<..>>`
//! ([`KeymapHandle`]) that the handlers and task closures clone. `reset_action_states`
//! replaces the contents in place, so every clone sees the reset.

use std::any::Any;
use std::sync::{Arc, Mutex};

use pooltool::compat::IndexMap;
use pooltool::error::{Error, Result};
use pooltool::str_enum;

use crate::action::Action;
use crate::panda::Ctx;
use crate::panda::directgui::option_menu::{WITHIN, WITHOUT};
use crate::panda::directgui::widget::{Command, Widget, WidgetOptions};
use crate::panda::messenger;
use crate::panda::task::TaskStatus;
use crate::panda::text::assembler::Alignment;
use crate::tasks;
use crate::utils::gui::{TextOverlay, TextOverlayOptions};
use bevy::math::Vec3;

str_enum! {
    /// `Mode`: the modes of the game (`auto()` values: the lower-case names).
    pub enum Mode {
        aim = "aim",
        ball_in_hand = "ball_in_hand",
        calculate = "calculate",
        call_shot = "call_shot",
        cam_load = "cam_load",
        cam_save = "cam_save",
        game_over = "game_over",
        menu = "menu",
        pick_ball = "pick_ball",
        purgatory = "purgatory",
        shot = "shot",
        stroke = "stroke",
        view = "view",
        none = "none",
    }
}

/// `dict[Action, bool]`, in insertion order.
pub type Keymap = IndexMap<Action, bool>;

/// The keymap of one mode, shared by the mode, its event handlers and its
/// tasks. Cloning the handle shares the keymap.
#[derive(Debug, Clone, Default)]
pub struct KeymapHandle(Arc<Mutex<Keymap>>);

impl KeymapHandle {
    pub fn new(keymap: Keymap) -> Self {
        Self(Arc::new(Mutex::new(keymap)))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Keymap> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `keymap.get(action)`: an action that is not in the keymap is `False`.
    pub fn get(&self, action: Action) -> bool {
        self.lock().get(&action).copied().unwrap_or(false)
    }

    /// `keymap[action]` where Python indexes (a missing key is a `KeyError`).
    pub fn index(&self, action: Action) -> Result<bool> {
        self.lock()
            .get(&action)
            .copied()
            .ok_or_else(|| Error::Key(format!("'{}'", action.value())))
    }

    /// `keymap[action] = state` (`update_keymap`).
    pub fn set(&self, action: Action, state: bool) {
        self.lock().insert(action, state);
    }

    /// A copy of the dict.
    pub fn snapshot(&self) -> Keymap {
        self.lock().clone()
    }

    /// Replaces the contents (`self.keymap = copy.deepcopy(default_keymap)`).
    pub fn replace(&self, keymap: Keymap) {
        *self.lock() = keymap;
    }
}

/// The keyword arguments of `enter` and `exit`: one small struct per mode
/// (port/gui.md section 4), boxed so that the packages of the other modes add
/// theirs without touching this file.
#[derive(Default)]
pub struct ModeArgs(Option<Box<dyn Any + Send + Sync>>);

impl ModeArgs {
    /// `{}`: no keyword arguments.
    pub fn none() -> Self {
        Self(None)
    }

    /// The arguments of one mode.
    pub fn new<T: Any + Send + Sync>(args: T) -> Self {
        Self(Some(Box::new(args)))
    }

    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    /// The arguments as `T`; `None` when there were none (the mode then uses
    /// the defaults of its Python signature) or they are of another type.
    pub fn take<T: Any + Send + Sync>(self) -> Option<T> {
        self.0.and_then(|b| b.downcast::<T>().ok()).map(|b| *b)
    }
}

/// `AimMode.enter(load_prev_cam=False)`, sent by `cam_load` and `cam_save`
/// (`{"load_prev_cam": True}`) when they return to the aim mode. G13 reads it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AimEnter {
    pub load_prev_cam: bool,
}

/// The data every mode has (what `BaseMode.__init__` sets up).
#[derive(Debug, Clone)]
pub struct ModeBase {
    name: Mode,
    default_keymap: Keymap,
    keymap: KeymapHandle,
}

impl ModeBase {
    /// `BaseMode.__init__`: `NotImplementedError` for an empty default keymap or
    /// the name `Mode.none`.
    pub fn new(name: Mode, default_keymap: &[(Action, bool)]) -> Result<Self> {
        if default_keymap.is_empty() {
            return Err(Error::NotImplemented(
                "Subclasses of BaseMode must have non-empty default_keymap".to_string(),
            ));
        }
        if name == Mode::none {
            return Err(Error::NotImplemented(
                "Subclasses of BaseMode must have 'name' attribute".to_string(),
            ));
        }
        let default_keymap: Keymap = default_keymap.iter().copied().collect();
        Ok(Self {
            name,
            keymap: KeymapHandle::new(default_keymap.clone()),
            default_keymap,
        })
    }

    pub fn name(&self) -> Mode {
        self.name
    }

    /// A handle on the keymap, for closures that outlive the call.
    pub fn keymap(&self) -> KeymapHandle {
        self.keymap.clone()
    }

    /// `reset_action_states()`.
    pub fn reset_action_states(&self) {
        self.keymap.replace(self.default_keymap.clone());
    }

    /// `register_keymap_event(keystroke, action_name, action_state)`: an event
    /// that sets one entry of the mode's keymap.
    pub fn register_keymap_event(
        &self,
        ctx: &mut Ctx,
        keystroke: &str,
        action: Action,
        state: bool,
    ) {
        let keymap = self.keymap.clone();
        tasks::register_event(ctx, keystroke, move |_ctx, _args| {
            keymap.set(action, state);
        });
    }
}

/// `BaseMode`. `enter` and `exit` take the keyword arguments of their Python
/// signature as [`ModeArgs`].
pub trait BaseMode: Send + Sync {
    fn base(&self) -> &ModeBase;

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs);

    fn exit(&mut self, ctx: &mut Ctx, args: ModeArgs);

    /// For `with_mode` (Python reads and writes attributes of a mode from
    /// outside: `modes[Mode.shot].view_only = True`).
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Builds a mode (the Python class in `all_modes`). The scene a mode works on
/// is reached through the `Global` slots, not passed in.
/// PREWORK(G12): needs G11: `BaseMode.__init__(scene)`; the modes of G12 need
/// no scene, the real agent adds it to the factories that do.
pub type ModeFactory = fn(&mut Ctx) -> Box<dyn BaseMode>;

/// `ModeManager`: which mode is running and which was before. Register it with
/// `Global::register` (`Global.register_mode_mgr`), then call [`init_modes`].
pub struct ModeManager {
    mode_classes: Vec<(Mode, ModeFactory)>,
    baseline_events: Vec<String>,
    modes: IndexMap<Mode, Option<Box<dyn BaseMode>>>,
    keymaps: IndexMap<Mode, KeymapHandle>,
    /// `last_mode`.
    pub last_mode: Option<Mode>,
    /// `mode_stroked_from`.
    pub mode_stroked_from: Option<Mode>,
    /// `mode`.
    pub mode: Option<Mode>,
    /// How often key `i` (`Action.introspect`) called `pdb.set_trace`; the trace
    /// of O03 counts it (`introspect_calls`). Nothing else happens.
    pub introspect_calls: u32,
    /// True while `shared_task` runs: Panda still finds a task that is
    /// being serviced (even one removed meanwhile), so `tasks.add("shared_task")`
    /// from a mode entered by it adds nothing (trace `cam_load_escape`).
    pub shared_task_running: bool,
}

impl ModeManager {
    /// `ModeManager(mode_classes, scene)`.
    pub fn new(mode_classes: Vec<(Mode, ModeFactory)>) -> Self {
        Self {
            mode_classes,
            baseline_events: Vec::new(),
            modes: IndexMap::new(),
            keymaps: IndexMap::new(),
            last_mode: None,
            mode_stroked_from: None,
            mode: None,
            introspect_calls: 0,
            shared_task_running: false,
        }
    }

    /// The events that stay when a mode ends.
    pub fn baseline_events(&self) -> &[String] {
        &self.baseline_events
    }

    /// Whether `init_modes` built this mode.
    pub fn has_mode(&self, mode: Mode) -> bool {
        self.modes.contains_key(&mode)
    }
}

/// Runs `f` on the manager in `Global`.
///
/// # Panics
///
/// When no `ModeManager` is registered (Python: `Global.mode_mgr` is `None`).
pub fn with_mgr<R>(ctx: &mut Ctx, f: impl FnOnce(&mut ModeManager) -> R) -> R {
    let mut global = ctx.global();
    let mgr = global
        .get_mut::<ModeManager>()
        .expect("Global.mode_mgr has not been registered");
    f(mgr)
}

/// `Global.mode_mgr.mode`.
pub fn current_mode(ctx: &mut Ctx) -> Option<Mode> {
    with_mgr(ctx, |m| m.mode)
}

/// `Global.mode_mgr.last_mode`.
pub fn last_mode(ctx: &mut Ctx) -> Option<Mode> {
    with_mgr(ctx, |m| m.last_mode)
}

/// `init_modes()` (`@require_showbase`): builds every mode with its factory.
pub fn init_modes(ctx: &mut Ctx) {
    let classes = with_mgr(ctx, |m| m.mode_classes.clone());
    let mut modes = IndexMap::new();
    let mut keymaps = IndexMap::new();
    for (name, factory) in classes {
        let mode = factory(ctx);
        keymaps.insert(name, mode.base().keymap());
        modes.insert(name, Some(mode));
    }
    with_mgr(ctx, |m| {
        m.modes = modes;
        m.keymaps = keymaps;
    });
}

/// `update_event_baseline()`: the events listened to now stay when modes change.
pub fn update_event_baseline(ctx: &mut Ctx) {
    let events = ctx.runtime().messenger.get_events();
    with_mgr(ctx, |m| m.baseline_events = events);
}

/// `remove_mode_events()`: stop watching every event that is not in the baseline.
pub fn remove_mode_events(ctx: &mut Ctx) {
    let baseline = with_mgr(ctx, |m| m.baseline_events.clone());
    let events = ctx.runtime().messenger.get_events();
    for event in events {
        if baseline.contains(&event) {
            continue;
        }
        ctx.runtime().messenger.ignore(&event);
    }
}

/// Calls `f` on the mode `mode` with the mode taken out of the manager for the
/// duration. `None` when the mode is not there (nested call, see the module doc).
///
/// # Panics
///
/// `KeyError` of Python's `self.modes[mode]`: the mode was never built.
fn call_mode<R>(
    ctx: &mut Ctx,
    mode: Mode,
    f: impl FnOnce(&mut Ctx, &mut dyn BaseMode) -> R,
) -> Option<R> {
    let slot = with_mgr(ctx, |m| {
        m.modes
            .get_mut(&mode)
            .map(Option::take)
            .unwrap_or_else(|| panic!("KeyError: '{}'", mode.value()))
    });
    let mut boxed = slot?;
    let result = f(ctx, boxed.as_mut());
    with_mgr(ctx, |m| {
        if let Some(slot) = m.modes.get_mut(&mode)
            && slot.is_none()
        {
            *slot = Some(boxed);
        }
    });
    Some(result)
}

/// Runs `f` on the mode `mode` as its concrete type `T`: `None` when the mode
/// is of another type or is running right now.
pub fn with_mode<T: BaseMode + 'static, R>(
    ctx: &mut Ctx,
    mode: Mode,
    f: impl FnOnce(&mut T) -> R,
) -> Option<R> {
    call_mode(ctx, mode, |_ctx, m| {
        m.as_any_mut().downcast_mut::<T>().map(f)
    })
    .flatten()
}

/// `change_mode(mode, exit_kwargs, enter_kwargs)`: `end_mode`, then `start_mode`.
pub fn change_mode(ctx: &mut Ctx, mode: Mode, exit_args: ModeArgs, enter_args: ModeArgs) {
    // Teardown operations for the old mode
    end_mode(ctx, exit_args);

    // Build up operations for the new mode
    start_mode(ctx, mode, enter_args);
}

/// `end_mode(**kwargs)`.
pub fn end_mode(ctx: &mut Ctx, args: ModeArgs) {
    let current = with_mgr(ctx, |m| {
        m.last_mode = m.mode;
        m.mode
    });

    // Stop watching events related to mode
    remove_mode_events(ctx);

    if let Some(current) = current {
        call_mode(ctx, current, |ctx, mode| {
            mode.exit(ctx, args);
            mode.base().reset_action_states();
        });
    }

    with_mgr(ctx, |m| m.mode = None);
}

/// `start_mode(mode, **kwargs)`.
pub fn start_mode(ctx: &mut Ctx, mode: Mode, args: ModeArgs) {
    with_mgr(ctx, |m| m.mode = Some(mode));
    call_mode(ctx, mode, |ctx, m| m.enter(ctx, args));
}

/// `get_keymap()`: the keymap of the current mode (`assert self.mode`).
pub fn get_keymap(ctx: &mut Ctx) -> KeymapHandle {
    with_mgr(ctx, |m| {
        let mode = m.mode.expect("AssertionError");
        m.keymaps
            .get(&mode)
            .cloned()
            .unwrap_or_else(|| panic!("KeyError: '{}'", mode.value()))
    })
}

/// `tasks.add(self.shared_task, "shared_task")` of a mode's `enter`.
///
/// Quirk: when the running `shared_task` itself changes the mode (key `1`,
/// `2`, ...), the old mode's `exit` removes it, but Panda still finds the task
/// being serviced, so the new mode's add is skipped and the new mode has no
/// shared task (trace `cam_load_escape`: escape does nothing in `cam_load`).
pub fn add_shared_task(ctx: &mut Ctx, keymap: KeymapHandle) {
    if with_mgr(ctx, |m| m.shared_task_running) {
        return;
    }
    tasks::add(ctx, "shared_task", move |ctx, _task| {
        shared_task(ctx, &keymap)
    });
}

/// `BaseMode.shared_task`: the actions every mode that adds the task handles.
pub fn shared_task(ctx: &mut Ctx, keymap: &KeymapHandle) -> TaskStatus {
    with_mgr(ctx, |m| m.shared_task_running = true);
    let status = shared_task_body(ctx, keymap);
    with_mgr(ctx, |m| m.shared_task_running = false);
    status
}

fn shared_task_body(ctx: &mut Ctx, keymap: &KeymapHandle) -> TaskStatus {
    if keymap.get(Action::quit) {
        keymap.set(Action::quit, false);
        messenger::send(ctx, "close-scene", &[]);
        change_mode(ctx, Mode::menu, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::introspect) {
        keymap.set(Action::introspect, false);
        // `pdb.set_trace()`: nothing to debug into; the call is only counted.
        with_mgr(ctx, |m| m.introspect_calls += 1);
    } else if keymap.get(Action::show_help) {
        keymap.set(Action::show_help, false);
        messenger::send(ctx, "toggle-help", &[]);
    } else if keymap.get(Action::cam_load) && current_mode(ctx) != Some(Mode::cam_load) {
        change_mode(ctx, Mode::cam_load, ModeArgs::none(), ModeArgs::none());
    }

    if keymap.get(Action::cam_save) && current_mode(ctx) != Some(Mode::cam_save) {
        change_mode(ctx, Mode::cam_save, ModeArgs::none(), ModeArgs::none());
    }

    TaskStatus::Cont
}

// ---------------------------------------------------------------------------
// Overlay (shim)
// ---------------------------------------------------------------------------

/// The properties of one camera slot button of `cam_load` and `cam_save`
/// (`text=(slot, slot, verb, slot)`, `frameColor`, `scale=0.1`, `text_scale=0.6`,
/// `frameSize=(-1.2, 1.2, -1.2, 1.2)`, `setPos((x, 0, 0.25))`).
#[derive(Debug, Clone, PartialEq)]
pub struct SlotButtonSpec {
    pub slot: u32,
    /// The text of the four states (ready, pressed, rollover, disabled).
    pub text: [String; 4],
    pub frame_color: [f32; 4],
    pub x: f32,
}

/// The nine slot buttons of `render_camera_load_buttons` and
/// `render_camera_save_buttons`: `exists(slot)` says whether `save_{slot}` is a
/// stored camera state, `verb_exists` and `verb_new` the third text.
pub fn slot_button_specs(
    exists: impl Fn(u32) -> bool,
    verb_exists: &str,
    verb_new: &str,
) -> Vec<SlotButtonSpec> {
    let mut pos = -1.2_f32;
    let mut specs = Vec::new();
    for slot in 1..10_u32 {
        let found = exists(slot);
        specs.push(SlotButtonSpec {
            slot,
            text: [
                slot.to_string(),
                slot.to_string(),
                (if found { verb_exists } else { verb_new }).to_string(),
                slot.to_string(),
            ],
            frame_color: if found {
                [0.3, 0.6, 0.6, 1.0]
            } else {
                [0.8, 0.8, 0.8, 1.0]
            },
            x: pos,
        });
        pos += 0.3;
    }
    specs
}

/// `autils.TextOverlay` as the modes use it: the real overlay of G05 plus the
/// slot buttons of `cam_load` and `cam_save`.
#[derive(Debug, Clone)]
pub struct Overlay {
    pub title: String,
    pub frame_color: [f32; 4],
    pub title_pos: [f32; 3],
    overlay: TextOverlay,
    visible: bool,
    buttons: Vec<SlotButtonSpec>,
    widgets: Vec<Widget>,
}

impl Overlay {
    /// `TextOverlay(title=..., frame_color=..., title_pos=...)`, hidden.
    pub fn new(ctx: &mut Ctx, title: &str, frame_color: [f32; 4], title_pos: [f32; 3]) -> Self {
        let overlay = TextOverlay::new(
            ctx.world(),
            TextOverlayOptions {
                title: title.to_string(),
                frame_color,
                title_pos: Vec3::from(title_pos),
                ..Default::default()
            },
        );
        Self {
            title: title.to_string(),
            frame_color,
            title_pos,
            overlay,
            visible: false,
            buttons: Vec::new(),
            widgets: Vec::new(),
        }
    }

    pub fn show(&mut self, ctx: &mut Ctx) {
        self.overlay.show(ctx.world());
        self.visible = true;
    }

    pub fn hide(&mut self, ctx: &mut Ctx) {
        self.overlay.hide(ctx.world());
        self.visible = false;
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The real overlay (backdrop, title menu, title).
    pub fn text_overlay(&self) -> &TextOverlay {
        &self.overlay
    }

    /// The widgets of the slot buttons, in slot order.
    pub fn button_widgets(&self) -> &[Widget] {
        &self.widgets
    }

    /// The camera slot buttons: `add_button(text=(slot, slot, verb, slot),
    /// command=lambda: None, scale=0.1, text_scale=0.6, frameSize=..,
    /// frameColor=..)`, `setPos((x, 0, 0.25))`, and the bindings
    /// `button.bind(DGG.WITHIN, update_selection, extraArgs=[slot])` and
    /// `DGG.WITHOUT` (-> `None`); `selection` is what those bindings write.
    ///
    /// `TextOverlay.add_button` places the button at the next free place of the
    /// overlay and the caller moves it with `setPos` at once; only the final
    /// place is visible, so the button is built here in place.
    pub fn add_slot_buttons(
        &mut self,
        ctx: &mut Ctx,
        specs: Vec<SlotButtonSpec>,
        selection: Arc<Mutex<Option<u32>>>,
    ) {
        for spec in &specs {
            let mut o = WidgetOptions::button();
            o.text = Some(spec.text.iter().map(|s| Some(s.clone())).collect());
            let noop: Command = Arc::new(|_, _| {});
            o.command = Some(noop);
            o.text_options.align = Some(Alignment::Center);
            o.text_options.scale = Some((0.6, 0.6));
            o.scale = Some(Vec3::splat(0.1));
            o.frame_size = Some([-1.2, 1.2, -1.2, 1.2]);
            o.frame_color = vec![spec.frame_color];
            o.parent = Some(self.overlay.title_menu.0);
            let button = Widget::new_button(ctx.world(), o);
            button.set_pos(ctx.world(), Vec3::new(spec.x, 0.0, 0.25));

            let slot = spec.slot;
            let within = Arc::clone(&selection);
            button.bind(
                ctx.world(),
                WITHIN,
                Box::new(move |_, _| *lock_selection(&within) = Some(slot)),
            );
            let without = Arc::clone(&selection);
            button.bind(
                ctx.world(),
                WITHOUT,
                Box::new(move |_, _| *lock_selection(&without) = None),
            );
            self.widgets.push(button);
        }
        self.buttons = specs;
    }

    pub fn buttons(&self) -> &[SlotButtonSpec] {
        &self.buttons
    }
}

fn lock_selection(m: &Mutex<Option<u32>>) -> std::sync::MutexGuard<'_, Option<u32>> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_values_are_the_names() {
        assert_eq!(Mode::ALL.len(), 14);
        for mode in Mode::ALL {
            assert_eq!(mode.value(), mode.name());
        }
        assert_eq!(Mode::ALL[0], Mode::aim);
        assert_eq!(Mode::ALL[13], Mode::none);
    }

    #[test]
    fn base_mode_checks_name_and_keymap() {
        assert!(ModeBase::new(Mode::none, &[(Action::quit, false)]).is_err());
        assert!(ModeBase::new(Mode::menu, &[]).is_err());
        let base = ModeBase::new(Mode::menu, &[(Action::quit, false)]).unwrap();
        let km = base.keymap();
        km.set(Action::quit, true);
        assert!(km.get(Action::quit));
        base.reset_action_states();
        assert!(!km.get(Action::quit));
        assert!(!km.get(Action::click), "a missing action reads False");
        assert!(km.index(Action::click).is_err());
    }

    #[test]
    fn slot_buttons_follow_the_python_layout() {
        let specs = slot_button_specs(|s| s == 2, "load", "empty");
        assert_eq!(specs.len(), 9);
        assert_eq!(specs[0].text, ["1", "1", "empty", "1"].map(String::from));
        assert_eq!(specs[1].text[2], "load");
        assert_eq!(specs[1].frame_color, [0.3, 0.6, 0.6, 1.0]);
        assert_eq!(specs[0].frame_color, [0.8, 0.8, 0.8, 1.0]);
        assert!((specs[0].x + 1.2).abs() < 1e-6);
        assert!((specs[8].x - 1.2).abs() < 1e-5);
    }

    #[test]
    fn mode_args_carry_one_type() {
        let args = ModeArgs::new(AimEnter {
            load_prev_cam: true,
        });
        assert!(!args.is_none());
        assert_eq!(
            args.take::<AimEnter>(),
            Some(AimEnter {
                load_prev_cam: true
            })
        );
        assert!(ModeArgs::none().take::<AimEnter>().is_none());
        assert!(ModeArgs::new(1_u8).take::<AimEnter>().is_none());
    }
}
