//! Port of pooltool/config/__init__.py
//!
//! Work package C13 (see `port/packages.md`, `port/settings.md`).
//!
//! The settings of pooltool: [`Settings`] with the three categories
//! [`GraphicsConfig`], [`GameplayConfig`] and [`SystemConfig`], the lazily
//! loading [`SettingsProxy`] and the global [`settings()`]. The menus generate
//! their widgets from the field tables (`GraphicsConfig::fields()` and
//! `GameplayConfig::fields()`), which replace `attrs.fields_dict` and
//! `field.metadata`.
//!
//! Differences from upstream, all recorded in `port/settings.md`:
//!
//! * the files live in the port's own directory (`paths`, deviation D2) and are
//!   created on first use, not at import (CONTRACT.md 2.11): `SettingsProxy::new`
//!   does no I/O, the first access reads (and creates or repairs) the file;
//! * [`SystemConfig::apply_settings`] returns the Panda3D PRC lines instead of
//!   calling `loadPrcFileData` (the GUI turns them into window settings);
//! * `graphics` has two more fields, `table_style` and `cloth` (deviation D1).
//!   Python ignores both keys when it reads the file and drops them when it
//!   rewrites it.
//!
//! Python's `SettingsProxy` is a subclass of `Settings` that overrides
//! `__getattribute__`; the port has accessor methods ([`SettingsProxy::graphics`],
//! [`SettingsProxy::gameplay`], [`SettingsProxy::system`]) that return copies of the
//! cached categories.

pub mod paths;

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use crate::error::{Error, Result};
use crate::game::datatypes::GameType;
use crate::objects::table::collection::TableName;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value, conversion};
use crate::utils::Run;

crate::str_enum! {
    /// `SettingsCategory`. Members must match the `Settings` attribute names.
    pub enum SettingsCategory {
        GRAPHICS = "graphics",
        GAMEPLAY = "gameplay",
        SYSTEM = "system",
    }
}
crate::str_enum_structure!(SettingsCategory);

crate::str_enum! {
    /// `DisplayType`; `auto()` gives the lower-case member name.
    pub enum DisplayType {
        NONE = "none",
        CHECKBOX = "checkbox",
        DROPDOWN = "dropdown",
        INTEGER = "integer",
        FLOAT = "float",
        STRING = "string",
    }
}
crate::str_enum_structure!(DisplayType);

crate::str_enum! {
    /// The style of the carom table (deviation D1, `port/settings.md` D.4).
    pub enum TableStyle {
        TOURNAMENT = "Tournament",
        BLACK_ASH_FLUTED = "Black ash, fluted legs",
        ANTHRACITE_CURVED = "Anthracite curved apron",
        BLACK_FRAME_V_LEGS = "Black frame, V legs",
    }
}
crate::str_enum_structure!(TableStyle);

impl TableStyle {
    /// The lower-case id of the style: the `carom_<id>` asset of
    /// `crates/carom_tables` (`assets/models/table/carom_<id>/carom_<id>.glb`).
    pub fn asset_id(self) -> &'static str {
        match self {
            TableStyle::TOURNAMENT => "tournament",
            TableStyle::BLACK_ASH_FLUTED => "black_ash_fluted",
            TableStyle::ANTHRACITE_CURVED => "anthracite_curved",
            TableStyle::BLACK_FRAME_V_LEGS => "black_frame_v_legs",
        }
    }
}

crate::str_enum! {
    /// The cloth color of the carom table (deviation D1, `port/settings.md` D.4).
    pub enum Cloth {
        BLUE = "Blue",
        GREEN = "Green",
        GREY = "Grey",
    }
}
crate::str_enum_structure!(Cloth);

impl Cloth {
    /// The key of the `carom_cloth_factors` extras of the carom `.glb` files.
    pub fn id(self) -> &'static str {
        match self {
            Cloth::BLUE => "blue",
            Cloth::GREEN => "green",
            Cloth::GREY => "grey",
        }
    }
}

/// `SettingsMetadata` (frozen, keyword-only). The strings are `'static`
/// because the tables below are constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsMetadata {
    /// `display_name`.
    pub display_name: &'static str,
    /// `description` (default `""`).
    pub description: &'static str,
    /// `category` (default `GRAPHICS`).
    pub category: SettingsCategory,
    /// `display_type` (default `NONE`).
    pub display_type: DisplayType,
}

