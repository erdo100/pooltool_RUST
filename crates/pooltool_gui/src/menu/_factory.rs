//! Port of pooltool/ani/menu/_factory.py
//!
//! Makes the menu elements of a settings category from its fields. Python reads
//! `attrs.fields_dict(obj.__class__)` and the metadata of every field; the port
//! reads the field table that C13 wrote (`GraphicsConfig::fields()`,
//! `GameplayConfig::fields()`), which also has the getter and the setter that
//! `getattr` and `setattr` stand for.
//!
//! * `create_elements_from_dataclass` is a generator in Python: each element is
//!   made when the caller asks for it, and the caller adds it to the menu before
//!   it asks for the next. Here the function calls `f` with each element in turn,
//!   which keeps that order.
//! * `field.type` must be the real enum class in Python (upstream quirk: it only
//!   is because cattrs resolves the type annotations as a side effect). The
//!   dropdown reads the members from the field table.
//! * The string input can never be made: no field has the type `str`, so its
//!   command raises `TypeError` for every input (as in Python for every field
//!   that exists). Likewise the float input is used by no field.

use std::sync::Arc;

use bevy::prelude::*;
use pooltool::compat::python::{float_repr, int_from_float};
use pooltool::config::{
    DisplayType, FieldMeta, FieldType, GameplayConfig, GraphicsConfig, SettingValue,
    SettingsCategory, SettingsMetadata, settings,
};
use pooltool::error::{Error, Result};

use super::_datatypes::{
    BUTTON_FONT, BoolCommand, InputCommand, MenuCheckbox, MenuDropdown, MenuElement, MenuInput,
    StrCommand, TITLE_FONT,
};
use crate::panda::Ctx;

/// A settings category that the factory can write to: the part of `Settings`
/// that `getattr(s, field_metadata.category)` names.
pub trait ConfigSection: Sized + 'static {
    /// `getattr(s, category)`.
    fn section_mut(
        settings: &mut pooltool::config::Settings,
        category: SettingsCategory,
    ) -> &mut Self;
}

impl ConfigSection for GraphicsConfig {
    fn section_mut(s: &mut pooltool::config::Settings, category: SettingsCategory) -> &mut Self {
        assert_eq!(
            category,
            SettingsCategory::GRAPHICS,
            "field of another category"
        );
        &mut s.graphics
    }
}

impl ConfigSection for GameplayConfig {
    fn section_mut(s: &mut pooltool::config::Settings, category: SettingsCategory) -> &mut Self {
        assert_eq!(
            category,
            SettingsCategory::GAMEPLAY,
            "field of another category"
        );
        &mut s.gameplay
    }
}

