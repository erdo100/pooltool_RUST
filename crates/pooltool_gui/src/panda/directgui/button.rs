//! No Python original (Panda3D `direct/gui/DirectButton.py`, `PGButton`)
//!
//! `DirectButton`: four states (ready, depressed, rollover, inactive), a command
//! called on a click of the left mouse button, and the *press effect*: the
//! text and geometry of the depressed state sit under a node that scales them
//! to 0.98 about the center of the button.

use bevy::prelude::*;

use super::item::{self, PgKind};
use super::widget::{Command, Extra, Widget, WidgetClass, WidgetOptions, get_bounds, widget};
use crate::panda::NodePath;
use crate::panda::messenger::EventParam;

impl Widget {
    /// `DirectButton(**options)`.
    pub fn new_button(world: &mut World, options: WidgetOptions) -> Widget {
        let press = options.press_effect;
        let w = Widget::create(
            world,
            WidgetClass::Button,
            PgKind::Button(Default::default()),
            options,
            Extra::None,
        );
        set_command_buttons(world, w.0);
        let w = w.finish(world);
        if press {
            apply_press_effect(world, w.0);
        }
        w
    }
}

/// `setCommandButtons`: the left mouse button clicks; the click calls the command.
pub fn set_command_buttons(world: &mut World, np: NodePath) {
    let entity = np.entity().expect("button");
    let name = item::item(world, np).event("click-mouse1-");
    world
        .resource_mut::<crate::panda::PandaRuntime>()
        .messenger
        .accept(
            &name,
            Box::new(move |ctx, _| {
                command_func(ctx, NodePath::from_entity(entity));
            }),
        );
}

/// `commandFunc(event)`: `command(*extraArgs)`.
pub fn command_func(ctx: &mut crate::panda::Ctx, np: NodePath) {
    let class = {
        let world = ctx.world();
        if !world.entities().contains(np.entity().expect("widget")) {
            return;
        }
        widget(world, np).class
    };
    match class {
        WidgetClass::CheckButton => return super::check_button::command_func(ctx, np),
        WidgetClass::OptionMenu => return super::option_menu::command_func(ctx, np),
        _ => {}
    }
    let (command, args): (Option<Command>, Vec<EventParam>) = {
        let world = ctx.world();
        if !world.entities().contains(np.entity().expect("widget")) {
            return;
        }
        let w = widget(world, np);
        (w.opts.command.clone(), w.opts.extra_args.clone())
    };
    if let Some(c) = command {
        c(ctx, &args);
    }
}

/// The scaling of the depressed state (`Mat4.translateMat(-c) * Mat4.scaleMat(0.98) * Mat4.translateMat(c)`
/// in Panda's row convention).
pub fn apply_press_effect(world: &mut World, np: NodePath) {
    let b = get_bounds(world, np, 0);
    let center_x = (b[0] + b[1]) / 2.0;
    let center_z = (b[2] + b[3]) / 2.0;
    let c = Vec3::new(center_x, 0.0, center_z);
    let mat = Mat4::from_translation(c)
        * Mat4::from_scale(Vec3::splat(0.98))
        * Mat4::from_translation(-c);
    let node = widget(world, np).state_nodes[1];
    node.set_mat(world, mat);
}