impl SettingsMetadata {
    /// `SettingsMetadata(display_name=..., description=..., category=..., display_type=...)`.
    pub const fn new(
        display_name: &'static str,
        description: &'static str,
        category: SettingsCategory,
        display_type: DisplayType,
    ) -> Self {
        SettingsMetadata {
            display_name,
            description,
            category,
            display_type,
        }
    }
}

/// The type of a settings field (`attrs.Attribute.type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    /// `bool`.
    Bool,
    /// `int`.
    Int,
    /// `float`.
    Float,
    /// A `StrEnum` of the given class name (`GameType`, `TableName`, ...).
    Enum(&'static str),
}

impl FieldType {
    /// `str(field.type)` as Python prints it.
    pub fn python_name(self) -> String {
        match self {
            FieldType::Bool => "<class 'bool'>".to_string(),
            FieldType::Int => "<class 'int'>".to_string(),
            FieldType::Float => "<class 'float'>".to_string(),
            FieldType::Enum(cls) => format!("<enum '{cls}'>"),
        }
    }
}

/// A dynamically typed field value (what a menu widget reads and writes).
/// Enum members travel as their value string.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    /// `bool`.
    Bool(bool),
    /// `int`.
    Int(i64),
    /// `float`.
    Float(f64),
    /// A `StrEnum` value.
    Str(String),
}

impl SettingValue {
    fn type_error(&self, expected: &str) -> Error {
        let got = match self {
            SettingValue::Bool(_) => "bool",
            SettingValue::Int(_) => "int",
            SettingValue::Float(_) => "float",
            SettingValue::Str(_) => "str",
        };
        Error::Type(format!("expected {expected}, got {got}"))
    }

    fn into_bool(self) -> Result<bool> {
        match self {
            SettingValue::Bool(b) => Ok(b),
            other => Err(other.type_error("bool")),
        }
    }

    fn into_int(self) -> Result<i64> {
        match self {
            SettingValue::Int(i) => Ok(i),
            other => Err(other.type_error("int")),
        }
    }

    fn into_float(self) -> Result<f64> {
        match self {
            SettingValue::Float(f) => Ok(f),
            SettingValue::Int(i) => Ok(i as f64),
            other => Err(other.type_error("float")),
        }
    }

    fn into_str(self) -> Result<String> {
        match self {
            SettingValue::Str(s) => Ok(s),
            other => Err(other.type_error("str")),
        }
    }
}

/// One attrs field of a config class: what `attrs.fields_dict(cls)[name]` and
/// `field.metadata` give the menu factory, plus a getter and a setter on a
/// dynamic value (`port/settings.md` D.2).
pub struct FieldMeta<T: 'static> {
    /// The attribute name.
    pub name: &'static str,
    /// The attribute type.
    pub field_type: FieldType,
    /// `attrs` `init` flag; `false` fields are neither read from nor written to files.
    pub init: bool,
    /// The `SettingsMetadata` (`None` for the plain attrs fields of `SystemConfig`).
    pub metadata: Option<SettingsMetadata>,
    /// The default value.
    pub default: fn() -> SettingValue,
    /// The values a dropdown offers (every member of the enum, in declaration
    /// order); empty for other types.
    pub options: fn() -> Vec<&'static str>,
    /// `getattr(config, name)`.
    pub get: fn(&T) -> SettingValue,
    /// `setattr(config, name, value)`; a value of the wrong type or an unknown
    /// enum value is an error (Python does not check; the menus never pass one).
    pub set: fn(&mut T, SettingValue) -> Result<()>,
}

fn no_options() -> Vec<&'static str> {
    Vec::new()
}

macro_rules! bool_field {
    ($T:ident, $f:ident, $meta:expr) => {
        FieldMeta {
            name: stringify!($f),
            field_type: FieldType::Bool,
            init: true,
            metadata: $meta,
            default: || SettingValue::Bool($T::default().$f),
            options: no_options,
            get: |c| SettingValue::Bool(c.$f),
            set: |c, v| {
                c.$f = v.into_bool()?;
                Ok(())
            },
        }
    };
}

