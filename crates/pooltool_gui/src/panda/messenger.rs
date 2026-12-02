//! No Python original (Panda3D `direct.showbase.Messenger`, `ButtonThrower`).
//!
//! pooltool talks to the messenger through exactly one acceptor, the `ShowBase`
//! object: `Global.base.accept(event, func, args)` (`tasks.register_event`),
//! `Global.base.ignore(event)`, `Global.base.messenger.send(event)` and
//! `Global.base.messenger.get_events()` (the mode manager's event baseline). So
//! the Rust messenger has one handler per event name:
//!
//! * `accept` of an event that already has a handler **replaces** the handler and
//!   keeps the event's place in `get_events()`; `ignore` removes the event, and a
//!   later `accept` puts it at the end (Python dict order).
//! * `send` is synchronous and runs the handler immediately, also when called
//!   from inside another handler or a task. Events without a handler are
//!   dropped silently.
//! * A handler may `ignore` or replace its own event while it runs; the running
//!   handler is not put back in that case (Python's `__dispatch` re-checks the
//!   dictionary after each call). A handler that is sent its own event while it
//!   runs does not run again (Python would recurse; no pooltool code does this).
//!
//! The keyboard and mouse side is Panda's `ButtonThrower` as `ShowBase` sets it
//! up (`port/gui.md` 3.3): every key sends `<name>` on press, `<name>-repeat`
//! on OS key repeat and `<name>-up` on release, with the modifier prefix
//! `shift-`, `control-`, `alt-`, `meta-` (in this order) on press and repeat;
//! up events carry no prefix. The mouse buttons are `mouse1` (left), `mouse2`
//! (middle), `mouse3` (right) with `-up`; a wheel notch sends `wheel_up` or
//! `wheel_down` followed by the same name with `-up`. The left and right
//! modifier keys send their own name (`lshift`) and the generic one (`shift`).
//!
//! Which of these details Panda really does for a window event is verified by the
//! names of `fixtures/gui/g01/keys.json` (button registry of Panda itself); the
//! prefix and `-up` rules are Panda's documented behavior and are not part of
//! that fixture (trace O03 of the oracle checks them in the running game).

use bevy::input::keyboard::{Key, KeyCode};
use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use pooltool::compat::IndexMap;

use super::{Ctx, PandaRuntime};

