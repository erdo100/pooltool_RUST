//! No Python original (Panda3D `direct/gui/DirectGuiBase.py`, `DirectFrame.py`, `DirectLabel.py`)
//!
//! `DirectGuiWidget`, `DirectFrame` and `DirectLabel`: a [`PgItem`] node with
//! `num_states` state nodes, a frame style per state, and the three kinds of
//! content a frame can hold per state, as components of the state node:
//!
//! | option | component | sort under the state node |
//! |---|---|---|
//! | the frame style | the frame geometry | 0 |
//! | `image` | `OnscreenImage` (`image0`...) | 10 |
//! | `geom` | a copy of a node path (`geom0`...) | 20 |
//! | `text` | `OnscreenText` (`text0`...) | 30 |
//!
//! Python configures a widget through keyword options and calls the handler of
//! every option once at the end of the constructor, with a flag (`fInit`) that
//! keeps the frame from being recomputed meanwhile. Here the options are a
//! struct ([`WidgetOptions`]); [`Widget::create`] applies them in that order,
//! and the frame is computed once at the end: from `frameSize` as given (no
//! border added), or from the tight bounds of the components of state 0 plus
//! `pad`, plus the border width of the relief.
//!
//! **What Panda does and a port must repeat.** The bounds of a widget are the
//! tight bounds of its state-0 node *including whatever frame geometry exists
//! at that moment*; Panda generates a frame when the node is drawn or when
//! `getStateDef` asks, and removes it whenever the frame or the style changes,
//! so a hidden widget has none (`DirectOptionMenu.showPopupMenu` reads bounds
//! of a popup that never was drawn). `ll` and `ur` of `getBounds` also persist:
//! when the node has no geometry, the previous values are used again.

use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::*;

use super::copy::copy_to;
use super::frame_style::{FrameStyle, FrameType};
use super::item::{
    self, PgFrameGeom, PgItem, PgKind, S_INACTIVE, get_state_def, new_item, set_active,
    set_frame_style,
};
use crate::panda::gui2d::{
    ImageSource, OnscreenImage, OnscreenImageOptions, OnscreenText, OnscreenTextOptions,
};
use crate::panda::messenger::{EventParam, Handler};
use crate::panda::text::{Alignment, FontId};
use crate::panda::{Ctx, NodePath, PandaRuntime};

/// `DGG.TEXT_SORT_INDEX` and friends.
pub const IMAGE_SORT_INDEX: i32 = 10;
pub const GEOM_SORT_INDEX: i32 = 20;
pub const TEXT_SORT_INDEX: i32 = 30;

/// A widget command: `command(*extraArgs)` (the extra arguments of a button
/// come last; an option menu or entry passes its value first).
pub type Command = Arc<dyn Fn(&mut Ctx, &[EventParam]) + Send + Sync>;

/// The classes of widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetClass {
    Frame,
    Label,
    Button,
    OptionMenu,
    CheckButton,
    Entry,
    ScrolledFrame,
    ScrollBar,
}

impl WidgetClass {
    /// The Python class name (the name of the node).
    pub fn name(self) -> &'static str {
        match self {
            Self::Frame => "DirectFrame",
            Self::Label => "DirectLabel",
            Self::Button => "DirectButton",
            Self::OptionMenu => "DirectOptionMenu",
            Self::CheckButton => "DirectCheckButton",
            Self::Entry => "DirectEntry",
            Self::ScrolledFrame => "DirectScrolledFrame",
            Self::ScrollBar => "DirectScrollBar",
        }
    }
}

/// `relief`: `DGG.FLAT`, `DGG.RAISED`, ... or `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relief {
    None,
    Flat,
    Raised,
    Sunken,
    Groove,
    Ridge,
    TextureBorder,
}

impl Relief {
    pub fn frame_type(self) -> FrameType {
        match self {
            Self::None => FrameType::None,
            Self::Flat => FrameType::Flat,
            Self::Raised => FrameType::BevelOut,
            Self::Sunken => FrameType::BevelIn,
            Self::Groove => FrameType::Groove,
            Self::Ridge => FrameType::Ridge,
            Self::TextureBorder => FrameType::TextureBorder,
        }
    }
}

