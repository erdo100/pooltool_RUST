//! Port of pooltool/ani/menu/__init__.py
//!
//! The menu package: `MenuNavigator` and `MenuRegistry`. Importing the package
//! registers `GameSetupMenu`, `MainMenu` and `SettingsMenu`; here a new
//! [`MenuRegistry`] holds them from the start.

pub mod _datatypes;
pub mod _factory;
pub mod _registry;
pub mod menus;

pub use _registry::{MenuNavigator, MenuRegistry};