/// One argument of an event (`messenger.send(event, [args])`).
#[derive(Debug, Clone, PartialEq)]
pub enum EventParam {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

/// An event handler: the extra arguments of `accept` are captured by the
/// closure, the sent arguments arrive as `&[EventParam]`.
pub type Handler = Box<dyn FnMut(&mut Ctx, &[EventParam]) + Send + Sync>;

struct Slot {
    /// Distinguishes a replaced handler from the same one while it runs.
    id: u64,
    persistent: bool,
    handler: Option<Handler>,
}

/// `direct.showbase.Messenger` with the single acceptor `base`.
#[derive(Default)]
pub struct Messenger {
    events: IndexMap<String, Slot>,
    next_id: u64,
}

impl Messenger {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Global.base.accept(event, method, extraArgs)`.
    pub fn accept(&mut self, event: &str, handler: Handler) {
        self.insert(event, handler, true);
    }

    /// `Global.base.acceptOnce(event, method, extraArgs)`.
    pub fn accept_once(&mut self, event: &str, handler: Handler) {
        self.insert(event, handler, false);
    }

    fn insert(&mut self, event: &str, handler: Handler, persistent: bool) {
        self.next_id += 1;
        let slot = Slot {
            id: self.next_id,
            persistent,
            handler: Some(handler),
        };
        // `insert` on an existing key keeps its position, like Python's inner
        // dict assignment under an existing event.
        self.events.insert(event.to_string(), slot);
    }

    /// `Global.base.ignore(event)`: safe to call for an event that is not accepted.
    pub fn ignore(&mut self, event: &str) {
        self.events.shift_remove(event);
    }

    /// `Global.base.ignoreAll()`.
    pub fn ignore_all(&mut self) {
        self.events.clear();
    }

    /// `messenger.get_events()`: the accepted events in the order they were first accepted.
    pub fn get_events(&self) -> Vec<String> {
        self.events.keys().cloned().collect()
    }

    /// `Global.base.isAccepting(event)`.
    pub fn is_accepting(&self, event: &str) -> bool {
        self.events.contains_key(event)
    }

    /// Takes the handler of `event` out for a call (`None`: not accepted, or
    /// the handler is already running).
    fn take(&mut self, event: &str) -> Option<(u64, Handler)> {
        let slot = self.events.get_mut(event)?;
        let handler = slot.handler.take()?;
        let id = slot.id;
        if !slot.persistent {
            self.events.shift_remove(event);
        }
        Some((id, handler))
    }

    /// Puts a handler back after its call unless the event was ignored or
    /// replaced meanwhile.
    fn put_back(&mut self, event: &str, id: u64, handler: Handler) {
        if let Some(slot) = self.events.get_mut(event)
            && slot.id == id
            && slot.handler.is_none()
        {
            slot.handler = Some(handler);
        }
    }
}

/// `Global.base.messenger.send(event, args)`: runs the handler now.
pub fn send(ctx: &mut Ctx, event: &str, args: &[EventParam]) {
    let taken = ctx
        .world()
        .resource_mut::<PandaRuntime>()
        .messenger
        .take(event);
    let Some((id, mut handler)) = taken else {
        return;
    };
    handler(ctx, args);
    ctx.world()
        .resource_mut::<PandaRuntime>()
        .messenger
        .put_back(event, id, handler);
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

/// Panda's name of a keyboard key, from the key code alone (US layout names for
/// the character keys). `a`..`z`, `0`..`9` and the punctuation keys are the
/// character, the others are Panda's button names.
pub fn key_code_name(code: KeyCode) -> Option<&'static str> {
    use KeyCode::*;
    Some(match code {
        KeyA => "a",
        KeyB => "b",
        KeyC => "c",
        KeyD => "d",
        KeyE => "e",
        KeyF => "f",
        KeyG => "g",
        KeyH => "h",
        KeyI => "i",
        KeyJ => "j",
        KeyK => "k",
        KeyL => "l",
        KeyM => "m",
        KeyN => "n",
        KeyO => "o",
        KeyP => "p",
        KeyQ => "q",
        KeyR => "r",
        KeyS => "s",
        KeyT => "t",
        KeyU => "u",
        KeyV => "v",
        KeyW => "w",
        KeyX => "x",
        KeyY => "y",
        KeyZ => "z",
        Digit0 => "0",
        Digit1 => "1",
        Digit2 => "2",
        Digit3 => "3",
        Digit4 => "4",
        Digit5 => "5",
        Digit6 => "6",
        Digit7 => "7",
        Digit8 => "8",
        Digit9 => "9",
        Minus => "-",
        Equal => "=",
        BracketLeft => "[",
        BracketRight => "]",
        Backslash => "\\",
        Semicolon => ";",
        Quote => "'",
        Comma => ",",
        Period => ".",
        Slash => "/",
        Backquote => "`",
        Escape => "escape",
        Space => "space",
        Enter => "enter",
        Tab => "tab",
        Backspace => "backspace",
        Delete => "delete",
        Insert => "insert",
        Home => "home",
        End => "end",
        PageUp => "page_up",
        PageDown => "page_down",
        ArrowLeft => "arrow_left",
        ArrowRight => "arrow_right",
        ArrowUp => "arrow_up",
        ArrowDown => "arrow_down",
        CapsLock => "caps_lock",
        NumLock => "num_lock",
        ScrollLock => "scroll_lock",
        ShiftLeft => "lshift",
        ShiftRight => "rshift",
        ControlLeft => "lcontrol",
        ControlRight => "rcontrol",
        AltLeft => "lalt",
        AltRight => "ralt",
        SuperLeft => "lmeta",
        SuperRight => "rmeta",
        F1 => "f1",
        F2 => "f2",
        F3 => "f3",
        F4 => "f4",
        F5 => "f5",
        F6 => "f6",
        F7 => "f7",
        F8 => "f8",
        F9 => "f9",
        F10 => "f10",
        F11 => "f11",
        F12 => "f12",
        _ => return None,
    })
}

/// The generic name (`shift`) Panda also throws for a left or right modifier key.
pub fn modifier_alias(name: &str) -> Option<&'static str> {
    match name {
        "lshift" | "rshift" => Some("shift"),
        "lcontrol" | "rcontrol" => Some("control"),
        "lalt" | "ralt" => Some("alt"),
        "lmeta" | "rmeta" => Some("meta"),
        _ => None,
    }
}

/// The button names of one key event: the key's own name and, for a modifier
/// key, the generic name. Characters come from the layout (`logical`), so on a
/// German keyboard the key that types `z` is `z`; everything else comes from
/// the physical key.
pub fn button_names(logical: &Key, code: KeyCode) -> Vec<String> {
    let mut names = Vec::new();
    let character = match logical {
        Key::Character(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii() => Some(c.to_ascii_lowercase().to_string()),
                _ => None,
            }
        }
        _ => None,
    };
    if let Some(c) = character {
        names.push(c);
    } else if let Some(name) = key_code_name(code) {
        names.push(name.to_string());
        if let Some(alias) = modifier_alias(name) {
            names.push(alias.to_string());
        }
    }
    names
}

/// Panda's name of a mouse button (`mouse1` is the left button).
pub fn mouse_button_name(button: MouseButton) -> Option<&'static str> {
    match button {
        MouseButton::Left => Some("mouse1"),
        MouseButton::Middle => Some("mouse2"),
        MouseButton::Right => Some("mouse3"),
        _ => None,
    }
}

/// `ModifierButtons` of `ShowBase`: shift, control, alt, meta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: u8,
    pub control: u8,
    pub alt: u8,
    pub meta: u8,
}