/// The `text_*` options of a widget (they apply to every `OnscreenText` component).
#[derive(Debug, Clone, Default)]
pub struct TextOptions {
    pub fg: Option<[f32; 4]>,
    pub bg: Option<[f32; 4]>,
    pub shadow: Option<[f32; 4]>,
    pub font: Option<FontId>,
    pub align: Option<Alignment>,
    /// `text_scale`; the default of a component is 1 (DirectFrame passes `scale=1`).
    pub scale: Option<(f32, f32)>,
    pub pos: Option<(f32, f32)>,
    pub wordwrap: Option<f32>,
}

/// What an image or geom component shows.
#[derive(Debug, Clone)]
pub enum GuiImage {
    File(PathBuf),
    Node(NodePath),
}

/// The options every widget has (keyword arguments of the Python constructors).
/// `WidgetOptions::frame()`, `::label()`, `::button()` give the defaults of the
/// classes.
#[derive(Clone)]
pub struct WidgetOptions {
    pub parent: Option<NodePath>,
    pub pos: Option<Vec3>,
    pub hpr: Option<Vec3>,
    pub scale: Option<Vec3>,
    pub color: Option<Vec4>,
    pub sort_order: i32,
    /// `state`: `true` is `NORMAL`, `false` is `DISABLED`.
    pub state_normal: bool,
    pub num_states: usize,
    pub relief: Relief,
    pub inverted_frames: Vec<usize>,
    pub border_width: (f32, f32),
    pub border_uv_width: (f32, f32),
    pub frame_size: Option<[f32; 4]>,
    /// One color per state; the last one repeats.
    pub frame_color: Vec<[f32; 4]>,
    pub frame_texture: Option<Handle<Image>>,
    pub frame_visible_scale: (f32, f32),
    pub pad: (f32, f32),
    /// One string per state (a single one is used for every state); `None`: no text.
    pub text: Option<Vec<Option<String>>>,
    pub text_may_change: bool,
    pub text_options: TextOptions,
    pub geom: Option<Vec<Option<NodePath>>>,
    pub image: Option<Vec<Option<GuiImage>>>,
    pub image_scale: Option<Vec3>,
    pub image_pos: Option<Vec3>,
    pub image_color: Option<Vec4>,
    /// `command` and `extraArgs` of buttons, option menus and entries.
    pub command: Option<Command>,
    pub extra_args: Vec<EventParam>,
    /// `pressEffect` of buttons.
    pub press_effect: bool,
}

impl WidgetOptions {
    /// `DirectFrame(...)`: disabled, flat, one state.
    pub fn frame() -> Self {
        Self {
            parent: None,
            pos: None,
            hpr: None,
            scale: None,
            color: None,
            sort_order: 0,
            state_normal: false,
            num_states: 1,
            relief: Relief::Flat,
            inverted_frames: Vec::new(),
            border_width: (0.1, 0.1),
            border_uv_width: (0.1, 0.1),
            frame_size: None,
            frame_color: vec![[0.8, 0.8, 0.8, 1.0]],
            frame_texture: None,
            frame_visible_scale: (1.0, 1.0),
            pad: (0.0, 0.0),
            text: None,
            text_may_change: true,
            text_options: TextOptions::default(),
            geom: None,
            image: None,
            image_scale: None,
            image_pos: None,
            image_color: None,
            command: None,
            extra_args: Vec::new(),
            press_effect: true,
        }
    }

    /// `DirectLabel(...)`: like a frame.
    pub fn label() -> Self {
        Self::frame()
    }

    /// `DirectButton(...)`: normal, raised, four states, the second one inverted.
    pub fn button() -> Self {
        Self {
            state_normal: true,
            num_states: 4,
            relief: Relief::Raised,
            inverted_frames: vec![1],
            ..Self::frame()
        }
    }

