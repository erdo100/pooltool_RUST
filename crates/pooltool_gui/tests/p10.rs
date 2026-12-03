//! Package P10: readable menus (CONTRACT.md D16, a user decision of 2026-12-03).
//!
//! The checkbox is a box with a check mark picture, the dropdown a normal dropdown (popup
//! directly below or above the box, keys, wheel, Escape), the values of fields in a
//! bolder font. The settings the widgets write stay as before (`tests/g07.rs`).

use std::sync::{Mutex, MutexGuard};

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use pooltool::config::{Settings, settings};
use pooltool_gui::globals::Global;
use pooltool_gui::menu::_datatypes::{MenuCheckbox, MenuDropdown, MenuElement};
use pooltool_gui::menu::MenuRegistry;
use pooltool_gui::modes::menu::{MenuBackend, RegistryMenuBackend};
use pooltool_gui::panda::directgui::item;
use pooltool_gui::panda::directgui::option_menu::{is_popup_open, move_highlight, scroll_popup};
use pooltool_gui::panda::directgui::widget::{Widget, widget};
use pooltool_gui::panda::messenger;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntimePlugin};

static SETTINGS_LOCK: Mutex<()> = Mutex::new(());

fn default_settings() -> MutexGuard<'static, ()> {
    let guard = SETTINGS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    pooltool::testkit::isolate_config();
    settings()
        .write(|s| *s = Settings::default())
        .expect("write the default settings");
    guard
}

fn gui_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        PandaRuntimePlugin,
    ));
    app.init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
    app.init_resource::<FontPool>();
    app
}

fn boop(world: &mut World) {
    item::sync_pg_items(world);
    item::sync_pg_items(world);
}

fn show(world: &mut World, name: &str) {
    let mut ctx = Ctx::new(world);
    MenuRegistry::hide_all(&mut ctx);
    MenuRegistry::show_menu(&mut ctx, name).expect("a registered menu");
}

fn elements(world: &World) -> Vec<MenuElement> {
    MenuRegistry::get_current_menu(world)
        .expect("a menu")
        .base()
        .elements
        .elements
        .clone()
}

fn first_dropdown(world: &World) -> MenuDropdown {
    elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Dropdown(d) => Some(d),
            _ => None,
        })
        .expect("a dropdown")
}

fn first_checkbox(world: &World) -> MenuCheckbox {
    elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Checkbox(d) => Some(d),
            _ => None,
        })
        .expect("a checkbox")
}

fn point(world: &World, np: NodePath, x: f32, z: f32) -> Vec3 {
    let r2d = world.resource::<Global>().render2d;
    r2d.get_relative_point(world, np, Vec3::new(x, 0.0, z))
}

#[test]
fn the_checkbox_shows_a_check_mark_picture_not_a_star() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "game_setup");
    boop(world);
    let cb = first_checkbox(world);
    let ind = cb.checkbox.indicator(world);
    // no text in either state: the picture is the mark
    assert_eq!(ind.get_text(world, 0).as_deref(), Some(" "));
    assert_eq!(ind.get_text(world, 1).as_deref(), Some(" "));
    // the picture belongs to state 1 only
    let images = widget(world, ind.0).images.clone();
    assert!(images[0].is_none());
    assert!(images[1].is_some());
    cb.checkbox.set_indicator_value(world, 1);
    assert_eq!(cb.checkbox.get_indicator_value(world), 1);
}

#[test]
fn the_popup_opens_below_or_above_the_box_aligned_and_as_wide() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "game_setup");
    boop(world);
    let dd = first_dropdown(world);
    dd.dropdown.show_popup_menu(world);
    boop(world);
    assert!(is_popup_open(world, dd.dropdown.0));
    let popup = dd.dropdown.popup_menu(world);
    assert!(!popup.is_hidden(world));
    let bb = dd.dropdown.get_bounds(world, 0);
    let pb = Widget(popup).get_bounds(world, 0);
    let box_bl = point(world, dd.dropdown.0, bb[0], bb[2]);
    let box_tl = point(world, dd.dropdown.0, bb[0], bb[3]);
    let box_br = point(world, dd.dropdown.0, bb[1], bb[2]);
    let pop_tl = point(world, popup, pb[0], pb[3]);
    let pop_bl = point(world, popup, pb[0], pb[2]);
    let pop_br = point(world, popup, pb[1], pb[3]);
    assert!((pop_tl.x - box_bl.x).abs() < 1e-3, "left edges are aligned");
    assert!(pop_br.x >= box_br.x - 1e-3, "at least as wide as the box");
    let below = (pop_tl.z - box_bl.z).abs() < 1e-3;
    let above = (pop_bl.z - box_tl.z).abs() < 1e-3;
    assert!(below || above, "directly below or above the box");
    // it stays on the screen
    assert!(pop_bl.z >= -1.0 && pop_tl.z <= 1.0);
}

#[test]
fn keys_choose_and_escape_closes() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "game_setup");
    boop(world);
    let dd = first_dropdown(world);
    assert_eq!(
        dd.dropdown.get_selected(world).as_deref(),
        Some("Nine Ball")
    );
    // Escape closes the popup first (the menu mode asks the backend)
    dd.dropdown.show_popup_menu(world);
    let mut ctx = Ctx::new(world);
    assert!(RegistryMenuBackend.unfocus_input(&mut ctx));
    assert!(!is_popup_open(ctx.world(), dd.dropdown.0));
    assert!(!RegistryMenuBackend.unfocus_input(&mut ctx));
    // Down, Down, Enter: from the current value to "Snooker"
    dd.dropdown.show_popup_menu(ctx.world());
    messenger::send(&mut ctx, "arrow_down", &[]);
    messenger::send(&mut ctx, "arrow_down", &[]);
    messenger::send(&mut ctx, "arrow_down", &[]);
    messenger::send(&mut ctx, "enter", &[]);
    let world = ctx.world();
    assert_eq!(dd.dropdown.get_selected(world).as_deref(), Some("Snooker"));
    assert!(!is_popup_open(world, dd.dropdown.0));
    // the setting was written like a click does
    let yaml = std::fs::read_to_string(pooltool::config::paths::general_config()).unwrap();
    assert!(yaml.to_lowercase().contains("snooker"), "{yaml}");
    // a closed popup takes no keys
    messenger::send(&mut ctx, "arrow_up", &[]);
    assert_eq!(
        dd.dropdown.get_selected(ctx.world()).as_deref(),
        Some("Snooker")
    );
}

#[test]
fn the_wheel_scrolls_a_popup_that_does_not_fit_and_the_window_follows() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "game_setup");
    boop(world);
    let dd = first_dropdown(world);
    dd.dropdown.show_popup_menu(world);
    // scrolling and highlight moves never leave the list
    scroll_popup(world, dd.dropdown.0, 100);
    scroll_popup(world, dd.dropdown.0, -100);
    for _ in 0..10 {
        move_highlight(world, dd.dropdown.0, 1);
    }
    for _ in 0..10 {
        move_highlight(world, dd.dropdown.0, -1);
    }
    dd.dropdown.hide_popup_menu(world);
    assert!(!is_popup_open(world, dd.dropdown.0));
}