macro_rules! int_field {
    ($T:ident, $f:ident, $meta:expr) => {
        FieldMeta {
            name: stringify!($f),
            field_type: FieldType::Int,
            init: true,
            metadata: $meta,
            default: || SettingValue::Int($T::default().$f),
            options: no_options,
            get: |c| SettingValue::Int(c.$f),
            set: |c, v| {
                c.$f = v.into_int()?;
                Ok(())
            },
        }
    };
}

macro_rules! enum_field {
    ($T:ident, $f:ident, $E:ident, $meta:expr) => {
        FieldMeta {
            name: stringify!($f),
            field_type: FieldType::Enum(stringify!($E)),
            init: true,
            metadata: $meta,
            default: || SettingValue::Str($T::default().$f.value().to_string()),
            options: || $E::ALL.iter().map(|m| m.value()).collect(),
            get: |c| SettingValue::Str(c.$f.value().to_string()),
            set: |c, v| {
                c.$f = $E::from_value(&v.into_str()?)?;
                Ok(())
            },
        }
    };
}

const fn graphics(
    display_name: &'static str,
    description: &'static str,
    display_type: DisplayType,
) -> Option<SettingsMetadata> {
    Some(SettingsMetadata::new(
        display_name,
        description,
        SettingsCategory::GRAPHICS,
        display_type,
    ))
}

const fn gameplay(
    display_name: &'static str,
    description: &'static str,
    display_type: DisplayType,
) -> Option<SettingsMetadata> {
    Some(SettingsMetadata::new(
        display_name,
        description,
        SettingsCategory::GAMEPLAY,
        display_type,
    ))
}

// ---------------------------------------------------------------------------
// SystemConfig
// ---------------------------------------------------------------------------

/// `SystemConfig`: window and OpenGL settings, no menu.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemConfig {
    /// `show_frame_rate`.
    pub show_frame_rate: bool,
    /// `window_width`.
    pub window_width: i64,
    /// `sync_video`.
    pub sync_video: bool,
    /// `gl_check_errors`.
    pub gl_check_errors: bool,
    /// `gl_version_major`.
    pub gl_version_major: i64,
    /// `gl_version_minor`.
    pub gl_version_minor: i64,
    /// `aspect_ratio` (`init=False`: hard-coded 1.6, not in the file).
    pub aspect_ratio: f64,
}

impl Default for SystemConfig {
    fn default() -> Self {
        SystemConfig {
            show_frame_rate: true,
            window_width: 1400,
            sync_video: false,
            gl_check_errors: false,
            gl_version_major: 3,
            gl_version_minor: 2,
            aspect_ratio: 1.6,
        }
    }
}

static SYSTEM_FIELDS: [FieldMeta<SystemConfig>; 7] = [
    bool_field!(SystemConfig, show_frame_rate, None),
    int_field!(SystemConfig, window_width, None),
    bool_field!(SystemConfig, sync_video, None),
    bool_field!(SystemConfig, gl_check_errors, None),
    int_field!(SystemConfig, gl_version_major, None),
    int_field!(SystemConfig, gl_version_minor, None),
    FieldMeta {
        name: "aspect_ratio",
        field_type: FieldType::Float,
        init: false,
        metadata: None,
        default: || SettingValue::Float(SystemConfig::default().aspect_ratio),
        options: no_options,
        get: |c| SettingValue::Float(c.aspect_ratio),
        set: |c, v| {
            c.aspect_ratio = v.into_float()?;
            Ok(())
        },
    },
];

impl SystemConfig {
    /// The attrs fields in declaration order (`aspect_ratio` last, `init=False`).
    pub fn fields() -> &'static [FieldMeta<SystemConfig>] {
        &SYSTEM_FIELDS
    }

    /// `window_height`: `int(window_width / aspect_ratio)` (truncation).
    pub fn window_height(&self) -> i64 {
        (self.window_width as f64 / self.aspect_ratio) as i64
    }

    /// `apply_settings()`. Python calls `loadPrcFileData("", line)` for each of
    /// these lines; the port has no Panda3D, so the lines are returned (the
    /// GUI reads the window size, the frame-rate meter and the present mode
    /// from them or from the fields directly).
    pub fn apply_settings(&self) -> Vec<String> {
        let tf = |b: bool| if b { "#t" } else { "#f" };
        vec![
            format!("show-frame-rate-meter {}", tf(self.show_frame_rate)),
            format!("win-size {} {}", self.window_width, self.window_height()),
            "fullscreen #f".to_string(), // hard-coded, fullscreen broken
            format!("sync-video {}", tf(self.sync_video)),
            format!("gl-check-errors {}", tf(self.gl_check_errors)),
            format!(
                "gl-version {} {}",
                self.gl_version_major, self.gl_version_minor
            ),
        ]
    }
}

