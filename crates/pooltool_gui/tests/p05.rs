//! Package P05: what earlier packages left.
//!
//! * the non-real-time clock reports Panda's frame times (`ClockObject::tick`: the epoch
//!   plus the frame count over the frame rate, not a running sum of `dt`), checked
//!   against every `now` and `now_after` of `fixtures/g11/playback.json`;
//! * the widget tasks (`pgMouse`, `pgSync`) are installed when the app is built, not by the
//!   first menu: a widget outside every menu is live.
//!
//! The ignored placeholders of G12 and G15 and the traces they named are in `g12.rs`,
//! `g15.rs` and `g16_traces.rs`.

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use pooltool::testkit::fixtures::load_json;
use pooltool_gui::animate::install_startup_tasks;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::clock::{Clock, ClockMode};
use pooltool_gui::panda::directgui::mouse::PgMouse;
use pooltool_gui::panda::directgui::scroll::ScrolledFrameOptions;
use pooltool_gui::panda::directgui::widget::Widget;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, PandaRuntimePlugin};
use pooltool_gui::tasks;

// ---------------------------------------------------------------------------
// The clock
// ---------------------------------------------------------------------------

/// The generator of the fixture sets the mode once, then `set_dt` before every case, and
/// reads `get_frame_time()` before and after every `tick()`; the clock is never reset, so
/// the epoch moves with every `set_dt` exactly as in Panda.
#[test]
fn non_real_time_clock_reports_the_frame_times_of_panda() {
    let fixture = load_json("g11/playback.json");
    let mut clock = Clock::new();
    clock.set_mode(ClockMode::NonRealTime);
    let (mut checked, mut cases) = (0, 0);
    for case in fixture["cases"].as_array().unwrap() {
        let name = case["in"]["name"].as_str().unwrap();
        clock.set_dt(case["in"]["dt"].as_f64().unwrap());
        let out = &case["out"];
        assert_eq!(
            clock.frame_time(),
            out["frame_time0"].as_f64().unwrap(),
            "{name}: the frame time before the first frame"
        );
        for frame in out["frames"].as_array().unwrap() {
            let f = frame["f"].as_u64().unwrap();
            assert_eq!(
                clock.frame_time(),
                frame["now"].as_f64().unwrap(),
                "{name}, frame {f}: now"
            );
            clock.tick();
            assert_eq!(
                clock.frame_time(),
                frame["now_after"].as_f64().unwrap(),
                "{name}, frame {f}: now after the tick"
            );
            checked += 2;
        }
        cases += 1;
    }
    assert_eq!(cases, 30);
    assert_eq!(checked, 2 * 2600);
}

#[test]
fn forty_ticks_of_a_tenth_are_exactly_four() {
    let mut clock = Clock::new();
    clock.set_mode(ClockMode::NonRealTime);
    clock.set_dt(0.1);
    for _ in 0..40 {
        clock.tick();
    }
    // a running sum of 0.1 gives 4.000000000000002
    assert_eq!(clock.frame_time(), 4.0);
    assert_eq!(clock.frame_count(), 40);
    assert_eq!(clock.dt(), 0.1);
}

/// `set_dt` and `set_mode` keep the frame time where it is and continue from there.
#[test]
fn changing_dt_or_mode_does_not_move_the_frame_time() {
    let mut clock = Clock::new();
    clock.set_mode(ClockMode::NonRealTime);
    clock.set_dt(0.25);
    for _ in 0..6 {
        clock.tick();
    }
    assert_eq!(clock.frame_time(), 1.5);
    clock.set_dt(0.5);
    assert_eq!(clock.frame_time(), 1.5);
    assert_eq!(clock.dt(), 0.5);
    clock.tick();
    assert_eq!(clock.frame_time(), 2.0);
    // out of the mode and back in: the epoch is made again from the frame time
    clock.set_mode(ClockMode::Normal);
    clock.set_mode(ClockMode::NonRealTime);
    assert_eq!(clock.frame_time(), 2.0);
    clock.tick();
    assert_eq!(clock.frame_time(), 2.5);
    // Panda refuses a zero dt and a zero rate
    clock.set_dt(0.0);
    clock.set_frame_rate(0.0);
    assert_eq!(clock.frame_rate(), 2.0);
}

// ---------------------------------------------------------------------------
// The widget tasks of the start-up
// ---------------------------------------------------------------------------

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

fn count_tasks(app: &mut App, name: &str) -> usize {
    let mut ctx = Ctx::new(app.world_mut());
    usize::from(tasks::has(&mut ctx, name))
}

/// A scrolled frame of the HUD or an overlay: the canvas moves to the top of the frame
/// when `pgSync` has laid it out (frame [-0.5, 0.5], canvas [-1, 1] x [-3, 1]: the top
/// of the canvas goes to z = 0.5, so the canvas origin is 0.5 - 1 = -0.5 down).
fn canvas_z(app: &mut App) -> f32 {
    let world = app.world_mut();
    let aspect2d = world.resource::<Global>().aspect2d;
    let mut o = ScrolledFrameOptions::default();
    o.base.frame_size = Some([-1.0, 1.0, -0.5, 0.5]);
    o.canvas_size = [-1.0, 1.0, -3.0, 1.0];
    o.base.parent = Some(aspect2d);
    let frame = Widget::new_scrolled_frame(world, o);
    app.update();
    app.update();
    frame.get_canvas(app.world()).get_pos(app.world()).z
}

#[test]
fn the_app_installs_the_widget_tasks_itself_and_a_second_install_changes_nothing() {
    let mut app = gui_app();
    assert_eq!(count_tasks(&mut app, "pgMouse"), 0, "nothing before");
    install_startup_tasks(app.world_mut());
    assert_eq!(count_tasks(&mut app, "pgMouse"), 1);
    assert_eq!(count_tasks(&mut app, "pgSync"), 1);
    assert!(app.world().contains_resource::<PgMouse>());

    // what the first menu does (`BaseMenu::new`), and the app a second time
    pooltool_gui::panda::directgui::mouse::install(app.world_mut());
    install_startup_tasks(app.world_mut());
    assert_eq!(count_tasks(&mut app, "pgMouse"), 1);
    assert_eq!(count_tasks(&mut app, "pgSync"), 1);
    let tasks = {
        let rt = app.world().resource::<pooltool_gui::panda::PandaRuntime>();
        rt.task_mgr.all_task_names()
    };
    assert_eq!(tasks.iter().filter(|n| *n == "pgMouse").count(), 1);
    assert_eq!(tasks.iter().filter(|n| *n == "pgSync").count(), 1);
}

#[test]
fn a_widget_outside_every_menu_is_laid_out_once_the_app_is_built() {
    // without the install a scrolled frame keeps its canvas where it was made ...
    let mut dead = gui_app();
    let z_dead = canvas_z(&mut dead);

    // ... with the install of the start-up (no menu was ever built) it is laid out
    let mut live = gui_app();
    install_startup_tasks(live.world_mut());
    let z_live = canvas_z(&mut live);

    assert!(
        (z_live + 0.5).abs() < 1e-5,
        "the canvas is moved below the top of the frame: {z_live}"
    );
    assert!(
        (z_dead - z_live).abs() > 1e-3,
        "without the tasks nothing lays it out ({z_dead})"
    );
}
