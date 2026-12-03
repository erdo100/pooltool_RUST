//! Port of pooltool/ani/menu/_datatypes.py
//!
//! The widgets of the menus (`MenuTitle`, `MenuHeader`, `MenuButton`,
//! `MenuBackButton`, `MenuText`, `MenuDropdown`, `MenuCheckbox`, `MenuInput`),
//! their registry for cleanup, and `BaseMenu`, which lays them out in a scrolled
//! area.
//!
//! | Python | Rust |
//! |---|---|
//! | `@attrs.define` element classes with a `create` classmethod | structs of widget handles ([`Widget`] is a `Copy` node path) with `create` functions that take the `World` |
//! | `Callable[[], None]` | [`MenuCommand`] |
//! | `Callable[[str], None]`, `Callable[[bool], None]` | [`StrCommand`], [`BoolCommand`] (return a `Result`: an `Err` is the exception that leaves the event handler) |
//! | `Callable[[str], str]` of `MenuInput` | [`InputCommand`] (an `Err` is the exception the entry shows in its message) |
//! | `CleanupProtocol` | [`CleanupProtocol`], implemented by every element and by the enum [`MenuElement`] that the registry holds |
//! | `BaseMenu(ABC)` | the struct [`BaseMenu`] (state and the `add_*` layout methods) and the trait [`Menu`] (`name`, `populate`, `show`, `hide`) |
//! | instance attributes set later (`highlighted_menu_button`, `hover_msg`) | [`HoverState`] behind an `Arc<Mutex<..>>` that the hover handlers share |
//!
//! `element.cleanup()` calls `removeNode()` in Python. DirectGui widgets are not
//! destroyed by that, and their messenger entries stay behind. The port calls
//! [`Widget::destroy`], which removes the node and ignores the events of the
//! widget as well. Nothing can observe the difference: the event names carry the
//! unique id of the widget, so no later event can reach the stale entries.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use bevy::prelude::*;

use crate::fonts::load_font;
use crate::globals::Global;
use crate::panda::Ctx;
use crate::panda::NodePath;
use crate::panda::directgui::check_button::{BoxPlacement, CheckButtonOptions};
use crate::panda::directgui::entry::EntryOptions;
use crate::panda::directgui::mouse::PgMouse;
use crate::panda::directgui::option_menu::{ENTER, EXIT, OptionMenuOptions, Readable};
use crate::panda::directgui::scroll::ScrolledFrameOptions;
use crate::panda::directgui::widget::{
    Command, GuiImage, Relief, TextOptions, Widget, WidgetOptions, widget_mut,
};
use crate::panda::gui2d::{
    CardMaker, ImageSource, LineSegs, OnscreenImage, OnscreenImageOptions, WrapMode, load_texture,
    set_wrap,
};
use crate::panda::messenger::EventParam;
use crate::panda::nodepath::Transparency;
use crate::panda::task::{Task, TaskStatus};
use crate::panda::text::{Alignment, FontId, FontPool};
use crate::tasks;
use crate::utils::gui::{CB, CL, CR, CT, LL, UL, align_to};
use pooltool::error::{Error, Result};

pub const TEXT_COLOR: [f32; 4] = [0.1, 0.1, 0.1, 1.0];
pub const FRAME_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
pub const TEXT_SCALE: f64 = 0.05;
pub const BUTTON_TEXT_SCALE: f64 = 0.07;
pub const AUX_TEXT_SCALE: f64 = BUTTON_TEXT_SCALE * 1.0;
pub const INPUT_TEXT_SCALE: f64 = BUTTON_TEXT_SCALE * 0.6;
pub const ERROR_TEXT_SCALE: f64 = BUTTON_TEXT_SCALE * 0.6;
pub const ERROR_COLOR: [f32; 4] = [0.9, 0.4, 0.4, 0.8];
pub const INFO_COLOR: [f32; 4] = [1.0, 1.0, 0.9, 0.8];
pub const BACKBUTTON_TEXT_SCALE: f64 = 0.06;
pub const HEADING_SCALE: f64 = 0.12;
pub const SUBHEADING_SCALE: f64 = 0.08;
pub const MOVE: f64 = 0.02;
pub const INFO_SCALE: f64 = 0.025;
pub const INFO_TEXT_SCALE: f64 = 0.05;
pub const TITLE_FONT: &str = "LABTSECW";
pub const BUTTON_FONT: &str = "LABTSECW";
/// P10 (CONTRACT.md D16): the font of the values in dropdowns and input fields. It is
/// wider than `LABTSECW` and, with [`FIELD_SHADOW`], drawn one pixel heavier.
pub const FIELD_FONT: &str = "LABTSECS";
/// P10: the dark color of the values in fields, the text of the field's faux bold
/// (the text shadow of 1 pixel) and the labels of the rows.
pub const FIELD_TEXT_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
pub const FIELD_SHADOW: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// P10: the fill of a dropdown box and an input field.
pub const FIELD_FILL: [f32; 4] = [0.98, 0.98, 0.98, 1.0];
/// The text of the message above an entry before an error replaced it.
pub const INPUT_MESSAGE: &str = "Enter to confirm. Esc to cancel.";

/// `MENU_ASSETS = model_dir / "menu"`.
pub fn menu_assets() -> PathBuf {
    pooltool::assets::model_dir().join("menu")
}

/// The commands of buttons: `Callable[[], None]`.
pub type MenuCommand = Arc<dyn Fn(&mut Ctx) + Send + Sync>;
/// The command of a dropdown: `Callable[[str], None]`.
pub type StrCommand = Arc<dyn Fn(&mut Ctx, &str) -> Result<()> + Send + Sync>;
/// The command of a checkbox: `Callable[[bool], None]`.
pub type BoolCommand = Arc<dyn Fn(&mut Ctx, bool) -> Result<()> + Send + Sync>;
/// The command of an input field: `Callable[[str], str]`.
pub type InputCommand = Arc<dyn Fn(&mut Ctx, &str) -> Result<String> + Send + Sync>;