impl Structure for SystemConfig {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        // `aspect_ratio` has `init=False`: cattrs skips it.
        MapBuilder::new(fmt)
            .field("show_frame_rate", &self.show_frame_rate)
            .field("window_width", &self.window_width)
            .field("sync_video", &self.sync_video)
            .field("gl_check_errors", &self.gl_check_errors)
            .field("gl_version_major", &self.gl_version_major)
            .field("gl_version_minor", &self.gl_version_minor)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("SystemConfig", v, fmt)?;
        let d = SystemConfig::default();
        Ok(SystemConfig {
            show_frame_rate: f.opt("show_frame_rate", || d.show_frame_rate)?,
            window_width: f.opt("window_width", || d.window_width)?,
            sync_video: f.opt("sync_video", || d.sync_video)?,
            gl_check_errors: f.opt("gl_check_errors", || d.gl_check_errors)?,
            gl_version_major: f.opt("gl_version_major", || d.gl_version_major)?,
            gl_version_minor: f.opt("gl_version_minor", || d.gl_version_minor)?,
            aspect_ratio: d.aspect_ratio,
        })
    }
}

// ---------------------------------------------------------------------------
// GraphicsConfig
// ---------------------------------------------------------------------------

/// `GraphicsConfig`, with the two carom fields of deviation D1 at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphicsConfig {
    /// `room`.
    pub room: bool,
    /// `floor`.
    pub floor: bool,
    /// `table`.
    pub table: bool,
    /// `shadows`.
    pub shadows: bool,
    /// `shader`.
    pub shader: bool,
    /// `lights`.
    pub lights: bool,
    /// `max_lights`.
    pub max_lights: i64,
    /// `physical_based_rendering`.
    pub physical_based_rendering: bool,
    /// `debug`.
    pub debug: bool,
    /// `fps`.
    pub fps: i64,
    /// `fps_inactive`.
    pub fps_inactive: i64,
    /// `hud`.
    pub hud: bool,
    /// `table_style` (new, D1).
    pub table_style: TableStyle,
    /// `cloth` (new, D1).
    pub cloth: Cloth,
}

impl Default for GraphicsConfig {
    fn default() -> Self {
        GraphicsConfig {
            room: true,
            floor: true,
            table: true,
            shadows: false,
            shader: true,
            lights: true,
            max_lights: 13,
            physical_based_rendering: false,
            debug: false,
            fps: 45,
            fps_inactive: 5,
            hud: true,
            table_style: TableStyle::TOURNAMENT,
            cloth: Cloth::BLUE,
        }
    }
}