    /// `text=...` for every state.
    pub fn with_text(mut self, text: &str) -> Self {
        self.text = Some(vec![Some(text.to_string())]);
        self
    }

    /// `text=(a, b, c, d)`: one string per state.
    pub fn with_state_texts(mut self, texts: &[&str]) -> Self {
        self.text = Some(texts.iter().map(|t| Some((*t).to_string())).collect());
        self
    }
}

/// Class specific data.
#[derive(Clone, Default)]
pub enum Extra {
    #[default]
    None,
    OptionMenu(Box<super::option_menu::OptionMenuData>),
    CheckButton(Box<super::check_button::CheckButtonData>),
    Entry(Box<super::entry::EntryCommands>),
    ScrolledFrame(Box<super::scroll::ScrolledFrameData>),
    ScrollBar(Box<super::scroll::ScrollBarData>),
}

/// The Python object behind a widget node.
#[derive(Component, Clone)]
pub struct GuiWidget {
    pub class: WidgetClass,
    pub num_states: usize,
    /// `stateNodePath`: the state roots (the second one of a button with press
    /// effect is the `pressEffect` node below its root).
    pub state_nodes: Vec<NodePath>,
    pub frame_styles: Vec<FrameStyle>,
    pub opts: WidgetOptions,
    /// `self.bounds`.
    pub bounds: [f32; 4],
    pub ll: Vec3,
    pub ur: Vec3,
    pub texts: Vec<Option<OnscreenText>>,
    pub geoms: Vec<Option<NodePath>>,
    pub images: Vec<Option<NodePath>>,
    pub f_init: bool,
    pub extra: Extra,
}

/// A DirectGui widget: the node path of its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Widget(pub NodePath);

impl std::ops::Deref for Widget {
    type Target = NodePath;
    fn deref(&self) -> &NodePath {
        &self.0
    }
}

pub fn widget(world: &World, np: NodePath) -> &GuiWidget {
    np.entity()
        .and_then(|e| world.get::<GuiWidget>(e))
        .expect("a DirectGui widget")
}

pub fn widget_mut(world: &mut World, np: NodePath) -> Mut<'_, GuiWidget> {
    np.entity()
        .and_then(|e| world.get_mut::<GuiWidget>(e))
        .expect("a DirectGui widget")
}

pub fn is_widget(world: &World, np: NodePath) -> bool {
    np.entity()
        .is_some_and(|e| world.get::<GuiWidget>(e).is_some())
}

fn frame_type_has_border(t: FrameType) -> bool {
    !matches!(t, FrameType::None | FrameType::Flat)
}

impl Widget {
    /// The common constructor: `DirectGuiWidget.__init__` and `DirectFrame.__init__`
    /// with the options of the class.
    pub fn create(
        world: &mut World,
        class: WidgetClass,
        kind: PgKind,
        options: WidgetOptions,
        extra: Extra,
    ) -> Widget {
        let widget = Self::create_base(world, class, kind, options, extra);
        widget.apply_options(world);
        widget
    }