impl Modifiers {
    /// `ModifierButtons.get_prefix()`: `shift-control-alt-meta-` for the held ones.
    pub fn prefix(&self) -> String {
        let mut prefix = String::new();
        for (count, name) in [
            (self.shift, "shift-"),
            (self.control, "control-"),
            (self.alt, "alt-"),
            (self.meta, "meta-"),
        ] {
            if count > 0 {
                prefix.push_str(name);
            }
        }
        prefix
    }

    fn counter(&mut self, alias: &str) -> Option<&mut u8> {
        match alias {
            "shift" => Some(&mut self.shift),
            "control" => Some(&mut self.control),
            "alt" => Some(&mut self.alt),
            "meta" => Some(&mut self.meta),
            _ => None,
        }
    }
}

/// A raw input occurrence collected from Bevy (or injected by a test), before
/// it becomes Panda events at the `dataLoop` step of the frame.
#[derive(Debug, Clone)]
pub enum InputEvent {
    Key {
        logical: Key,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
    },
    MouseButton {
        button: MouseButton,
        pressed: bool,
    },
    /// Positive: wheel up (away from the user).
    Wheel {
        y: f32,
    },
    /// Cursor position in pixels from the top-left corner of the window.
    CursorMoved {
        x: f32,
        y: f32,
    },
    CursorLeft,
    CursorEntered,
    /// Raw device motion in pixels (right, down), used in relative mouse mode.
    MouseMotion {
        dx: f32,
        dy: f32,
    },
    /// The window gained or lost the focus.
    Focus(bool),
    /// The window changed size (pixels).
    Resized {
        width: u32,
        height: u32,
    },
}

/// The events that Panda's C++ side queued and the `eventManager` task will
/// dispatch, and the raw input that has not been turned into events yet.
#[derive(Default)]
pub struct PandaInput {
    /// Filled by the Bevy systems of `window.rs` (or by tests), drained by `process_input`.
    pub pending: Vec<InputEvent>,
    /// Events thrown by `process_input`, in order, drained by the event manager.
    pub(crate) queue: Vec<(String, Vec<EventParam>)>,
    pub modifiers: Modifiers,
}

impl PandaInput {
    /// Queues a raw input occurrence (it is handled at the next `dataLoop`).
    pub fn push(&mut self, event: InputEvent) {
        self.pending.push(event);
    }

    /// Queues an already named event for the next `eventManager` step (Panda's
    /// `messenger.send(..., taskChain)` and C++ `throw_event`).
    pub fn throw_event(&mut self, name: &str, args: Vec<EventParam>) {
        self.queue.push((name.to_string(), args));
    }

    /// Turns one raw key, mouse button or wheel occurrence into Panda events
    /// (the other kinds are handled by `window::data_loop`).
    pub(crate) fn convert_event(&mut self, event: &InputEvent) {
        match event {
            InputEvent::Key {
                logical,
                code,
                pressed,
                repeat,
            } => {
                let names = button_names(logical, *code);
                // The prefix of the modifiers held before this key changes anything.
                let prefix = self.modifiers.prefix();
                for name in &names {
                    if *pressed {
                        let suffix = if *repeat { "-repeat" } else { "" };
                        self.throw_event(&format!("{prefix}{name}{suffix}"), Vec::new());
                    } else {
                        self.throw_event(&format!("{name}-up"), Vec::new());
                    }
                }
                // Left and right keys both map onto the one generic modifier;
                // count presses (not repeats) so that releasing one of two held
                // shift keys keeps the modifier on.
                if let Some(alias) = names.first().and_then(|own| modifier_alias(own))
                    && let Some(counter) = self.modifiers.counter(alias)
                {
                    if *pressed && !*repeat {
                        *counter = counter.saturating_add(1);
                    } else if !*pressed {
                        *counter = counter.saturating_sub(1);
                    }
                }
            }
            InputEvent::MouseButton { button, pressed } => {
                if let Some(name) = mouse_button_name(*button) {
                    let prefix = self.modifiers.prefix();
                    if *pressed {
                        self.throw_event(&format!("{prefix}{name}"), Vec::new());
                    } else {
                        self.throw_event(&format!("{name}-up"), Vec::new());
                    }
                }
            }
            InputEvent::Wheel { y } => {
                if *y != 0.0 {
                    let name = if *y > 0.0 { "wheel_up" } else { "wheel_down" };
                    let prefix = self.modifiers.prefix();
                    self.throw_event(&format!("{prefix}{name}"), Vec::new());
                    self.throw_event(&format!("{name}-up"), Vec::new());
                }
            }
            _ => {}
        }
    }
}

/// The `eventManager` task: sends every event the `dataLoop` queued.
pub(crate) fn event_manager(ctx: &mut Ctx) {
    loop {
        let events = std::mem::take(&mut ctx.world().resource_mut::<PandaRuntime>().input.queue);
        if events.is_empty() {
            break;
        }
        for (name, args) in events {
            send(ctx, &name, &args);
        }
    }
}