static GRAPHICS_FIELDS: [FieldMeta<GraphicsConfig>; 14] = [
    bool_field!(
        GraphicsConfig,
        room,
        graphics(
            "Room",
            "Whether to render the room or not.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GraphicsConfig,
        floor,
        graphics(
            "Floor",
            "Whether to render the floor or not.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GraphicsConfig,
        table,
        graphics(
            "Table",
            "Whether to render the table or not.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GraphicsConfig,
        shadows,
        graphics(
            "Environment Shadows",
            "Whether to render environmental shadows. Ball and cushion shadows are unaffected by this setting.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GraphicsConfig,
        shader,
        graphics(
            "Advanced Shader",
            "Whether to use the advanced shader. Uncheck for a cartoony visual effect.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GraphicsConfig,
        lights,
        graphics(
            "Lighting",
            "Whether to render scene lighting. When disabled, uses flat shading.",
            DisplayType::CHECKBOX
        )
    ),
    int_field!(
        GraphicsConfig,
        max_lights,
        graphics(
            "Maximum Lights",
            "Maximum number of dynamic lights that can be rendered simultaneously.",
            DisplayType::NONE
        )
    ),
    bool_field!(
        GraphicsConfig,
        physical_based_rendering,
        graphics(
            "Physically-Based Rendering",
            "Use PBR materials for more realistic lighting and surface appearance.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GraphicsConfig,
        debug,
        graphics(
            "Debug Visualizations",
            "Show collision shapes and debug wireframes for the table and cue.",
            DisplayType::CHECKBOX
        )
    ),
    int_field!(
        GraphicsConfig,
        fps,
        graphics(
            "Frame Rate",
            "Target frames per second when the application window is active.",
            DisplayType::INTEGER
        )
    ),
    int_field!(
        GraphicsConfig,
        fps_inactive,
        graphics(
            "Inactive Frame Rate",
            "Reduced frame rate when the application window loses focus to save resources.",
            DisplayType::NONE
        )
    ),
    bool_field!(
        GraphicsConfig,
        hud,
        graphics(
            "HUD Elements",
            "Show heads-up display elements like english indicator, power gauge, and stroke jack.",
            DisplayType::CHECKBOX
        )
    ),
    enum_field!(
        GraphicsConfig,
        table_style,
        TableStyle,
        graphics(
            "Carom Table",
            "Style of the carom table used for three-cushion and sum to three.",
            DisplayType::DROPDOWN
        )
    ),
    enum_field!(
        GraphicsConfig,
        cloth,
        Cloth,
        graphics(
            "Carom Cloth",
            "Cloth color of the carom table.",
            DisplayType::DROPDOWN
        )
    ),
];

impl GraphicsConfig {
    /// The attrs fields in declaration order, with their metadata.
    pub fn fields() -> &'static [FieldMeta<GraphicsConfig>] {
        &GRAPHICS_FIELDS
    }
}

impl Structure for GraphicsConfig {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("room", &self.room)
            .field("floor", &self.floor)
            .field("table", &self.table)
            .field("shadows", &self.shadows)
            .field("shader", &self.shader)
            .field("lights", &self.lights)
            .field("max_lights", &self.max_lights)
            .field("physical_based_rendering", &self.physical_based_rendering)
            .field("debug", &self.debug)
            .field("fps", &self.fps)
            .field("fps_inactive", &self.fps_inactive)
            .field("hud", &self.hud)
            .field("table_style", &self.table_style)
            .field("cloth", &self.cloth)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("GraphicsConfig", v, fmt)?;
        let d = GraphicsConfig::default();
        Ok(GraphicsConfig {
            room: f.opt("room", || d.room)?,
            floor: f.opt("floor", || d.floor)?,
            table: f.opt("table", || d.table)?,
            shadows: f.opt("shadows", || d.shadows)?,
            shader: f.opt("shader", || d.shader)?,
            lights: f.opt("lights", || d.lights)?,
            max_lights: f.opt("max_lights", || d.max_lights)?,
            physical_based_rendering: f
                .opt("physical_based_rendering", || d.physical_based_rendering)?,
            debug: f.opt("debug", || d.debug)?,
            fps: f.opt("fps", || d.fps)?,
            fps_inactive: f.opt("fps_inactive", || d.fps_inactive)?,
            hud: f.opt("hud", || d.hud)?,
            table_style: f.opt("table_style", || d.table_style)?,
            cloth: f.opt("cloth", || d.cloth)?,
        })
    }
}

// ---------------------------------------------------------------------------
// GameplayConfig
// ---------------------------------------------------------------------------

/// `GameplayConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct GameplayConfig {
    /// `game_type`.
    pub game_type: GameType,
    /// `table_name`.
    pub table_name: TableName,
    /// `enforce_rules`.
    pub enforce_rules: bool,
    /// `three_dimensional`.
    pub three_dimensional: bool,
    /// `cue_collision`.
    pub cue_collision: bool,
}

impl Default for GameplayConfig {
    fn default() -> Self {
        GameplayConfig {
            game_type: GameType::NINEBALL,
            table_name: TableName::SEVEN_FOOT_SHOWOOD,
            enforce_rules: false,
            three_dimensional: false,
            cue_collision: true,
        }
    }
}

static GAMEPLAY_FIELDS: [FieldMeta<GameplayConfig>; 5] = [
    enum_field!(
        GameplayConfig,
        game_type,
        GameType,
        gameplay(
            "Game Type",
            "Choose the type of pool game to play.",
            DisplayType::DROPDOWN
        )
    ),
    enum_field!(
        GameplayConfig,
        table_name,
        TableName,
        gameplay(
            "Table",
            "Select the table you wish to play on.",
            DisplayType::DROPDOWN
        )
    ),
    bool_field!(
        GameplayConfig,
        enforce_rules,
        gameplay(
            "Enforce Rules",
            "Whether to enforce game rules or allow free play.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GameplayConfig,
        three_dimensional,
        gameplay(
            "3D Physics",
            "Simulate balls in three dimensions: elevated strikes launch the ball, airborne balls bounce off the table, and cushion contacts respect the nose height. Uses the resolver_3d.yaml physics file.",
            DisplayType::CHECKBOX
        )
    ),
    bool_field!(
        GameplayConfig,
        cue_collision,
        gameplay(
            "Cue Collision",
            "If selected, the cue stick respects cushion and ball geometry, which constrains the cue's possible orientations. If unselected, the cuestick ignores all geometry.",
            DisplayType::NONE
        )
    ),
];

impl GameplayConfig {
    /// The attrs fields in declaration order, with their metadata.
    pub fn fields() -> &'static [FieldMeta<GameplayConfig>] {
        &GAMEPLAY_FIELDS
    }
}

impl Structure for GameplayConfig {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        // `GameType` has no `Structure` implementation (it lives in the
        // contract's file); the enum hook is the same: the value string.
        MapBuilder::new(fmt)
            .raw("game_type", Value::Str(self.game_type.value().to_string()))
            .field("table_name", &self.table_name)
            .field("enforce_rules", &self.enforce_rules)
            .field("three_dimensional", &self.three_dimensional)
            .field("cue_collision", &self.cue_collision)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("GameplayConfig", v, fmt)?;
        let d = GameplayConfig::default();
        let game_type = match f.raw("game_type") {
            None => d.game_type,
            Some(raw) => String::structure(raw, fmt)
                .and_then(|s| GameType::from_value(&s))
                .map_err(|e| {
                    f.validation_error(Error::Structure(format!(
                        "Structuring class GameplayConfig @ attribute game_type: {}: {}",
                        e.python_name(),
                        e.message()
                    )))
                })?,
        };
        Ok(GameplayConfig {
            game_type,
            table_name: f.opt("table_name", || d.table_name)?,
            enforce_rules: f.opt("enforce_rules", || d.enforce_rules)?,
            three_dimensional: f.opt("three_dimensional", || d.three_dimensional)?,
            cue_collision: f.opt("cue_collision", || d.cue_collision)?,
        })
    }
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// `Settings`: the three categories. None has a default inside the file: a
/// missing category is a structuring error.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    /// `graphics`.
    pub graphics: GraphicsConfig,
    /// `gameplay`.
    pub gameplay: GameplayConfig,
    /// `system`.
    pub system: SystemConfig,
}

impl Settings {
    /// `save(path)`: `conversion.unstructure_to(self, path)`.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        conversion().unstructure_to(self, path, None)
    }

    /// `apply_panda_settings()`: the PRC lines of [`SystemConfig::apply_settings`].
    pub fn apply_panda_settings(&self) -> Vec<String> {
        self.system.apply_settings()
    }

    /// `Settings.default()` is `Settings::default()`.
    ///
    /// `load(path)`: `conversion.structure_from(path, Settings)`.
    pub fn load(path: impl AsRef<Path>) -> Result<Settings> {
        conversion().structure_from::<Settings>(path, None)
    }

    /// `_attrs()`: the names of the categories.
    pub fn _attrs() -> [&'static str; 3] {
        ["graphics", "gameplay", "system"]
    }
}

impl Structure for Settings {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("graphics", &self.graphics)
            .field("gameplay", &self.gameplay)
            .field("system", &self.system)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("Settings", v, fmt)?;
        Ok(Settings {
            graphics: f.req("graphics")?,
            gameplay: f.req("gameplay")?,
            system: f.req("system")?,
        })
    }
}