    /// The part of the constructor that runs before the option handlers:
    /// the node, its state definitions and (for buttons) the press effect node.
    pub fn create_base(
        world: &mut World,
        class: WidgetClass,
        kind: PgKind,
        options: WidgetOptions,
        extra: Extra,
    ) -> Widget {
        let parent = options
            .parent
            .unwrap_or_else(|| world.resource::<crate::globals::Global>().aspect2d);
        let np = new_item(world, parent, class.name(), options.sort_order, kind);
        if let Some(pos) = options.pos {
            np.set_pos(world, pos);
        }
        if let Some(hpr) = options.hpr {
            np.set_hpr(world, hpr);
        }
        if let Some(scale) = options.scale {
            np.set_scale(world, scale);
        }
        if let Some(color) = options.color {
            np.set_color(world, color);
        }
        {
            // the item reports itself through the mouse regions
            let mut it = item::item_mut(world, np);
            it.suppress_mouse = true;
        }
        // stateNodePath
        let num_states = options.num_states;
        let mut state_nodes = Vec::new();
        for i in 0..num_states {
            state_nodes.push(get_state_def(world, np, i));
        }
        // press effect: state 1 gets a node below its root
        if class_has_press_effect(class, &options) {
            let root = state_nodes[1];
            let pe = root.attach_new_node(world, "pressEffect");
            world
                .entity_mut(pe.entity().expect("node"))
                .insert(crate::panda::gui2d::ChildSort(1));
            state_nodes[1] = pe;
        }
        let w = GuiWidget {
            class,
            num_states,
            state_nodes,
            frame_styles: vec![FrameStyle::default(); num_states],
            opts: options,
            bounds: [0.0; 4],
            ll: Vec3::ZERO,
            ur: Vec3::ZERO,
            texts: vec![None; num_states],
            geoms: vec![None; num_states],
            images: vec![None; num_states],
            f_init: true,
            extra,
        };
        if let Some(e) = np.entity() {
            world.entity_mut(e).insert(w);
        }
        Widget(np)
    }

    /// The option handlers of `initialiseoptions`: state, the frame style
    /// options, then image, geom and text, in that order.
    pub fn apply_options(&self, world: &mut World) {
        let np = self.0;
        let opts = widget(world, np).opts.clone();
        apply_state(world, np, &opts);
        self.reinit_images(world);
        self.reinit_geoms(world);
        self.reinit_texts(world);
        {
            let mut w = widget_mut(world, np);
            apply_frame_style_options(&mut w);
        }
        // the `frameSize` handler runs once here and once more after `fInit` is
        // cleared (`resetFrameSize`); the second call finds the same frame
        self.set_frame_size(world, false);
    }

    /// The end of `__init__`: `frameInitialiseFunc` (the frame styles go to the
    /// item, the frame is computed when `frameSize` was not given) and `fInit = 0`.
    pub fn finish(self, world: &mut World) -> Widget {
        let np = self.0;
        if let Some(fs) = widget(world, np).opts.frame_size {
            set_frame_to_user_size(world, np, fs);
        }
        widget_mut(world, np).f_init = false;
        self.update_frame_style(world);
        if widget(world, np).opts.frame_size.is_none() {
            self.reset_frame_size(world);
        }
        self
    }

    /// `DirectFrame(**options)`.
    pub fn new_frame(world: &mut World, options: WidgetOptions) -> Widget {
        Self::create(
            world,
            WidgetClass::Frame,
            PgKind::Item,
            options,
            Extra::None,
        )
        .finish(world)
    }

    /// `DirectLabel(**options)`.
    pub fn new_label(world: &mut World, options: WidgetOptions) -> Widget {
        Self::create(
            world,
            WidgetClass::Label,
            PgKind::Item,
            options,
            Extra::None,
        )
        .finish(world)
    }

    // -- frame -----------------------------------------------------------

    /// `updateFrameStyle()`: hands the frame styles to the item.
    pub fn update_frame_style(&self, world: &mut World) {
        if widget(world, self.0).f_init {
            return;
        }
        let styles = widget(world, self.0).frame_styles.clone();
        for (i, s) in styles.into_iter().enumerate() {
            set_frame_style(world, self.0, i, s);
        }
    }

    /// `resetFrameSize()`.
    pub fn reset_frame_size(&self, world: &mut World) {
        if !widget(world, self.0).f_init {
            self.set_frame_size(world, true);
        }
    }

    /// `setFrameSize(fClearFrame)`.
    pub fn set_frame_size(&self, world: &mut World, clear_frame: bool) {
        match widget(world, self.0).class {
            WidgetClass::CheckButton => {
                super::check_button::set_frame_size(world, self.0, clear_frame)
            }
            _ => generic_set_frame_size(world, self.0, clear_frame),
        }
    }

    /// `getBounds(state)`.
    pub fn get_bounds(&self, world: &mut World, state: usize) -> [f32; 4] {
        get_bounds(world, self.0, state)
    }