/// `create_elements_from_dataclass(obj)`: for every field that has a display
/// type other than `NONE` (and is not named in `skip`), makes its element and
/// calls `f(ctx, element, field)`.
///
/// `skip` has no counterpart in Python. The settings menu of this port shows two
/// dropdowns more than Python's (deviation D1: `table_style` and `cloth`); the
/// tests skip them to compare the menu with the Python layout.
pub fn create_elements_from_dataclass<T: ConfigSection>(
    ctx: &mut Ctx,
    obj: &T,
    fields: &'static [FieldMeta<T>],
    skip: &[&str],
    mut f: impl FnMut(&mut Ctx, MenuElement, &'static FieldMeta<T>),
) {
    for field in fields {
        let metadata = metadata_of(field);
        if metadata.display_type == DisplayType::NONE || skip.contains(&field.name) {
            continue;
        }
        let element = create_menu_element(ctx, obj, field).unwrap_or_else(|e| {
            panic!("{}: {}", e.python_name(), e.message());
        });
        f(ctx, element, field);
    }
}

/// `SettingsMetadata(**field.metadata)`: a field without metadata is a
/// `TypeError` in Python.
fn metadata_of<T>(field: &FieldMeta<T>) -> SettingsMetadata {
    field.metadata.unwrap_or_else(|| {
        panic!(
            "TypeError: SettingsMetadata.__init__() missing 1 required keyword-only argument: 'display_name' ({})",
            field.name
        )
    })
}

/// `repr(SettingsMetadata)` as attrs writes it.
fn metadata_repr(m: &SettingsMetadata) -> String {
    format!(
        "SettingsMetadata(display_name='{}', description='{}', category=<SettingsCategory.{}: '{}'>, display_type=<DisplayType.{}: '{}'>)",
        m.display_name,
        m.description,
        m.category.name(),
        m.category.value(),
        m.display_type.name(),
        m.display_type.value()
    )
}

/// `float(value)` of a Python string.
///
/// # Errors
///
/// `ValueError` as Python words it.
pub fn python_float(s: &str) -> Result<f64> {
    let bad = || Error::Value(format!("could not convert string to float: '{s}'"));
    let t = s.trim();
    let lower = t.to_ascii_lowercase();
    let (neg, body) = match lower.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, lower.strip_prefix('+').unwrap_or(&lower)),
    };
    let magnitude = match body {
        "inf" | "infinity" => f64::INFINITY,
        "nan" => f64::NAN,
        _ => {
            // Underscores are allowed between digits only.
            let bytes = body.as_bytes();
            let ok_us = !body.starts_with('_')
                && !body.ends_with('_')
                && !body.contains("__")
                && bytes.windows(2).all(|w| {
                    !(w[0] == b'_' && !w[1].is_ascii_digit())
                        && !(w[1] == b'_' && !w[0].is_ascii_digit())
                });
            if !ok_us || body.is_empty() || body.starts_with(['+', '-']) {
                return Err(bad());
            }
            let cleaned: String = body.chars().filter(|c| *c != '_').collect();
            let valid = cleaned
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-'));
            if !valid {
                return Err(bad());
            }
            cleaned.parse::<f64>().map_err(|_| bad())?
        }
    };
    Ok(if neg { -magnitude } else { magnitude })
}

/// `int(float(value))`.
///
/// # Errors
///
/// `ValueError` for text that is not a number and for NaN, `OverflowError` for
/// infinity, with the Python messages.
pub fn python_int_of_float(value: &str) -> Result<i64> {
    let x = python_float(value)?;
    if x.is_nan() {
        return Err(Error::Value("cannot convert float NaN to integer".into()));
    }
    int_from_float(x)
}

/// Writes one field: `with settings.write() as s: setattr(getattr(s,
/// field_metadata.category), field.name, value)`.
fn write_field<T: ConfigSection>(
    field: &'static FieldMeta<T>,
    category: SettingsCategory,
    value: SettingValue,
) -> Result<()> {
    settings().try_write(|s| (field.set)(T::section_mut(s, category), value))
}

fn _create_checkbox<T: ConfigSection>(
    ctx: &mut Ctx,
    field: &'static FieldMeta<T>,
    field_metadata: SettingsMetadata,
    current_value: &SettingValue,
) -> MenuCheckbox {
    let category = field_metadata.category;
    let update_bool: BoolCommand =
        Arc::new(move |_ctx, value| write_field(field, category, SettingValue::Bool(value)));
    let SettingValue::Bool(initial_state) = current_value else {
        panic!("TypeError: checkbox field {} is not a bool", field.name);
    };
    MenuCheckbox::create(
        ctx.world(),
        field_metadata.display_name,
        *initial_state,
        field_metadata.description,
        Some(update_bool),
        TITLE_FONT,
        BUTTON_FONT,
    )
}

fn _create_dropdown<T: ConfigSection>(
    ctx: &mut Ctx,
    field: &'static FieldMeta<T>,
    field_metadata: SettingsMetadata,
    current_value: &SettingValue,
) -> MenuDropdown {
    let category = field_metadata.category;
    let update_enum: StrCommand = Arc::new(move |_ctx, value| {
        write_field(field, category, SettingValue::Str(value.to_string()))
    });
    let options = (field.options)();
    let initial = match current_value {
        SettingValue::Str(s) => Some(s.as_str()),
        _ => None,
    };
    MenuDropdown::from_enum(
        ctx.world(),
        field_metadata.display_name,
        &options,
        initial,
        field_metadata.description,
        Some(update_enum),
        TITLE_FONT,
        BUTTON_FONT,
    )
}