/// An exception that nothing in the menu catches: it leaves the event handler,
/// which ends the program in Python. The port panics with the Python text.
pub fn raise(error: &Error) -> ! {
    panic!("{}: {}", error.python_name(), error.message())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn font_named(world: &mut World, font: &str) -> FontId {
    load_font(world, Some(font)).unwrap_or_else(|e| raise(&e))
}

/// P10: insert this resource to build the elements of the menus with the look of
/// Python's DirectCheckButton, DirectOptionMenu and DirectEntry (the tests that compare
/// the menus with the fixtures of the real pooltool do). Without it the readable look
/// of CONTRACT.md D16 is built.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct PythonMenuLook;

fn readable_menus(world: &World) -> bool {
    !world.contains_resource::<PythonMenuLook>()
}

/// P10: the font of field values with the pixels per unit of the menu fonts.
fn field_font(world: &mut World) -> FontId {
    let font = font_named(world, FIELD_FONT);
    let mut pool = world.resource_mut::<FontPool>();
    if pool.get(font).get_num_pages() == 0 {
        pool.get_mut(font).set_pixels_per_unit(90.0);
    }
    font
}

/// Whether the node still exists (`not np.is_empty()` of a removed node).
fn alive(world: &World, np: NodePath) -> bool {
    np.entity().is_some_and(|e| world.get_entity(e).is_ok())
}

/// `CleanupProtocol`: elements that can clean up their Panda3D resources.
pub trait CleanupProtocol {
    /// Clean up any Panda3D objects.
    fn cleanup(&self, world: &mut World);
}

/// `MenuElementRegistry`: the elements of a menu, for their cleanup.
#[derive(Clone, Default)]
pub struct MenuElementRegistry {
    pub elements: Vec<MenuElement>,
}

impl MenuElementRegistry {
    pub fn add(&mut self, element: impl Into<MenuElement>) {
        self.elements.push(element.into());
    }

    /// Calls `cleanup()` of every element, then empties the list.
    pub fn clear(&mut self, world: &mut World) {
        for element in &self.elements {
            element.cleanup(world);
        }
        self.elements.clear();
    }
}

/// Every kind of element that a menu holds (what the registry stores).
#[derive(Clone)]
pub enum MenuElement {
    Title(MenuTitle),
    Header(MenuHeader),
    Button(MenuButton),
    BackButton(MenuBackButton),
    Text(MenuText),
    Dropdown(MenuDropdown),
    Checkbox(MenuCheckbox),
    Input(MenuInput),
}

impl CleanupProtocol for MenuElement {
    fn cleanup(&self, world: &mut World) {
        match self {
            Self::Title(e) => e.cleanup(world),
            Self::Header(e) => e.cleanup(world),
            Self::Button(e) => e.cleanup(world),
            Self::BackButton(e) => e.cleanup(world),
            Self::Text(e) => e.cleanup(world),
            Self::Dropdown(e) => e.cleanup(world),
            Self::Checkbox(e) => e.cleanup(world),
            Self::Input(e) => e.cleanup(world),
        }
    }
}

macro_rules! element_from {
    ($($variant:ident($ty:ty)),* $(,)?) => {
        $(impl From<$ty> for MenuElement {
            fn from(e: $ty) -> Self {
                MenuElement::$variant(e)
            }
        })*
    };
}
element_from!(
    Title(MenuTitle),
    Header(MenuHeader),
    Button(MenuButton),
    BackButton(MenuBackButton),
    Text(MenuText),
    Dropdown(MenuDropdown),
    Checkbox(MenuCheckbox),
    Input(MenuInput),
);

// ---------------------------------------------------------------------------
// building blocks
// ---------------------------------------------------------------------------

/// The `DirectLabel(text=..., scale=..., relief=None, text_fg=TEXT_COLOR,
/// text_align=ALeft, text_font=font)` that titles, headers, and the name of every
/// element use.
fn menu_label(world: &mut World, text: &str, scale: f64, font: Option<FontId>) -> Widget {
    let mut o = WidgetOptions::label().with_text(text);
    o.scale = Some(Vec3::splat(scale as f32));
    o.relief = Relief::None;
    o.text_options = TextOptions {
        fg: Some(TEXT_COLOR),
        align: Some(Alignment::Left),
        font,
        ..Default::default()
    };
    Widget::new_label(world, o)
}

/// P10: the name of a row of a dropdown, checkbox or input: black with a 1 pixel
/// shadow, so it reads better on the grey menu (same size and place as before).
fn row_label(world: &mut World, text: &str, scale: f64, font: Option<FontId>) -> Widget {
    let mut o = WidgetOptions::label().with_text(text);
    o.scale = Some(Vec3::splat(scale as f32));
    o.relief = Relief::None;
    o.text_options = TextOptions {
        fg: Some(FIELD_TEXT_COLOR),
        shadow: Some(FIELD_SHADOW),
        align: Some(Alignment::Left),
        font,
        ..Default::default()
    };
    Widget::new_label(world, o)
}

/// The "i" button next to an element that has a description.
fn create_info_button(world: &mut World, description: &str) -> Option<Widget> {
    if description.is_empty() {
        return None;
    }
    let mut o = WidgetOptions::button().with_text("");
    o.text_options.align = Some(Alignment::Left);
    o.scale = Some(Vec3::splat(INFO_SCALE as f32));
    o.image = Some(vec![Some(GuiImage::File(
        menu_assets().join("info_button.png"),
    ))]);
    o.relief = Relief::None;
    Some(Widget::new_button(world, o))
}

fn command_of(command: &MenuCommand) -> Command {
    let command = command.clone();
    Arc::new(move |ctx, _| command(ctx))
}

/// `_load_image_as_plane(filepath, yresolution=600)`: a card of the size of the
/// picture in pixels, scaled down by `yresolution`, with a transparent border
/// where the picture ends.
pub fn load_image_as_plane(world: &mut World, filepath: &Path, yresolution: u32) -> NodePath {
    let tex = load_texture(world, filepath).unwrap_or_else(|e| raise(&e));
    set_wrap(world, &tex, WrapMode::BorderColor);
    let (w, h) = (
        tex.get_orig_file_x_size() as f32,
        tex.get_orig_file_y_size() as f32,
    );
    // `card.setScale(card.getScale() / yresolution)` and `flattenLight()` bake
    // the scale into the vertices
    let s = 1.0 / yresolution as f32;
    let mut cm = CardMaker::new(&format!("{} card", filepath.display()));
    cm.set_frame(-w * s, w * s, -h * s, h * s);
    let card = cm.generate(world);
    card.set_texture(world, tex.handle);
    card
}

// ---------------------------------------------------------------------------
// the elements
// ---------------------------------------------------------------------------

/// `MenuTitle`.
#[derive(Clone)]
pub struct MenuTitle {
    pub text: String,
    pub label: Widget,
}

impl MenuTitle {
    /// `MenuTitle.create(text, font=TITLE_FONT)`.
    pub fn create(world: &mut World, text: &str, font: &str) -> Self {
        let f = font_named(world, font);
        let label = menu_label(world, text, HEADING_SCALE, Some(f));
        Self {
            text: text.to_string(),
            label,
        }
    }
}

impl CleanupProtocol for MenuTitle {
    /// Clean up the DirectLabel.
    fn cleanup(&self, world: &mut World) {
        self.label.destroy(world);
    }
}

/// `MenuHeader`.
#[derive(Clone)]
pub struct MenuHeader {
    pub text: String,
    pub label: Widget,
}

impl MenuHeader {
    /// `MenuHeader.create(text, font=TITLE_FONT)`.
    pub fn create(world: &mut World, text: &str, font: &str) -> Self {
        let f = font_named(world, font);
        let label = menu_label(world, text, SUBHEADING_SCALE, Some(f));
        Self {
            text: text.to_string(),
            label,
        }
    }
}

impl CleanupProtocol for MenuHeader {
    /// Clean up the DirectLabel.
    fn cleanup(&self, world: &mut World) {
        self.label.destroy(world);
    }
}

/// `MenuButton`.
#[derive(Clone)]
pub struct MenuButton {
    pub text: String,
    pub command: MenuCommand,
    pub description: String,
    pub button: Widget,
    pub info_button: Option<Widget>,
}

impl MenuButton {
    /// `MenuButton.create(text, command, description, font=BUTTON_FONT)`.
    pub fn create(
        world: &mut World,
        text: &str,
        command: MenuCommand,
        description: &str,
        font: &str,
    ) -> Self {
        let f = font_named(world, font);
        let plane = load_image_as_plane(world, &menu_assets().join("button.png"), 600);
        let mut o = WidgetOptions::button().with_text(text);
        o.text_options = TextOptions {
            align: Some(Alignment::Left),
            font: Some(f),
            ..Default::default()
        };
        o.scale = Some(Vec3::splat(BUTTON_TEXT_SCALE as f32));
        o.geom = Some(vec![Some(plane)]);
        o.relief = Relief::None;
        o.command = Some(command_of(&command));
        let button = Widget::new_button(world, o);
        let info_button = create_info_button(world, description);
        Self {
            text: text.to_string(),
            command,
            description: description.to_string(),
            button,
            info_button,
        }
    }
}

impl CleanupProtocol for MenuButton {
    /// Clean up the DirectButton and optional info button.
    fn cleanup(&self, world: &mut World) {
        self.button.destroy(world);
        if let Some(b) = self.info_button {
            b.destroy(world);
        }
    }
}

/// `MenuBackButton`.
#[derive(Clone)]
pub struct MenuBackButton {
    pub command: MenuCommand,
    pub button: Widget,
}

impl MenuBackButton {
    /// `MenuBackButton.create(command)`.
    pub fn create(world: &mut World, command: MenuCommand) -> Self {
        let assets = menu_assets();
        let normal = load_image_as_plane(world, &assets.join("backbutton.png"), 600);
        let pressed = load_image_as_plane(world, &assets.join("backbutton.png"), 600);
        let hover = load_image_as_plane(world, &assets.join("backbutton_hover.png"), 600);
        let disabled = load_image_as_plane(world, &assets.join("backbutton.png"), 600);
        let mut o = WidgetOptions::button();
        o.scale = Some(Vec3::splat(BACKBUTTON_TEXT_SCALE as f32));
        o.geom = Some(vec![
            Some(normal),
            Some(pressed),
            Some(hover),
            Some(disabled),
        ]);
        o.relief = Relief::None;
        o.command = Some(command_of(&command));
        let button = Widget::new_button(world, o);
        Self { command, button }
    }
}

impl CleanupProtocol for MenuBackButton {
    /// Clean up the DirectButton.
    fn cleanup(&self, world: &mut World) {
        self.button.destroy(world);
    }
}

/// `MenuText`.
#[derive(Clone)]
pub struct MenuText {
    pub text: String,
    pub wrapped_text: String,
    pub label: Widget,
}

impl MenuText {
    /// `MenuText.create(text)`: the words wrapped greedily at 55 characters
    /// (the lengths of the words, not counting the spaces between them).
    pub fn create(world: &mut World, text: &str) -> Self {
        let wrapped_text = wrap_text(text, 55);
        let label = menu_label(world, &wrapped_text, TEXT_SCALE, None);
        Self {
            text: text.to_string(),
            wrapped_text,
            label,
        }
    }
}

/// The wrapping of `MenuText.create`.
pub fn wrap_text(text: &str, max_len: usize) -> String {
    let mut new_text: Vec<String> = Vec::new();
    let mut line: Vec<&str> = Vec::new();
    let mut columns = 0;
    for word in pooltool::compat::python::split_whitespace(text) {
        let len = word.chars().count();
        if columns + len > max_len {
            new_text.push(line.join(" "));
            line = Vec::new();
            columns = 0;
        }
        columns += len;
        line.push(word);
    }
    new_text.push(line.join(" "));
    new_text.join("\n")
}

impl CleanupProtocol for MenuText {
    /// Clean up the DirectLabel.
    fn cleanup(&self, world: &mut World) {
        self.label.destroy(world);
    }
}

/// `MenuDropdown`.
#[derive(Clone)]
pub struct MenuDropdown {
    pub name: String,
    pub options: Vec<String>,
    pub initial_selection: String,
    pub description: String,
    pub command: Option<StrCommand>,
    pub title: Widget,
    pub dropdown: Widget,
    pub info_button: Option<Widget>,
}

impl MenuDropdown {
    /// `MenuDropdown.create(name, options, initial_selection="", description="",
    /// command=None, title_font, button_font)`.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        world: &mut World,
        name: &str,
        options: &[String],
        initial_selection: &str,
        description: &str,
        command: Option<StrCommand>,
        title_font: &str,
        button_font: &str,
    ) -> Self {
        // Set initial selection to first option if not provided
        let initial_selection = if initial_selection.is_empty() && !options.is_empty() {
            options[0].clone()
        } else {
            initial_selection.to_string()
        };
        let tf = font_named(world, title_font);
        let readable = readable_menus(world);
        let bf = if readable {
            field_font(world)
        } else {
            font_named(world, button_font)
        };
        // Create header label
        let title = if readable {
            row_label(world, &format!("{name}:"), AUX_TEXT_SCALE, Some(tf))
        } else {
            menu_label(world, &format!("{name}:"), AUX_TEXT_SCALE, Some(tf))
        };

        // Create dropdown (P10: the readable dropdown, CONTRACT.md D16)
        let marker = load_image_as_plane(world, &menu_assets().join("dropdown_marker.png"), 600);
        let mut o = OptionMenuOptions::default();
        o.items = options.to_vec();
        o.initial_item = Some(
            options
                .iter()
                .position(|o| *o == initial_selection)
                .unwrap_or(0),
        );
        o.highlight_color = [0.65, 0.65, 0.65, 1.0];
        o.base.scale = Some(Vec3::splat((BUTTON_TEXT_SCALE * 0.8) as f32));
        o.base.text_may_change = true;
        o.base.text_options = TextOptions {
            align: Some(Alignment::Left),
            font: Some(bf),
            ..Default::default()
        };
        o.base.relief = Relief::Ridge;
        if readable {
            o.readable = Some(Readable::default());
            o.highlight_color = [0.62, 0.77, 0.95, 1.0];
            o.base.text_options.fg = Some(FIELD_TEXT_COLOR);
            o.base.text_options.shadow = Some(FIELD_SHADOW);
            o.item.relief = Relief::Flat;
            o.item.frame_color = vec![Readable::default().item_color];
            o.item.text_options = TextOptions {
                fg: Some(FIELD_TEXT_COLOR),
                shadow: Some(FIELD_SHADOW),
                align: Some(Alignment::Left),
                font: Some(bf),
                ..Default::default()
            };
            o.popup_marker.image_color = Some(Vec4::new(0.1, 0.1, 0.1, 1.0));
        }
        o.popup_marker.scale = Some(Vec3::splat(0.6));
        o.popup_marker.image = Some(vec![Some(GuiImage::Node(marker))]);
        o.popup_marker.relief = Relief::None;
        o.item.pad = (0.2, 0.2);
        o.base.command = command.clone().map(|c| -> Command {
            Arc::new(move |ctx, args| {
                let value = match args.first() {
                    Some(EventParam::Str(s)) => s.clone(),
                    _ => String::new(),
                };
                if let Err(e) = c(ctx, &value) {
                    raise(&e)
                }
            })
        });
        let dropdown = Widget::new_option_menu(world, o);
        dropdown.set_frame_color(
            world,
            &[if readable {
                FIELD_FILL
            } else {
                [1.0, 1.0, 1.0, 0.3]
            }],
        );

        // Create info button if description provided
        let info_button = create_info_button(world, description);
        Self {
            name: name.to_string(),
            options: options.to_vec(),
            initial_selection,
            description: description.to_string(),
            command,
            title,
            dropdown,
            info_button,
        }
    }

    /// `MenuDropdown.from_enum(name, enum_class, initial_selection, ...)`: the
    /// options are the values of the members of the enum, in order.
    #[allow(clippy::too_many_arguments)]
    pub fn from_enum(
        world: &mut World,
        name: &str,
        enum_options: &[&str],
        initial_selection: Option<&str>,
        description: &str,
        command: Option<StrCommand>,
        title_font: &str,
        button_font: &str,
    ) -> Self {
        let options: Vec<String> = enum_options.iter().map(|s| (*s).to_string()).collect();
        Self::create(
            world,
            name,
            &options,
            initial_selection.unwrap_or(""),
            description,
            command,
            title_font,
            button_font,
        )
    }
}

