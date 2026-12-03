//! Package P02: the menus look like pooltool's.
//!
//! * the game does not install the `pgSync` task itself: the first menu does, and the
//!   canvas of its scrolled area is laid out (title inside the frame, scroll bar at
//!   the right edge, not a stripe through the window);
//! * a scissor (`ScissorRect`) cuts the geometry below it, and the regions of the
//!   mouse: what a scrolled frame hides cannot be clicked.

use std::sync::{Mutex, MutexGuard};

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use pooltool::config::{Settings, settings};
use pooltool_gui::globals::Global;
use pooltool_gui::menu::MenuRegistry;
use pooltool_gui::panda::directgui::item::{self, ScissorRect};
use pooltool_gui::panda::directgui::mouse::collect_regions;
use pooltool_gui::panda::directgui::widget::{Widget, WidgetOptions};
use pooltool_gui::panda::gui2d::{CardMaker, get_tight_bounds, sync_gui2d};
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntimePlugin};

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

static SETTINGS_LOCK: Mutex<()> = Mutex::new(());

fn default_settings() -> MutexGuard<'static, ()> {
    let guard = SETTINGS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    pooltool::testkit::isolate_config();
    settings()
        .write(|s| *s = Settings::default())
        .expect("write the default settings");
    guard
}

fn find_named(world: &World, root: NodePath, name: &str) -> Option<NodePath> {
    let mut stack = vec![root];
    while let Some(np) = stack.pop() {
        if np.get_name(world) == name {
            return Some(np);
        }
        stack.extend(np.get_children(world));
    }
    None
}

#[test]
fn the_first_menu_installs_the_widget_tasks_and_lays_out_its_canvas() {
    let _guard = default_settings();
    let mut app = gui_app();
    {
        let mut ctx = Ctx::new(app.world_mut());
        MenuRegistry::show_menu(&mut ctx, "main_menu").expect("main menu");
    }
    // no `mouse::install` here: the menu does it
    app.update();
    app.update();
    let world = app.world();
    let render2d = world.resource::<Global>().render2d;
    let menu = MenuRegistry::get_current_menu(world).expect("a menu on show");
    let area = menu.base().area;
    let canvas = area.get_canvas(world);
    // Python: the canvas is [-1, 1] x [-3, 1] in a frame of [-0.9, 0.3]: the top of
    // the canvas is at z = 0.3, so the canvas is 0.7 down.
    let pos = canvas.get_pos(world);
    assert!(
        (pos.z + 0.7).abs() < 1e-5,
        "the canvas is moved to the top of the frame: {pos:?}"
    );
    // the vertical scroll bar sits at the right edge of the frame, not through the middle
    let bar = area.vertical_scroll(world);
    let f = item::get_frame(world, bar.0);
    assert!(
        (f[1] - 1.0).abs() < 1e-5 && (f[0] - 0.96).abs() < 1e-5,
        "{f:?}"
    );
    // the title is inside the frame: z = 0.8 on the canvas is 0.1 on the screen
    let title = find_named(world, canvas, "title_main_menu").expect("the title group");
    let z = title.get_pos_of(world, render2d).z;
    assert!(
        z < 0.3 && z > -0.9,
        "the title is inside the frame, z = {z}"
    );
}

#[test]
fn a_scissor_cuts_the_geometry_below_it() {
    let mut app = gui_app();
    let world = app.world_mut();
    let render2d = world.resource::<Global>().render2d;
    let holder = render2d.attach_new_node(world, "holder");
    let mut cm = CardMaker::new("card");
    cm.set_frame(-0.5, 0.5, -0.5, 0.5);
    let card = cm.generate(world);
    card.reparent_to(world, holder);
    sync_gui2d(world);
    let (min, max) = get_tight_bounds(world, card).expect("geometry");
    assert_eq!((min.x, max.x, min.z, max.z), (-0.5, 0.5, -0.5, 0.5));

    // the scissor is given in the frame of the holder's parent
    world
        .entity_mut(holder.entity().unwrap())
        .insert(ScissorRect([-0.25, 0.75, -1.0, 0.1]));
    sync_gui2d(world);
    let (min, max) = get_tight_bounds(world, card).expect("geometry");
    let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
    assert!(near(min.x, -0.25) && near(max.x, 0.5), "{min} {max}");
    assert!(near(min.z, -0.5) && near(max.z, 0.1), "{min} {max}");

    // a card wholly outside has nothing left
    holder.set_pos(world, Vec3::new(3.0, 0.0, 0.0));
    sync_gui2d(world);
    assert!(
        get_tight_bounds(world, card).is_none(),
        "nothing of a card outside the scissor is left"
    );

    // without the scissor the whole card is back
    holder.set_pos(world, Vec3::ZERO);
    world
        .entity_mut(holder.entity().unwrap())
        .remove::<ScissorRect>();
    sync_gui2d(world);
    let (min, max) = get_tight_bounds(world, card).expect("geometry");
    assert_eq!((min.x, max.x, min.z, max.z), (-0.5, 0.5, -0.5, 0.5));
}

#[test]
fn a_click_past_the_clip_of_a_scrolled_frame_does_not_reach_hidden_content() {
    let mut app = gui_app();
    let world = app.world_mut();
    let aspect2d = world.resource::<Global>().aspect2d;
    let mut o = pooltool_gui::panda::directgui::scroll::ScrolledFrameOptions::default();
    o.base.frame_size = Some([-1.0, 1.0, -0.5, 0.5]);
    o.canvas_size = [-1.0, 1.0, -3.0, 1.0];
    o.base.parent = Some(aspect2d);
    let sf = Widget::new_scrolled_frame(world, o);
    let canvas = sf.get_canvas(world);
    let mut inside = WidgetOptions::button();
    inside.parent = Some(canvas);
    inside.frame_size = Some([-0.1, 0.1, -0.1, 0.1]);
    inside.pos = Some(Vec3::new(0.0, 0.0, 0.8));
    let inside = Widget::new_button(world, inside);
    let mut hidden = WidgetOptions::button();
    hidden.parent = Some(canvas);
    hidden.frame_size = Some([-0.1, 0.1, -0.1, 0.1]);
    hidden.pos = Some(Vec3::new(0.0, 0.0, -2.5));
    let hidden = Widget::new_button(world, hidden);
    pooltool_gui::panda::directgui::mouse::install(world);
    app.update();
    app.update();
    let regions = collect_regions(app.world());
    let has = |w: Widget| regions.iter().any(|r| r.np == w.0);
    assert!(has(inside), "the frame inside the clip can be reached");
    assert!(!has(hidden), "the frame below the clip cannot");
}