// ---------------------------------------------------------------------------
// SettingsProxy
// ---------------------------------------------------------------------------

struct ProxyState {
    valid_cache: bool,
    /// `None` until the first access (the port reads lazily, D2).
    cache: Option<Settings>,
}

/// `SettingsProxy`: reads the settings file when first needed and again only
/// after its own [`SettingsProxy::write`] (quirk Q-O22: edits made by another
/// process are not seen, whatever the upstream docstring says).
pub struct SettingsProxy {
    /// The settings file.
    pub path: PathBuf,
    state: Mutex<ProxyState>,
}

impl SettingsProxy {
    /// `SettingsProxy(path)`. Reads nothing yet: the first access does what
    /// upstream's constructor does (CONTRACT.md 2.11).
    pub fn new(path: impl Into<PathBuf>) -> SettingsProxy {
        SettingsProxy {
            path: path.into(),
            state: Mutex::new(ProxyState {
                valid_cache: false,
                cache: None,
            }),
        }
    }

    /// `read()`: load from disk. A missing file is created with the defaults; a
    /// file that cannot be structured is moved to `.<name>` next to it
    /// (message on standard error) and replaced by the defaults.
    pub fn read(&self) -> Result<Settings> {
        if self.path.exists() {
            match Settings::load(&self.path) {
                Ok(cfg) => Ok(cfg),
                Err(e) => {
                    let name = self
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let dump_path = match self.path.parent() {
                        Some(parent) => parent.join(format!(".{name}")),
                        None => PathBuf::from(format!(".{name}")),
                    };
                    Run::new().info(
                        &format!(
                            "{} is malformed and can't be loaded. It is being replaced with a \
                             default working version. Your version has been moved to {} if you \
                             want to diagnose it. Here is the error:\n{}",
                            self.path.display(),
                            dump_path.display(),
                            e
                        ),
                        "cyan",
                    );
                    std::fs::rename(&self.path, &dump_path)?;
                    let cfg = Settings::default();
                    cfg.save(&self.path)?;
                    Ok(cfg)
                }
            }
        } else {
            let cfg = Settings::default();
            cfg.save(&self.path)?;
            Ok(cfg)
        }
    }