impl CleanupProtocol for MenuDropdown {
    /// Clean up the DirectLabel, DirectOptionMenu, and optional info button.
    fn cleanup(&self, world: &mut World) {
        self.title.destroy(world);
        self.dropdown.destroy(world);
        if let Some(b) = self.info_button {
            b.destroy(world);
        }
    }
}

/// `MenuCheckbox`.
#[derive(Clone)]
pub struct MenuCheckbox {
    pub name: String,
    pub initial_state: bool,
    pub description: String,
    pub command: Option<BoolCommand>,
    pub title: Widget,
    pub checkbox: Widget,
    pub info_button: Option<Widget>,
}

impl MenuCheckbox {
    /// `MenuCheckbox.create(name, initial_state=False, description="",
    /// command=None, title_font, button_font)`.
    pub fn create(
        world: &mut World,
        name: &str,
        initial_state: bool,
        description: &str,
        command: Option<BoolCommand>,
        title_font: &str,
        button_font: &str,
    ) -> Self {
        let tf = font_named(world, title_font);
        let bf = font_named(world, button_font);
        let readable = readable_menus(world);
        // Create header label
        let title = if readable {
            row_label(world, &format!("{name}:"), AUX_TEXT_SCALE, Some(tf))
        } else {
            menu_label(world, &format!("{name}:"), AUX_TEXT_SCALE, Some(tf))
        };

        // Create checkbox (P10: a real box with a check mark picture, CONTRACT.md D16) with wrapped command to convert int to bool
        let wrapped_command: Option<Command> = command.clone().map(|c| -> Command {
            Arc::new(move |ctx, args| {
                let value = match args.first() {
                    Some(EventParam::Int(v)) => *v != 0,
                    Some(EventParam::Bool(b)) => *b,
                    _ => false,
                };
                if let Err(e) = c(ctx, value) {
                    raise(&e)
                }
            })
        });
        let mut o = CheckButtonOptions::default();
        o.base.scale = Some(Vec3::splat((BUTTON_TEXT_SCALE * 0.8) as f32));
        o.box_border = 0.05;
        o.box_placement = BoxPlacement::Left;
        o.base.text_options = TextOptions {
            align: Some(Alignment::Left),
            font: Some(bf),
            ..Default::default()
        };
        o.base.relief = Relief::Ridge;
        o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.3]];
        if readable {
            o.check_mark = Some(menu_assets().join("checked.png"));
        }
        o.base.command = wrapped_command;
        let checkbox = Widget::new_check_button(world, o);

        // Set initial state after creation
        checkbox.set_indicator_value(world, i32::from(initial_state));

        // Create info button if description provided
        let info_button = create_info_button(world, description);
        Self {
            name: name.to_string(),
            initial_state,
            description: description.to_string(),
            command,
            title,
            checkbox,
            info_button,
        }
    }
}