    /// `getWidth()`.
    pub fn get_width(&self, world: &World) -> f32 {
        let b = widget(world, self.0).bounds;
        b[1] - b[0]
    }

    /// `getHeight()`.
    pub fn get_height(&self, world: &World) -> f32 {
        let b = widget(world, self.0).bounds;
        b[3] - b[2]
    }

    /// `['frameSize'] = ...` (`None` is Python's `None`).
    pub fn set_frame_size_option(&self, world: &mut World, size: Option<[f32; 4]>) {
        widget_mut(world, self.0).opts.frame_size = size;
        match size {
            Some(fs) => set_frame_to_user_size(world, self.0, fs),
            None => self.set_frame_size(world, false),
        }
    }

    /// `['frameColor'] = ...`: one color for all states, or one per state.
    pub fn set_frame_color(&self, world: &mut World, colors: &[[f32; 4]]) {
        let n = widget(world, self.0).num_states;
        {
            let mut w = widget_mut(world, self.0);
            w.opts.frame_color = colors.to_vec();
            for i in 0..n {
                let c = colors.get(i).or(colors.last()).copied().unwrap_or([1.0; 4]);
                w.frame_styles[i].color = c;
            }
        }
        self.update_frame_style(world);
    }

    /// `['relief'] = ...`.
    pub fn set_relief(&self, world: &mut World, relief: Relief) {
        {
            let mut w = widget_mut(world, self.0);
            w.opts.relief = relief;
            apply_relief(&mut w);
        }
        self.update_frame_style(world);
    }

    /// `['borderWidth'] = ...`.
    pub fn set_border_width(&self, world: &mut World, width: (f32, f32)) {
        {
            let mut w = widget_mut(world, self.0);
            w.opts.border_width = width;
            for s in &mut w.frame_styles {
                s.width = [width.0, width.1];
            }
        }
        self.update_frame_style(world);
    }

    /// `['pad'] = ...`.
    pub fn set_pad(&self, world: &mut World, pad: (f32, f32)) {
        widget_mut(world, self.0).opts.pad = pad;
        self.reset_frame_size(world);
    }

    /// `getFrameType(state)`.
    pub fn get_frame_type(&self, world: &World, state: usize) -> FrameType {
        widget(world, self.0).frame_styles[state].ty
    }

    /// `['state'] = ...`: normal or disabled.
    pub fn set_state(&self, world: &mut World, normal: bool) {
        widget_mut(world, self.0).opts.state_normal = normal;
        set_active(world, self.0, normal);
    }

    // -- components ------------------------------------------------------

    /// `setText(text)` / `['text'] = ...`: one string for all states, or one per state.
    pub fn set_text(&self, world: &mut World, text: Option<Vec<Option<String>>>) {
        widget_mut(world, self.0).opts.text = text;
        self.reinit_texts(world);
    }

    /// `['text'] = 'string'`.
    pub fn set_text_str(&self, world: &mut World, text: &str) {
        self.set_text(world, Some(vec![Some(text.to_string())]));
    }

    /// The text of a state's component (`self['text']` of a state).
    pub fn get_text(&self, world: &World, state: usize) -> Option<String> {
        widget(world, self.0).texts[state].map(|t| t.get_text(world))
    }

    /// `['text_scale'] = ...`: every text component.
    pub fn set_text_scale(&self, world: &mut World, scale: (f32, f32)) {
        widget_mut(world, self.0).opts.text_options.scale = Some(scale);
        let texts: Vec<OnscreenText> = widget(world, self.0)
            .texts
            .iter()
            .flatten()
            .copied()
            .collect();
        for t in texts {
            t.set_text_scale(world, scale.0, scale.1);
        }
    }

    /// `['text_pos'] = ...`.
    pub fn set_text_pos(&self, world: &mut World, pos: (f32, f32)) {
        widget_mut(world, self.0).opts.text_options.pos = Some(pos);
        let texts: Vec<OnscreenText> = widget(world, self.0)
            .texts
            .iter()
            .flatten()
            .copied()
            .collect();
        for t in texts {
            t.set_text_pos(world, pos.0, pos.1);
        }
    }