    /// The cached settings, read first if the cache is empty or was
    /// invalidated by `write` (`__getattribute__`).
    pub fn get(&self) -> Result<Settings> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if !state.valid_cache || state.cache.is_none() {
            state.cache = Some(self.read()?);
            state.valid_cache = true;
        }
        Ok(state.cache.clone().unwrap_or_default())
    }

    /// `settings.graphics`.
    pub fn graphics(&self) -> Result<GraphicsConfig> {
        Ok(self.get()?.graphics)
    }

    /// `settings.gameplay`.
    pub fn gameplay(&self) -> Result<GameplayConfig> {
        Ok(self.get()?.gameplay)
    }

    /// `settings.system`.
    pub fn system(&self) -> Result<SystemConfig> {
        Ok(self.get()?.system)
    }

    /// `with settings.write() as s: ...`: read the file, let `f` change the
    /// settings, save the whole file, invalidate the cache.
    ///
    /// Not exception safe, as upstream: if `f` panics, nothing is saved and
    /// the cache stays valid (Q-O22).
    pub fn write<R>(&self, f: impl FnOnce(&mut Settings) -> R) -> Result<R> {
        let mut settings_inst = self.read()?;
        let out = f(&mut settings_inst);
        settings_inst.save(&self.path)?;
        self.invalidate();
        Ok(out)
    }

    /// Like [`SettingsProxy::write`] for a body that can fail: an `Err` skips
    /// the save and leaves the cache alone, as a Python exception in the
    /// `with` body does.
    pub fn try_write<R>(&self, f: impl FnOnce(&mut Settings) -> Result<R>) -> Result<R> {
        let mut settings_inst = self.read()?;
        let out = f(&mut settings_inst)?;
        settings_inst.save(&self.path)?;
        self.invalidate();
        Ok(out)
    }

    fn invalidate(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.valid_cache = false;
    }
}

/// `settings = SettingsProxy(GENERAL_CONFIG)`, built on first use. The path is
/// fixed then: tests call `testkit::isolate_config()` before the first call.
pub fn settings() -> &'static SettingsProxy {
    static SETTINGS: LazyLock<SettingsProxy> =
        LazyLock::new(|| SettingsProxy::new(paths::general_config()));
    &SETTINGS
}