impl CleanupProtocol for MenuCheckbox {
    /// Clean up the DirectLabel, DirectCheckButton, and optional info button.
    fn cleanup(&self, world: &mut World) {
        self.title.destroy(world);
        self.checkbox.destroy(world);
        if let Some(b) = self.info_button {
            b.destroy(world);
        }
    }
}

/// The attributes of `MenuInput` that its callbacks change.
#[derive(Debug, Clone, Default)]
pub struct MenuInputState {
    pub initial_value: String,
    /// This exists because of an oddity with the Panda3D DirectEntry object: for
    /// whatever reason, `entry["focus"]` can't be used to access whether or not
    /// an entry has focus, even though you can change the focus state with it.
    pub has_focus: bool,
}

/// `MenuInput`: input field.
///
/// `command` runs when Enter is pressed. Its only argument is the text in the
/// input field, its return value is used to update the text in the field. The
/// message of an error that it returns is shown to the user in the `message`
/// label.
#[derive(Clone)]
pub struct MenuInput {
    pub name: String,
    pub description: String,
    pub title: Widget,
    pub message: Widget,
    pub direct_entry: Widget,
    pub info_button: Option<Widget>,
    state: Arc<Mutex<MenuInputState>>,
}

impl MenuInput {
    /// `MenuInput.create(name=, initial_value="", description="", command=,
    /// title_font, button_font, width=10)`.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        world: &mut World,
        name: &str,
        initial_value: &str,
        description: &str,
        command: InputCommand,
        title_font: &str,
        button_font: &str,
        width: f32,
    ) -> Self {
        let tf = font_named(world, title_font);
        let readable = readable_menus(world);
        let bf = if readable {
            field_font(world)
        } else {
            font_named(world, button_font)
        };
        let title = if readable {
            row_label(world, &format!("{name}:"), AUX_TEXT_SCALE, Some(tf))
        } else {
            menu_label(world, &format!("{name}:"), AUX_TEXT_SCALE, Some(tf))
        };

        let aspect2d = world.resource::<Global>().aspect2d;
        let message = create_message(world, INPUT_MESSAGE, INFO_COLOR, aspect2d);

        // Create info button if description is provided
        let info_button = create_info_button(world, description);

        let mut base = WidgetOptions::frame().with_text("");
        base.state_normal = true;
        base.num_states = 3;
        base.scale = Some(Vec3::splat(INPUT_TEXT_SCALE as f32));
        base.relief = Relief::Sunken;
        base.frame_color = vec![if readable {
            FIELD_FILL
        } else {
            [1.0, 1.0, 1.0, 0.7]
        }];
        base.text_options = TextOptions {
            fg: Some(if readable {
                FIELD_TEXT_COLOR
            } else {
                TEXT_COLOR
            }),
            shadow: readable.then_some(FIELD_SHADOW),
            font: Some(bf),
            ..Default::default()
        };
        let eo = EntryOptions {
            base,
            width,
            initial_text: initial_value.to_string(),
            num_lines: 1,
            focus: false,
            overflow: true,
            ..Default::default()
        };
        let direct_entry = Widget::new_entry(world, eo);

        let input_field = MenuInput {
            name: name.to_string(),
            description: description.to_string(),
            title,
            message,
            direct_entry,
            info_button,
            state: Arc::new(Mutex::new(MenuInputState {
                initial_value: initial_value.to_string(),
                has_focus: false,
            })),
        };

        let field = input_field.clone();
        let entry_command: Command = Arc::new(move |ctx, args| {
            let text = match args.first() {
                Some(EventParam::Str(s)) => s.clone(),
                _ => String::new(),
            };
            match command(ctx, &text) {
                Err(e) => {
                    field.reset_value(ctx.world());
                    field.show_error_message(ctx, &e.to_string());
                }
                Ok(cleaned_value) => {
                    field
                        .direct_entry
                        .set_entry_text(ctx.world(), &cleaned_value);
                    lock(&field.state).initial_value = cleaned_value;
                }
            }
        });
        let field = input_field.clone();
        let focus_command: Command = Arc::new(move |ctx, _| {
            lock(&field.state).has_focus = true;
            field.message.show(ctx.world());
        });
        let field = input_field.clone();
        let unfocus_command: Command = Arc::new(move |ctx, _| {
            lock(&field.state).has_focus = false;
            field.direct_entry.set_entry_focus(ctx.world(), false);
            if !tasks::has(ctx, &field.task_name()) {
                field.message.hide(ctx.world());
            }
        });
        direct_entry.set_focus_in_command(world, Some(focus_command));
        direct_entry.set_focus_out_command(world, Some(unfocus_command));
        direct_entry.set_entry_command(world, Some(entry_command));
        input_field
    }

    /// `_show_error_message(error_text)`: the message with a red background,
    /// hidden again after 3 seconds.
    pub fn show_error_message(&self, ctx: &mut Ctx, error_text: &str) {
        let name = self.task_name();
        if tasks::has(ctx, &name) {
            // Error message already is active. Remove it.
            self.message.hide(ctx.world());
            tasks::remove(ctx, &name);
        }
        self.message.set_frame_color(ctx.world(), &[ERROR_COLOR]);
        self.message.set_text_str(ctx.world(), error_text);
        self.message.show(ctx.world());

        let message = self.message;
        tasks::add_later(ctx, 3.0, &name, move |ctx: &mut Ctx, _task: &mut Task| {
            let world = ctx.world();
            message.hide(world);
            // Reset to original color and text
            message.set_frame_color(world, &[INFO_COLOR]);
            message.set_text_str(world, INPUT_MESSAGE);
            TaskStatus::Done
        });
    }

    /// `reset_value()`: sets the text back to `initial_value`.
    pub fn reset_value(&self, world: &mut World) {
        let value = self.initial_value();
        self.direct_entry.set_entry_text(world, &value);
    }

    /// `initial_value`.
    pub fn initial_value(&self) -> String {
        lock(&self.state).initial_value.clone()
    }

    /// `has_focus`.
    pub fn has_focus(&self) -> bool {
        lock(&self.state).has_focus
    }

    /// `_task_name`.
    pub fn task_name(&self) -> String {
        format!("hide-error-message-{}", self.name)
    }
}