    /// `__reinitComponent("text", ...)`.
    pub fn reinit_texts(&self, world: &mut World) {
        let np = self.0;
        let (num, text, o, nodes) = {
            let w = widget(world, np);
            (
                w.num_states,
                w.opts.text.clone(),
                w.opts.text_options.clone(),
                w.state_nodes.clone(),
            )
        };
        let states: Vec<Option<String>> = match text {
            None => vec![None; num],
            Some(v) => (0..num)
                .map(|c| v.get(c).or(v.last()).cloned().unwrap_or(None))
                .collect(),
        };
        let may_change = widget(world, np).opts.text_may_change;
        for (c, state) in states.into_iter().enumerate() {
            let existing = widget(world, np).texts[c];
            match (existing, state) {
                (Some(t), None) => {
                    t.destroy(world);
                    widget_mut(world, np).texts[c] = None;
                }
                (Some(t), Some(s)) => t.set_text(world, &s),
                (None, None) => {}
                (None, Some(s)) => {
                    let t = OnscreenText::new(
                        world,
                        OnscreenTextOptions {
                            text: s,
                            scale: Some(o.scale.unwrap_or((1.0, 1.0))),
                            fg: o.fg,
                            bg: o.bg,
                            shadow: o.shadow,
                            font: o.font,
                            align: o.align,
                            pos: o.pos.unwrap_or((0.0, 0.0)),
                            wordwrap: o.wordwrap,
                            parent: Some(nodes[c]),
                            sort: TEXT_SORT_INDEX,
                            may_change,
                            ..Default::default()
                        },
                    );
                    widget_mut(world, np).texts[c] = Some(t);
                }
            }
        }
    }

    /// `__reinitComponent("geom", ...)`.
    pub fn reinit_geoms(&self, world: &mut World) {
        let np = self.0;
        let (num, geom, nodes) = {
            let w = widget(world, np);
            (w.num_states, w.opts.geom.clone(), w.state_nodes.clone())
        };
        let states: Vec<Option<NodePath>> = match geom {
            None => vec![None; num],
            Some(v) => (0..num)
                .map(|c| v.get(c).or(v.last()).cloned().unwrap_or(None))
                .collect(),
        };
        for (c, state) in states.into_iter().enumerate() {
            let existing = widget(world, np).geoms[c];
            if let Some(g) = existing {
                g.remove_node(world);
                widget_mut(world, np).geoms[c] = None;
            }
            if let Some(src) = state {
                let g = copy_to(world, src, nodes[c], GEOM_SORT_INDEX);
                g.set_scale_all(world, 1.0);
                widget_mut(world, np).geoms[c] = Some(g);
            }
        }
    }

    /// `__reinitComponent("image", ...)`.
    pub fn reinit_images(&self, world: &mut World) {
        let np = self.0;
        let (num, image, nodes, scale, pos, color) = {
            let w = widget(world, np);
            (
                w.num_states,
                w.opts.image.clone(),
                w.state_nodes.clone(),
                w.opts.image_scale,
                w.opts.image_pos,
                w.opts.image_color,
            )
        };
        let states: Vec<Option<GuiImage>> = match image {
            None => vec![None; num],
            Some(v) => (0..num)
                .map(|c| v.get(c).or(v.last()).cloned().unwrap_or(None))
                .collect(),
        };
        for (c, state) in states.into_iter().enumerate() {
            let existing = widget(world, np).images[c];
            if let Some(g) = existing {
                g.remove_node(world);
                widget_mut(world, np).images[c] = None;
            }
            let Some(src) = state else { continue };
            let node = match src {
                GuiImage::File(path) => {
                    OnscreenImage::new(
                        world,
                        ImageSource::File(path.clone()),
                        OnscreenImageOptions {
                            scale: Some(scale.unwrap_or(Vec3::ONE)),
                            pos,
                            color: color.map(|c| c.to_array()),
                            parent: Some(nodes[c]),
                            sort: IMAGE_SORT_INDEX,
                            ..Default::default()
                        },
                    )
                    .unwrap_or_else(|e| panic!("OnscreenImage: {e}"))
                    .np
                }
                GuiImage::Node(n) => {
                    let g = copy_to(world, n, nodes[c], IMAGE_SORT_INDEX);
                    g.set_scale(world, scale.unwrap_or(Vec3::ONE));
                    if let Some(p) = pos {
                        g.set_pos(world, p);
                    }
                    if let Some(col) = color {
                        g.set_color(world, col);
                    }
                    g
                }
            };
            widget_mut(world, np).images[c] = Some(node);
        }
    }

