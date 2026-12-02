//! Port of pooltool/ani/fonts/__init__.py
//!
//! The fonts of the interface: `HackNerdFontMono-Regular` (the default of
//! `CustomOnscreenText`), `LABTSECS` and `LABTSECW`, every `*.ttf` file of the
//! font folder (`pooltool::assets::font_dir`), loaded through Panda's font pool
//! (`Global.loader.loadFont`). Loading the same name twice returns the same
//! font, so a change made to it (the menu sets `setPixelsPerUnit(90)` on its
//! title font) is seen by every user.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy::prelude::*;
use pooltool::error::{Error, Result};

use crate::panda::text::{FontId, FontPool};

/// `DEFAULT`.
pub const DEFAULT: &str = "HackNerdFontMono-Regular";

/// `font_paths`: the file of every font by its stem, sorted by name.
pub fn font_paths() -> BTreeMap<String, PathBuf> {
    let mut paths = BTreeMap::new();
    if let Ok(entries) = std::fs::read_dir(pooltool::assets::font_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "ttf")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                paths.insert(stem.to_string(), path);
            }
        }
    }
    paths
}

/// `load_font(name)`: the font of that name (the default font for `None`).
///
/// Python asserts that the name is known; the assertion is an
/// [`Error::Assertion`] here, with the text of the original
/// (`name='x' is not a known font`).
pub fn load_font(world: &mut World, name: Option<&str>) -> Result<FontId> {
    let name = name.unwrap_or(DEFAULT);
    let paths = font_paths();
    if !paths.contains_key(DEFAULT) {
        return Err(Error::Assertion(format!("DEFAULT='{DEFAULT}' is missing")));
    }
    let Some(path) = paths.get(name) else {
        return Err(Error::Assertion(format!(
            "name='{name}' is not a known font"
        )));
    };
    world.init_resource::<FontPool>();
    world
        .resource_mut::<FontPool>()
        .load_font(path)
        .ok_or_else(|| Error::Io(format!("Unable to read font: {}", path.display())))
}

/// `print_font_names()`: the names of the fonts, in the form of a Python dict's keys.
pub fn font_names() -> String {
    let names: Vec<String> = font_paths().keys().map(|k| format!("'{k}'")).collect();
    format!("dict_keys([{}])", names.join(", "))
}

/// `print_font_names()`.
pub fn print_font_names() {
    println!("{}", font_names());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_fonts_are_known() {
        let paths = font_paths();
        for name in ["HackNerdFontMono-Regular", "LABTSECS", "LABTSECW"] {
            assert!(paths.contains_key(name), "{name}");
        }
    }

    #[test]
    fn an_unknown_font_asserts_with_the_original_text() {
        let mut world = World::new();
        let err = load_font(&mut world, Some("Comic")).unwrap_err();
        assert_eq!(err.python_name(), "AssertionError");
        assert!(err.to_string().contains("name='Comic' is not a known font"));
    }

    #[test]
    fn loading_twice_returns_the_same_font() {
        let mut world = World::new();
        let a = load_font(&mut world, Some("LABTSECW")).unwrap();
        let b = load_font(&mut world, Some("LABTSECW")).unwrap();
        let c = load_font(&mut world, None).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(
            world.resource::<FontPool>().get(c).get_name(),
            "HackNerdFontMono-Regular"
        );
    }
}