impl CleanupProtocol for MenuInput {
    /// Clean up the DirectLabel, DirectEntry, and optional info button.
    fn cleanup(&self, world: &mut World) {
        // Clean up any pending hide task
        tasks::remove(&mut Ctx::new(world), &self.task_name());
        self.title.destroy(world);
        self.message.destroy(world);
        self.direct_entry.destroy(world);
        if let Some(b) = self.info_button {
            b.destroy(world);
        }
    }
}

/// The yellow (or red) label that `MenuInput` and the hover texts use:
/// `DirectLabel(frameColor=color, text=, scale=0.05, parent=, text_fg=TEXT_COLOR,
/// text_align=ALeft, pad=(0.2, 0.2))` with `setBin("gui-popup", 50)` so that it
/// appears on top.
fn create_message(world: &mut World, text: &str, color: [f32; 4], parent: NodePath) -> Widget {
    let mut o = WidgetOptions::label().with_text(text);
    o.frame_color = vec![color];
    o.scale = Some(Vec3::splat(INFO_TEXT_SCALE as f32));
    o.parent = Some(parent);
    o.text_options = TextOptions {
        fg: Some(TEXT_COLOR),
        align: Some(Alignment::Left),
        ..Default::default()
    };
    o.pad = (0.2, 0.2);
    let label = Widget::new_label(world, o);
    // Set higher render priority for info messages so they appear on top
    label.set_bin(world, "gui-popup", 50);
    label
}

// ---------------------------------------------------------------------------
// BaseMenu
// ---------------------------------------------------------------------------

/// The attributes that `BaseMenu` creates dynamically: `highlighted_menu_button`
/// and `hover_msg`.
#[derive(Debug, Clone, Default)]
pub struct HoverState {
    pub highlighted_menu_button: Option<NodePath>,
    pub hover_msg: Option<Widget>,
}

/// The state of `BaseMenu`; the abstract method `populate` and the methods that
/// call it are in the trait [`Menu`].
pub struct BaseMenu {
    /// The class attribute `name`.
    pub name: &'static str,
    pub title_font: FontId,
    pub button_font: FontId,
    pub last_element: Option<NodePath>,
    pub elements: MenuElementRegistry,
    /// Unused in Python.
    pub hovered_entry: Option<String>,
    pub area_backdrop: Widget,
    pub area: Widget,
    hover: Arc<Mutex<HoverState>>,
}

impl BaseMenu {
    /// `BaseMenu.__init__`.
    ///
    /// # Errors
    ///
    /// `NotImplementedError` when `name` is the `_base` of the abstract class.
    pub fn new(world: &mut World, name: &'static str) -> Result<Self> {
        if name == "_base" {
            return Err(Error::NotImplemented(
                "BaseMenu must declare a `name` class attribute.".to_string(),
            ));
        }
        crate::panda::directgui::mouse::install(world);
        let title_font = font_named(world, TITLE_FONT);
        let button_font = font_named(world, BUTTON_FONT);
        {
            let mut pool = world.resource_mut::<FontPool>();
            if pool.get(title_font).get_num_pages() == 0 {
                pool.get_mut(title_font).set_pixels_per_unit(90.0);
            }
        }
        let area_backdrop = Self::create_backdrop(world);
        let area = Self::create_scrolled_area(world);
        Ok(Self {
            name,
            title_font,
            button_font,
            last_element: None,
            elements: MenuElementRegistry::default(),
            hovered_entry: None,
            area_backdrop,
            area,
            hover: Arc::new(Mutex::new(HoverState::default())),
        })
    }

