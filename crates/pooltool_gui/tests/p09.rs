//! Package P09: a window the operating system will not resize.
//!
//! A maximized window cannot take the size `window_task` asks for (it holds the aspect
//! ratio 1.6; a maximized client area is not at 1.6). The operating system answers with
//! the size it keeps. The game must not ask again for ever, must follow the real size,
//! and must map the mouse with it.
//!
//! The "operating system" of these tests is a system that, whenever the window's
//! resolution differs from the size it keeps, counts a request, reports the kept size
//! with a `WindowResized` message and takes the resolution back.

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow, WindowPlugin, WindowResized, WindowResolution};
use pooltool_gui::animate::Interface;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::directgui::item::{self, S_DEPRESSED, S_ROLLOVER};
use pooltool_gui::panda::directgui::mouse::install;
use pooltool_gui::panda::directgui::widget::{Widget, WidgetOptions};
use pooltool_gui::panda::messenger::EventParam;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::window::PandaWindowPlugin;
use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::{globals, panda};

/// A maximized client area at 110 % scaling of a 2560x1600 screen (ratio 1.69).
const KEPT: (u32, u32) = (2560, 1513);

#[derive(Resource)]
struct Os {
    /// The size the window keeps; `None`: it takes what it is asked for.
    keeps: Option<(u32, u32)>,
    /// Size changes the program asked for.
    requests: u32,
    /// `WindowResized` messages the "system" sent.
    answers: u32,
    /// The size a taking window had at the last answer.
    last: (f32, f32),
}

/// The window system: asks are counted, answered, and refused when the size is kept.
fn fake_os(
    mut os: ResMut<Os>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut resized: MessageWriter<WindowResized>,
) {
    let (entity, mut window) = windows.single_mut().unwrap();
    let (w, h) = (window.resolution.width(), window.resolution.height());
    let answer = match os.keeps {
        Some((kw, kh)) if (w as u32, h as u32) != (kw, kh) => {
            window.resolution.set(kw as f32, kh as f32);
            Some((kw as f32, kh as f32))
        }
        // a window that takes the size: answer once, when it changed
        None if (w, h) != os.last => {
            os.last = (w, h);
            Some((w, h))
        }
        _ => None,
    };
    if let Some((aw, ah)) = answer {
        os.requests += 1;
        os.answers += 1;
        resized.write(WindowResized {
            window: entity,
            width: aw,
            height: ah,
        });
    }
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        bevy::input::InputPlugin,
        WindowPlugin {
            primary_window: None,
            ..default()
        },
        PandaRuntimePlugin,
        PandaWindowPlugin,
    ));
    app.init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
    app.init_resource::<FontPool>();
    app.world_mut().spawn((
        Window {
            resolution: WindowResolution::new(1400, 875).with_scale_factor_override(1.0),
            ..default()
        },
        PrimaryWindow,
        CursorOptions::default(),
    ));
    app.insert_resource(Os {
        keeps: Some(KEPT),
        requests: 0,
        answers: 0,
        last: (1400.0, 875.0),
    });
    app.add_systems(Last, fake_os);
    // a frame is 50 ms, so the settling time of a resize is five frames
    let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
    let clock = rt.task_mgr.clock_mut();
    clock.set_mode(pooltool_gui::panda::clock::ClockMode::NonRealTime);
    clock.set_dt(0.05);
    install(app.world_mut());
    let mut ctx = Ctx::new(app.world_mut());
    ctx.global()
        .register(pooltool_gui::modes::ModeManager::new(Vec::new()));
    Interface::listen_constant_events(&mut ctx);
    app.update();
    app
}

/// What the operating system does when the user maximizes the window.
fn maximize(app: &mut App) {
    let (entity, _) = {
        let mut q = app
            .world_mut()
            .query_filtered::<(Entity, &Window), With<PrimaryWindow>>();
        let (e, w) = q.single(app.world()).unwrap();
        (e, w.resolution.width())
    };
    app.world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap()
        .resolution
        .set(KEPT.0 as f32, KEPT.1 as f32);
    app.world_mut().write_message(WindowResized {
        window: entity,
        width: KEPT.0 as f32,
        height: KEPT.1 as f32,
    });
}

fn win_size(app: &App) -> (u32, u32) {
    app.world().resource::<Global>().win.size()
}

/// A maximized window: the program may ask a few times, but not frame after frame, and
/// its size is the size the system keeps.
#[test]
fn a_refused_size_request_does_not_loop_and_the_sizes_stay_in_step() {
    let mut app = app();
    app.world_mut().resource_mut::<Os>().requests = 0;
    maximize(&mut app);
    for _ in 0..60 {
        app.update();
    }
    let os = app.world().resource::<Os>();
    assert!(
        os.requests <= 2,
        "the window asked {} times in 60 frames for a size the system refuses",
        os.requests
    );
    assert_eq!(
        win_size(&app),
        KEPT,
        "the state follows the real client size"
    );
    let scale = app
        .world()
        .resource::<Global>()
        .aspect2d
        .get_scale(app.world());
    let want = globals::aspect2d_scale(KEPT);
    assert!(
        (scale - want).length() < 1e-6,
        "aspect2d {scale:?} {want:?}"
    );
}