    // -- events ------------------------------------------------------------

    /// `bind(event, command)`: accepts `event + guiId`.
    pub fn bind(&self, world: &mut World, prefix: &str, handler: Handler) {
        let name = item::item(world, self.0).event(prefix);
        world
            .resource_mut::<PandaRuntime>()
            .messenger
            .accept(&name, handler);
    }

    /// `unbind(event)`.
    pub fn unbind(&self, world: &mut World, prefix: &str) {
        let name = item::item(world, self.0).event(prefix);
        world.resource_mut::<PandaRuntime>().messenger.ignore(&name);
    }

    /// `destroy()`: ignores the events of the widget and its children, removes the node.
    pub fn destroy(&self, world: &mut World) {
        destroy_widget(world, self.0);
    }
}

/// The events of the item and everything below it are ignored, and the node is removed.
pub fn destroy_widget(world: &mut World, np: NodePath) {
    let mut stack = vec![np];
    let mut ids = Vec::new();
    while let Some(n) = stack.pop() {
        if let Some(it) = item::try_item(world, n) {
            ids.push(it.id.clone());
        }
        stack.extend(n.get_children(world));
    }
    for id in ids {
        let names: Vec<String> = world
            .resource::<PandaRuntime>()
            .messenger
            .get_events()
            .into_iter()
            .filter(|e| e.ends_with(&format!("-{id}")))
            .collect();
        for n in names {
            world.resource_mut::<PandaRuntime>().messenger.ignore(&n);
        }
    }
    np.remove_node(world);
}

fn class_has_press_effect(class: WidgetClass, o: &WidgetOptions) -> bool {
    matches!(
        class,
        WidgetClass::Button | WidgetClass::OptionMenu | WidgetClass::CheckButton
    ) && o.press_effect
        && o.num_states > 1
}

fn apply_state(world: &mut World, np: NodePath, o: &WidgetOptions) {
    set_active(world, np, o.state_normal);
}

fn apply_frame_style_options(w: &mut GuiWidget) {
    apply_relief(w);
    let o = w.opts.clone();
    for (i, s) in w.frame_styles.iter_mut().enumerate() {
        let c = o
            .frame_color
            .get(i)
            .or(o.frame_color.last())
            .copied()
            .unwrap_or([1.0; 4]);
        s.color = c;
        s.width = [o.border_width.0, o.border_width.1];
        s.uv_width = [o.border_uv_width.0, o.border_uv_width.1];
        s.visible_scale = [o.frame_visible_scale.0, o.frame_visible_scale.1];
        s.texture = o.frame_texture.clone();
    }
}

/// `setRelief`: includes Panda's quirk that an inverted frame always changes
/// `frameStyle[1]`, not the frame itself.
fn apply_relief(w: &mut GuiWidget) {
    let relief = w.opts.relief;
    let inverted = w.opts.inverted_frames.clone();
    let n = w.num_states;
    match relief {
        Relief::Raised => {
            for i in 0..n {
                if inverted.contains(&i) {
                    w.frame_styles[1].ty = FrameType::BevelIn;
                } else {
                    w.frame_styles[i].ty = FrameType::BevelOut;
                }
            }
        }
        Relief::Sunken => {
            for i in 0..n {
                if inverted.contains(&i) {
                    w.frame_styles[1].ty = FrameType::BevelOut;
                } else {
                    w.frame_styles[i].ty = FrameType::BevelIn;
                }
            }
        }
        other => {
            for s in &mut w.frame_styles {
                s.ty = other.frame_type();
            }
        }
    }
}