    fn create_backdrop(world: &mut World) -> Widget {
        let render2d = world.resource::<Global>().render2d;
        let mut o = WidgetOptions::frame();
        o.frame_color = vec![FRAME_COLOR];
        o.frame_size = Some([-1.0, 1.0, -1.0, 1.0]);
        o.parent = Some(render2d);
        let area_backdrop = Widget::new_frame(world, o);

        // area_backdrop.setImage(...)
        widget_mut(world, area_backdrop.0).opts.image = Some(vec![Some(GuiImage::File(
            menu_assets().join("menu_background.jpeg"),
        ))]);
        area_backdrop.reinit_images(world);

        let logo = crate::constants::logo_path("default").expect("logo_paths['default']");
        let img = OnscreenImage::new(
            world,
            ImageSource::File(logo),
            OnscreenImageOptions {
                pos: Some(Vec3::new(0.0, 0.0, 0.65)),
                parent: Some(area_backdrop.0),
                scale: Some(Vec3::new(1.4 * 0.25, 1.0, 1.4 * 0.22)),
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| raise(&e));
        img.set_transparency(world, Transparency::Alpha);
        area_backdrop
    }

    fn create_scrolled_area(world: &mut World) -> Widget {
        let aspect2d = world.resource::<Global>().aspect2d;
        let mut o = ScrolledFrameOptions::default();
        o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.2]];
        o.canvas_size = [-1.0, 1.0, -3.0, 1.0];
        o.base.frame_size = Some([-1.0, 1.0, -0.9, 0.3]);
        o.scroll_bar_width = 0.04;
        o.horizontal_scroll_frame_size = Some([0.0, 0.0, 0.0, 0.0]);
        o.base.parent = Some(aspect2d);
        let area = Widget::new_scrolled_frame(world, o);
        area.set_pos(world, Vec3::ZERO);
        area.set_transparency(world, Transparency::Alpha);
        area.vertical_scroll(world).set_page_size(world, 0.05);
        area
    }

    /// `_clear_elements()`.
    pub fn clear_elements(&mut self, world: &mut World) {
        self.elements.clear(world);
        self.last_element = None;
    }

    fn canvas(&self, world: &World) -> NodePath {
        self.area.get_canvas(world)
    }

    /// The group of a title or a header: the label, a line under it and an
    /// invisible line that makes room.
    #[allow(clippy::too_many_arguments)]
    fn underlined(
        &mut self,
        world: &mut World,
        label: Widget,
        group: &str,
        scale: f64,
        line_factor: f64,
        space_factor: f64,
        thickness: f32,
        gap: (f32, f32),
    ) -> NodePath {
        let canvas = self.canvas(world);
        label.reparent_to(world, canvas);

        match self.last_element {
            Some(last) => {
                align_to(world, label.0, last, CT, Some(CB), gap).unwrap_or_else(|e| raise(&e))
            }
            None => label.set_pos(world, Vec3::new(-0.8, 0.0, 0.8)),
        }
        label.set_x(world, -0.8);

        let p = label.get_pos(world);
        let (title_x, title_z) = (f64::from(p.x), f64::from(p.z));
        let mut lines = LineSegs::new("lines");
        lines.set_color(TEXT_COLOR);
        lines.move_to(title_x as f32, 0.0, (title_z - scale * line_factor) as f32);
        lines.draw_to(0.8, 0.0, (title_z - scale * line_factor) as f32);
        lines.set_thickness(thickness);
        let underscore = lines.create(world);
        underscore.reparent_to(world, canvas);

        // Invisible line for white space
        let mut lines = LineSegs::new("lines");
        lines.set_color([0.0, 0.0, 0.0, 0.0]);
        lines.move_to(title_x as f32, 0.0, (title_z - scale * space_factor) as f32);
        lines.draw_to(0.8, 0.0, (title_z - scale * space_factor) as f32);
        lines.set_thickness(thickness);
        let whitespace = lines.create(world);
        whitespace.reparent_to(world, canvas);

        // Create a parent for all the nodes
        let obj = canvas.attach_new_node(world, &format!("{group}_{}", self.name));
        label.reparent_to(world, obj);
        underscore.reparent_to(world, obj);
        whitespace.reparent_to(world, obj);
        self.last_element = Some(obj);
        obj
    }

    /// `add_title(menu_title)`.
    pub fn add_title(&mut self, world: &mut World, menu_title: &MenuTitle) -> NodePath {
        let obj = self.underlined(
            world,
            menu_title.label,
            "title",
            HEADING_SCALE,
            0.2,
            0.5,
            2.0,
            (1.0, 1.0),
        );
        self.elements.add(menu_title.clone());
        obj
    }

    /// `add_header(menu_header)`.
    pub fn add_header(&mut self, world: &mut World, menu_header: &MenuHeader) -> NodePath {
        let obj = self.underlined(
            world,
            menu_header.label,
            "header",
            SUBHEADING_SCALE,
            0.15,
            0.4,
            1.0,
            (0.5, 0.5),
        );
        self.elements.add(menu_header.clone());
        obj
    }

    /// Binds the hover text of an info button.
    fn bind_info(&self, world: &mut World, info_button: Widget, description: &str) {
        let hover = self.hover.clone();
        let msg = description.to_string();
        info_button.bind(
            world,
            ENTER,
            Box::new(move |ctx, _| {
                let mouse = ctx
                    .world()
                    .get_resource::<PgMouse>()
                    .and_then(|m| m.mouse)
                    .unwrap_or(Vec2::ZERO);
                display_button_info(ctx.world(), &hover, &msg, mouse);
            }),
        );
        let hover = self.hover.clone();
        info_button.bind(
            world,
            EXIT,
            Box::new(move |ctx, _| destroy_button_info(ctx.world(), &hover)),
        );
    }

    /// `add_button(menu_button)`.
    pub fn add_button(&mut self, world: &mut World, menu_button: &MenuButton) -> NodePath {
        let button = menu_button.button;

        // Bind mouse hover to highlighting option
        let hover = self.hover.clone();
        button.bind(
            world,
            ENTER,
            Box::new(move |ctx, _| highlight_button(ctx.world(), &hover, button)),
        );
        let hover = self.hover.clone();
        button.bind(
            world,
            EXIT,
            Box::new(move |ctx, _| unhighlight_button(ctx.world(), &hover)),
        );

        let button_np = button.0;
        let canvas = self.canvas(world);
        button_np.reparent_to(world, canvas);

        match self.last_element {
            Some(last) => align_to(world, button_np, last, CT, Some(CB), (0.0, 0.0))
                .unwrap_or_else(|e| raise(&e)),
            None => button_np.set_pos(world, Vec3::new(-0.63, 0.0, 0.8)),
        }
        button_np.set_x(world, -0.63);
        let z = f64::from(button_np.get_z(world)) - MOVE;
        button_np.set_z(world, z as f32);

        // Info button if provided
        let mut info_button_np = None;
        if let Some(info_button) = menu_button.info_button {
            self.bind_info(world, info_button, &menu_button.description);
            let np = info_button.0;
            np.reparent_to(world, canvas);
            align_to(world, np, button_np, CR, Some(CL), (0.0, 0.0)).unwrap_or_else(|e| raise(&e));
            let x = f64::from(np.get_x(world)) - 0.02;
            np.set_x(world, x as f32);
            info_button_np = Some(np);
        }

        // Create a parent for all the nodes
        let button_obj = canvas.attach_new_node(
            world,
            &format!("button_{}", menu_button.text.replace(' ', "_")),
        );
        button_np.reparent_to(world, button_obj);
        if let Some(np) = info_button_np {
            np.reparent_to(world, button_obj);
        }

        self.last_element = Some(button_np);
        self.elements.add(menu_button.clone());
        button_obj
    }

    /// `add_back_button(menu_back_button)`: fixed in the frame of the area, it
    /// does not scroll.
    pub fn add_back_button(
        &mut self,
        world: &mut World,
        menu_back_button: &MenuBackButton,
    ) -> NodePath {
        let button_np = menu_back_button.button.0;
        button_np.reparent_to(world, self.area.0);
        button_np.set_pos(world, Vec3::new(-0.92, 0.0, 0.22));
        self.elements.add(menu_back_button.clone());
        button_np
    }

    /// The layout that the dropdown, the checkbox and the input field share: the
    /// title under the last element, the control (placed by `place_control`), the
    /// info button left of the title. Returns the group node.
    #[allow(clippy::too_many_arguments)]
    fn add_labeled(
        &mut self,
        world: &mut World,
        title: Widget,
        control: Widget,
        control_name: String,
        group_name: String,
        info: Option<(Widget, &str)>,
        place_control: impl FnOnce(&mut World, NodePath, NodePath),
    ) -> NodePath {
        let canvas = self.canvas(world);
        let title_np = title.0;
        title_np.reparent_to(world, canvas);

        let control_np = control.0;
        control_np.set_name(world, &control_name);
        control_np.reparent_to(world, canvas);

        // Position the title
        match self.last_element {
            Some(last) => align_to(world, title_np, last, CT, Some(CB), (0.0, 0.0))
                .unwrap_or_else(|e| raise(&e)),
            None => title_np.set_pos(world, Vec3::new(-0.63, 0.0, 0.8)),
        }
        title_np.set_x(world, -0.63);
        let z = f64::from(title_np.get_z(world)) - MOVE;
        title_np.set_z(world, z as f32);

        place_control(world, control_np, title_np);

        // Info button if provided
        let mut info_button_np = None;
        if let Some((info_button, description)) = info {
            // Bind mouse hover to displaying button info
            self.bind_info(world, info_button, description);
            let np = info_button.0;
            np.reparent_to(world, canvas);
            // Align the info button next to the title it refers to
            align_to(world, np, title_np, CR, Some(CL), (0.0, 0.0)).unwrap_or_else(|e| raise(&e));
            // Then shift it over just a bit to give some space
            let x = f64::from(np.get_x(world)) - 0.02;
            np.set_x(world, x as f32);
            info_button_np = Some(np);
        }

        // Create a parent for all the nodes
        let obj = canvas.attach_new_node(world, &group_name);
        title_np.reparent_to(world, obj);
        control_np.reparent_to(world, obj);
        if let Some(np) = info_button_np {
            np.reparent_to(world, obj);
        }
        self.last_element = Some(control_np);
        obj
    }

    /// `add_dropdown(menu_dropdown)`: a dropdown menu with the given options.
    pub fn add_dropdown(&mut self, world: &mut World, menu_dropdown: &MenuDropdown) -> NodePath {
        let n = menu_dropdown.name.replace(' ', "_");
        let obj = self.add_labeled(
            world,
            menu_dropdown.title,
            menu_dropdown.dropdown,
            format!("dropdown-{}-{n}", self.name),
            format!("dropdown_{n}"),
            menu_dropdown
                .info_button
                .map(|b| (b, menu_dropdown.description.as_str())),
            |world, dropdown_np, title_np| {
                // Align the dropdown next to the title that refers to it
                align_to(world, dropdown_np, title_np, CL, Some(CR), (0.0, 0.0))
                    .unwrap_or_else(|e| raise(&e));
                // Then shift it over just a bit to give some space
                let x = f64::from(dropdown_np.get_x(world)) + 0.02;
                dropdown_np.set_x(world, x as f32);
                // Then shift it down a little to align the text
                let z = f64::from(dropdown_np.get_z(world)) - 0.005;
                dropdown_np.set_z(world, z as f32);
            },
        );
        self.elements.add(menu_dropdown.clone());
        obj
    }

    /// `add_checkbox(menu_checkbox)`: a checkbox with the given configuration.
    pub fn add_checkbox(&mut self, world: &mut World, menu_checkbox: &MenuCheckbox) -> NodePath {
        let n = menu_checkbox.name.replace(' ', "_");
        let obj = self.add_labeled(
            world,
            menu_checkbox.title,
            menu_checkbox.checkbox,
            format!("checkbox-{}-{n}", self.name),
            format!("checkbox_{n}"),
            menu_checkbox
                .info_button
                .map(|b| (b, menu_checkbox.description.as_str())),
            |world, checkbox_np, title_np| {
                // Align the checkbox next to the title that refers to it
                align_to(world, checkbox_np, title_np, CL, Some(CR), (0.0, 0.0))
                    .unwrap_or_else(|e| raise(&e));
                // Then shift it over just a bit to give some space
                let x = f64::from(checkbox_np.get_x(world)) + 0.02;
                checkbox_np.set_x(world, x as f32);
                // Then shift it down a little to align the text
                let z = f64::from(checkbox_np.get_z(world)) - 0.005;
                checkbox_np.set_z(world, z as f32);
            },
        );
        self.elements.add(menu_checkbox.clone());
        obj
    }

    /// `add_text(menu_text)`.
    pub fn add_text(&mut self, world: &mut World, menu_text: &MenuText) -> NodePath {
        let text_obj = menu_text.label.0;
        let canvas = self.canvas(world);
        text_obj.reparent_to(world, canvas);

        match self.last_element {
            Some(last) => align_to(world, text_obj, last, CT, Some(CB), (1.0, 1.0))
                .unwrap_or_else(|e| raise(&e)),
            None => text_obj.set_pos(world, Vec3::new(-0.7, 0.0, 0.8)),
        }
        text_obj.set_x(world, -0.7);

        self.last_element = Some(text_obj);
        self.elements.add(menu_text.clone());
        text_obj
    }

    /// `add_input(menu_input)`: a text input field with the given configuration.
    pub fn add_input(&mut self, world: &mut World, menu_input: &MenuInput) -> NodePath {
        let canvas = self.canvas(world);
        let message_np = menu_input.message.0;
        message_np.reparent_to(world, canvas);
        message_np.hide(world);

        let n = menu_input.name.replace(' ', "_");
        let obj = self.add_labeled(
            world,
            menu_input.title,
            menu_input.direct_entry,
            format!("input-{}-{n}", self.name),
            format!("input_{n}"),
            menu_input
                .info_button
                .map(|b| (b, menu_input.description.as_str())),
            |world, entry_np, title_np| {
                // Align the input field to the right of the title title that
                // refers to it.
                align_to(world, entry_np, title_np, CL, Some(CR), (0.5, 0.0))
                    .unwrap_or_else(|e| raise(&e));
                // Align the message field above the entry.
                align_to(world, message_np, entry_np, UL, Some(LL), (0.0, 0.04))
                    .unwrap_or_else(|e| raise(&e));
            },
        );
        self.elements.add(menu_input.clone());
        obj
    }

    /// `add_element(element)`.
    ///
    /// # Errors
    ///
    /// `NotImplementedError` for an element that is not a checkbox, a dropdown or
    /// an input field.
    pub fn add_element(&mut self, world: &mut World, element: &MenuElement) -> Result<NodePath> {
        match element {
            MenuElement::Checkbox(e) => Ok(self.add_checkbox(world, e)),
            MenuElement::Dropdown(e) => Ok(self.add_dropdown(world, e)),
            MenuElement::Input(e) => Ok(self.add_input(world, e)),
            _ => Err(Error::NotImplemented(String::new())),
        }
    }

    /// The handle of the hover state: what the handlers of the buttons share.
    pub fn hover(&self) -> HoverControl {
        HoverControl(self.hover.clone())
    }

    /// `_highlight_button(button, mouse_watcher)`: the button grows by a tenth.
    pub fn highlight_button(&self, world: &mut World, button: Widget) {
        self.hover().highlight_button(world, button);
    }

    /// `_unhighlight_button(mouse_watcher)`.
    pub fn unhighlight_button(&self, world: &mut World) {
        self.hover().unhighlight_button(world);
    }

    /// `_display_button_info(msg, mouse_watcher)`, with the mouse in `render2d`
    /// coordinates (`mouse_watcher.getMouse()`).
    pub fn display_button_info(&self, world: &mut World, msg: &str, mouse: Vec2) {
        self.hover().display_button_info(world, msg, mouse);
    }

    /// `_destroy_button_info(coords)`.
    pub fn destroy_button_info(&self, world: &mut World) {
        self.hover().destroy_button_info(world);
    }

    /// `highlighted_menu_button`.
    pub fn highlighted_menu_button(&self) -> Option<NodePath> {
        lock(&self.hover).highlighted_menu_button
    }

    /// `hover_msg`.
    pub fn hover_msg(&self) -> Option<Widget> {
        lock(&self.hover).hover_msg
    }
}