fn _create_integer_input<T: ConfigSection>(
    ctx: &mut Ctx,
    field: &'static FieldMeta<T>,
    field_metadata: SettingsMetadata,
    current_value: &SettingValue,
) -> MenuInput {
    let category = field_metadata.category;
    let process_input: InputCommand = Arc::new(move |_ctx, value| {
        let numeric_value = match python_int_of_float(value) {
            Ok(v) => v,
            // `except ValueError: raise TypeError(...)`; an OverflowError is
            // not caught
            Err(Error::Value(_)) => return Err(Error::Type("Error. Not an integer.".into())),
            Err(e) => return Err(e),
        };
        write_field(field, category, SettingValue::Int(numeric_value))?;
        Ok(numeric_value.to_string())
    });
    MenuInput::create(
        ctx.world(),
        field_metadata.display_name,
        &display_value(current_value),
        field_metadata.description,
        process_input,
        TITLE_FONT,
        BUTTON_FONT,
        10.0,
    )
}

fn _create_float_input<T: ConfigSection>(
    ctx: &mut Ctx,
    field: &'static FieldMeta<T>,
    field_metadata: SettingsMetadata,
    current_value: &SettingValue,
) -> MenuInput {
    let category = field_metadata.category;
    let process_input: InputCommand = Arc::new(move |_ctx, value| {
        let numeric_value =
            python_float(value).map_err(|_| Error::Type("Error. Not a float.".into()))?;
        write_field(field, category, SettingValue::Float(numeric_value))?;
        Ok(float_repr(numeric_value))
    });
    MenuInput::create(
        ctx.world(),
        field_metadata.display_name,
        &display_value(current_value),
        field_metadata.description,
        process_input,
        TITLE_FONT,
        BUTTON_FONT,
        10.0,
    )
}

fn _create_string_input<T: ConfigSection>(
    ctx: &mut Ctx,
    _field: &'static FieldMeta<T>,
    field_metadata: SettingsMetadata,
    current_value: &SettingValue,
) -> MenuInput {
    // `if field.type is not str: raise TypeError(...)`: no field of the settings
    // has the type `str` (`FieldType` has no such member), so this is always the
    // outcome; the length check and the write that follow it in Python cannot
    // be reached.
    let process_input: InputCommand =
        Arc::new(move |_ctx, value| Err(Error::Type(format!("{value} must be a string."))));
    MenuInput::create(
        ctx.world(),
        field_metadata.display_name,
        &display_value(current_value),
        field_metadata.description,
        process_input,
        TITLE_FONT,
        BUTTON_FONT,
        10.0,
    )
}

/// `str(current_value)`.
fn display_value(v: &SettingValue) -> String {
    match v {
        SettingValue::Bool(b) => (if *b { "True" } else { "False" }).to_string(),
        SettingValue::Int(i) => i.to_string(),
        SettingValue::Float(f) => float_repr(*f),
        SettingValue::Str(s) => s.clone(),
    }
}

/// `create_menu_element(obj, field)`: creates a menu element from a settings
/// field. An opinionated function that adds generic callbacks.
///
/// # Errors
///
/// `ValueError` for a field whose display type is `NONE`.
pub fn create_menu_element<T: ConfigSection>(
    ctx: &mut Ctx,
    obj: &T,
    field: &'static FieldMeta<T>,
) -> Result<MenuElement> {
    let current_value = (field.get)(obj);
    let field_metadata = metadata_of(field);
    let _ = FieldType::Bool;

    Ok(match field_metadata.display_type {
        DisplayType::NONE => {
            return Err(Error::Value(format!(
                "Field display type is set to NONE: {}",
                metadata_repr(&field_metadata)
            )));
        }
        DisplayType::CHECKBOX => {
            _create_checkbox(ctx, field, field_metadata, &current_value).into()
        }
        DisplayType::DROPDOWN => {
            _create_dropdown(ctx, field, field_metadata, &current_value).into()
        }
        DisplayType::INTEGER => {
            _create_integer_input(ctx, field, field_metadata, &current_value).into()
        }
        DisplayType::FLOAT => {
            _create_float_input(ctx, field, field_metadata, &current_value).into()
        }
        DisplayType::STRING => {
            _create_string_input(ctx, field, field_metadata, &current_value).into()
        }
    })
}