/// `setFrameSize` with a user supplied `frameSize`.
fn set_frame_to_user_size(world: &mut World, np: NodePath, fs: [f32; 4]) {
    widget_mut(world, np).bounds = fs;
    item::set_frame(world, np, fs);
}

/// `DirectGuiWidget.getBounds(state)`: the tight bounds of the state node, as
/// they are now (see the module docs).
pub fn get_bounds(world: &mut World, np: NodePath, state: usize) -> [f32; 4] {
    if widget(world, np).class == WidgetClass::Entry {
        return super::entry::get_bounds(world, np);
    }
    let node = widget(world, np).state_nodes[state];
    if let Some((min, max)) = item::tight_bounds(world, node) {
        let mut w = widget_mut(world, np);
        w.ll = min;
        w.ur = max;
    }
    let mut w = widget_mut(world, np);
    // `Vec3.right()` is (1, 0, 0) and `Vec3.up()` is (0, 0, 1)
    let (left, right, bottom, top) = (w.ll.x, w.ur.x, w.ll.z, w.ur.z);
    w.ll = Vec3::new(left, 0.0, bottom);
    w.ur = Vec3::new(right, 0.0, top);
    let pad = w.opts.pad;
    w.bounds = [left - pad.0, right + pad.0, bottom - pad.1, top + pad.1];
    w.bounds
}

fn generic_set_frame_size(world: &mut World, np: NodePath, clear_frame: bool) {
    let frame_type = widget(world, np).frame_styles[0].ty;
    let bw;
    if let Some(fs) = widget(world, np).opts.frame_size {
        widget_mut(world, np).bounds = fs;
        bw = (0.0, 0.0);
    } else {
        measure_without_frame(world, np, clear_frame, frame_type);
        bw = if frame_type_has_border(frame_type) {
            widget(world, np).opts.border_width
        } else {
            (0.0, 0.0)
        };
    }
    let b = widget(world, np).bounds;
    item::set_frame(
        world,
        np,
        [b[0] - bw.0, b[1] + bw.0, b[2] - bw.1, b[3] + bw.1],
    );
}

/// The middle of `setFrameSize`: the frame style is taken away so that the
/// bounds measure the contents only (`fClearFrame`), and put back afterwards
/// (which generates the frame again from the item's *current* frame).
pub fn measure_without_frame(
    world: &mut World,
    np: NodePath,
    clear_frame: bool,
    frame_type: FrameType,
) {
    if clear_frame && frame_type != FrameType::None {
        let mut style = widget(world, np).frame_styles[0].clone();
        style.ty = FrameType::None;
        widget_mut(world, np).frame_styles[0] = style.clone();
        set_frame_style(world, np, 0, style);
        // To force an update of the button
        item::get_state_def(world, np, 0);
    }
    get_bounds(world, np, 0);
    if frame_type != FrameType::None {
        let mut style = widget(world, np).frame_styles[0].clone();
        style.ty = frame_type;
        widget_mut(world, np).frame_styles[0] = style.clone();
        set_frame_style(world, np, 0, style);
    }
}

/// Marks the frame nodes as geometry for a dump or a test.
pub fn frame_geom_of(world: &World, node: NodePath) -> Option<&PgFrameGeom> {
    node.entity().and_then(|e| world.get::<PgFrameGeom>(e))
}

/// The inactive state number of buttons.
pub const BUTTON_INACTIVE: usize = S_INACTIVE;

/// `item` access for the other widget files.
pub fn pg(world: &World, np: NodePath) -> &PgItem {
    item::item(world, np)
}

/// Puts a few well-known aligned names into the module namespace.
pub use crate::panda::text::Alignment as TextAlign;