/// An interactive drag delivers a resize in every frame: the window is not asked for the
/// aspect ratio during the drag, only once when the size has stopped changing.
#[test]
fn a_burst_of_resizes_is_answered_once_when_it_ends() {
    let mut app = app();
    app.world_mut().resource_mut::<Os>().keeps = None;
    for _ in 0..10 {
        app.update();
    }
    let entity = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>();
        q.single(app.world()).unwrap()
    };
    let before = app.world().resource::<Global>().win.size_requests;
    for i in 0..20u32 {
        let (w, h) = (1000.0, 1000.0 + 10.0 * i as f32);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>();
            q.single_mut(app.world_mut()).unwrap().resolution.set(w, h);
        }
        app.world_mut().write_message(WindowResized {
            window: entity,
            width: w,
            height: h,
        });
        app.update();
        assert_eq!(
            app.world().resource::<Global>().win.size_requests,
            before,
            "no request while the size moves (frame {i})"
        );
    }
    assert_eq!(win_size(&app), (1000, 1190), "the state follows the drag");
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Global>().win.size_requests,
        before + 1,
        "exactly one request once the size is at rest"
    );
    // the same area at 1.6: height = sqrt(1000 * 1190 / 1.6)
    assert_eq!(win_size(&app), (1379, 862));
}

/// After a refusal (maximized) the window is still held at the aspect ratio once it
/// can change again (restored, then dragged to another size).
#[test]
fn the_refusal_ends_when_the_size_changes() {
    let mut app = app();
    maximize(&mut app);
    for _ in 0..10 {
        app.update();
    }
    assert!(
        app.world()
            .resource::<Global>()
            .win
            .size_request_is_futile()
    );
    app.world_mut().resource_mut::<Os>().keeps = None;
    let entity = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>();
        q.single(app.world()).unwrap()
    };
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        q.single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set(1000.0, 1000.0);
    }
    app.world_mut().write_message(WindowResized {
        window: entity,
        width: 1000.0,
        height: 1000.0,
    });
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(win_size(&app), (1264, 790));
    assert!(
        !app.world()
            .resource::<Global>()
            .win
            .size_request_is_futile()
    );
}

/// The user's normal resize still comes back to the aspect ratio: a window that takes
/// the requested size ends at 1.6.
#[test]
fn a_normal_resize_is_still_held_at_the_aspect_ratio() {
    let mut app = app();
    app.world_mut().resource_mut::<Os>().keeps = None;
    let entity = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>();
        q.single(app.world()).unwrap()
    };
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        q.single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set(1000.0, 1000.0);
    }
    app.world_mut().write_message(WindowResized {
        window: entity,
        width: 1000.0,
        height: 1000.0,
    });
    for _ in 0..10 {
        app.update();
    }
    let (w, h) = win_size(&app);
    assert_eq!((w, h), (1264, 790), "same area at 1.6");
    let window = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Window, With<PrimaryWindow>>();
        let w = q.single(app.world()).unwrap();
        (w.resolution.width() as u32, w.resolution.height() as u32)
    };
    assert_eq!(window, (1264, 790));
}

/// A click at a pixel of the maximized window lands on the button drawn there.
#[test]
fn a_click_at_a_maximized_pixel_lands_on_the_right_button() {
    use pooltool_gui::panda::messenger::InputEvent;
    let mut app = app();
    maximize(&mut app);
    for _ in 0..10 {
        app.update();
    }
    let a2d = app.world().resource::<Global>().aspect2d;
    let mut buttons = Vec::new();
    for (i, x) in [-0.8_f32, 0.8].into_iter().enumerate() {
        let holder = a2d.attach_new_node(app.world_mut(), "holder");
        holder.set_pos(app.world_mut(), Vec3::new(x, 0.0, 0.3));
        let mut o = WidgetOptions::button().with_text("x");
        o.parent = Some(holder);
        o.frame_size = Some([-1.0, 1.0, -0.5, 0.5]);
        o.scale = Some(Vec3::splat(0.1));
        o.extra_args = vec![EventParam::Int(i as i64)];
        o.command = Some(std::sync::Arc::new(|ctx: &mut Ctx, args: &[EventParam]| {
            ctx.world()
                .resource_mut::<Clicks>()
                .0
                .push(format!("{args:?}"));
        }));
        buttons.push(Widget::new_button(app.world_mut(), o));
    }
    app.world_mut().init_resource::<Clicks>();
    item::sync_pg_items(app.world_mut());
    item::sync_pg_items(app.world_mut());
    // the center of the right button on the screen of the maximized window
    let right = buttons[1].0;
    let f = item::get_frame(app.world(), right);
    let r2d = app.world().resource::<Global>().render2d;
    let m = right.get_mat_of(app.world(), r2d);
    let p = m.transform_point3(Vec3::new((f[0] + f[1]) / 2.0, 0.0, (f[2] + f[3]) / 2.0));
    let px = (p.x + 1.0) / 2.0 * KEPT.0 as f32;
    let py = (1.0 - p.z) / 2.0 * KEPT.1 as f32;
    let push = |app: &mut App, e: InputEvent| {
        app.world_mut().resource_mut::<PandaRuntime>().input.push(e);
        app.update();
    };
    push(&mut app, InputEvent::CursorMoved { x: px, y: py });
    assert_eq!(item::get_state(app.world(), right), S_ROLLOVER);
    push(
        &mut app,
        InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        },
    );
    assert_eq!(item::get_state(app.world(), right), S_DEPRESSED);
    push(
        &mut app,
        InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed: false,
        },
    );
    assert_eq!(app.world().resource::<Clicks>().0, vec!["[Int(1)]"]);
    let _ = panda::NodePath::default;
}

#[derive(Resource, Default)]
struct Clicks(Vec<String>);