/// A handle of the hover state of a menu (`highlighted_menu_button` and
/// `hover_msg`), usable while the world is borrowed mutably.
#[derive(Clone)]
pub struct HoverControl(Arc<Mutex<HoverState>>);

impl HoverControl {
    /// `_highlight_button`.
    pub fn highlight_button(&self, world: &mut World, button: Widget) {
        highlight_button(world, &self.0, button);
    }

    /// `_unhighlight_button`.
    pub fn unhighlight_button(&self, world: &mut World) {
        unhighlight_button(world, &self.0);
    }

    /// `_display_button_info`.
    pub fn display_button_info(&self, world: &mut World, msg: &str, mouse: Vec2) {
        display_button_info(world, &self.0, msg, mouse);
    }

    /// `_destroy_button_info`.
    pub fn destroy_button_info(&self, world: &mut World) {
        destroy_button_info(world, &self.0);
    }

    /// `hover_msg`.
    pub fn hover_msg(&self) -> Option<Widget> {
        lock(&self.0).hover_msg
    }
}

fn highlight_button(world: &mut World, hover: &Arc<Mutex<HoverState>>, button: Widget) {
    lock(hover).highlighted_menu_button = Some(button.0);
    let scale = button.get_scale(world);
    // `getScale() * 11 / 10` in single precision vectors
    button.set_scale(world, scale * 11.0 / 10.0);
}

fn unhighlight_button(world: &mut World, hover: &Arc<Mutex<HoverState>>) {
    let highlighted = lock(hover).highlighted_menu_button;
    if let Some(np) = highlighted
        && alive(world, np)
    {
        let scale = np.get_scale(world);
        np.set_scale(world, scale * 10.0 / 11.0);
    }
}

/// Every call makes a new label and forgets the one before (upstream leaks it
/// when no exit event came in between).
fn display_button_info(world: &mut World, hover: &Arc<Mutex<HoverState>>, msg: &str, mouse: Vec2) {
    let (aspect2d, render2d) = {
        let g = world.resource::<Global>();
        (g.aspect2d, g.render2d)
    };
    let hover_msg = create_message(world, msg, INFO_COLOR, aspect2d);
    lock(hover).hover_msg = Some(hover_msg);

    let r2d = Vec3::new(mouse.x, 0.0, mouse.y);
    let a2d = aspect2d.get_relative_point(world, render2d, r2d);
    hover_msg.set_pos(world, a2d);
    let z = f64::from(hover_msg.get_z(world)) + INFO_SCALE * 2.0;
    hover_msg.set_z(world, z as f32);
}

fn destroy_button_info(world: &mut World, hover: &Arc<Mutex<HoverState>>) {
    let msg = lock(hover).hover_msg;
    if let Some(m) = msg {
        m.destroy(world);
    }
}

// ---------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------

/// A menu: `BaseMenu` plus the class attribute `name` and the abstract method
/// `populate`.
pub trait Menu: Send + Sync {
    /// The class attribute `name`.
    fn name(&self) -> &'static str {
        self.base().name
    }

    fn base(&self) -> &BaseMenu;

    fn base_mut(&mut self) -> &mut BaseMenu;

    /// `populate()`: adds the elements of the menu.
    fn populate(&mut self, world: &mut World);

    /// `show()`: `populate()`, then show the backdrop and the area.
    fn show(&mut self, world: &mut World) {
        self.populate(world);
        let base = self.base();
        base.area_backdrop.show(world);
        base.area.show(world);
    }

    /// `hide()`: hide the backdrop and the area, remove the elements.
    fn hide(&mut self, world: &mut World) {
        let base = self.base_mut();
        base.area_backdrop.hide(world);
        base.area.hide(world);
        base.clear_elements(world);
    }
}
