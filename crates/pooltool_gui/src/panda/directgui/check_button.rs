//! No Python original (Panda3D `direct/gui/DirectCheckButton.py`)
//!
//! `DirectCheckButton`: a button with a small indicator label on one side. The
//! indicator is a two-state `DirectLabel` whose state is the value: state 0 shows
//! `' '`, state 1 shows `'*'`. A click toggles the value and calls the command
//! with it.
//!
//! The button reserves room for the indicator in its frame: `setFrameSize` of the
//! class (called through `resetFrameSize`) widens the bounds on the side of
//! `boxPlacement` and puts the indicator there.

use bevy::prelude::*;

use super::button::{apply_press_effect, set_command_buttons};
use super::frame_style::FrameType;
use super::item::{self, PgKind};
use super::widget::{
    Command, Extra, Relief, Widget, WidgetClass, WidgetOptions, measure_without_frame, widget,
    widget_mut,
};
use crate::panda::NodePath;
use crate::panda::messenger::EventParam;

/// `boxPlacement`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxPlacement {
    Left,
    Right,
    Above,
    Below,
}

/// The class data of a `DirectCheckButton`.
#[derive(Clone)]
pub struct CheckButtonData {
    pub indicator: NodePath,
    pub box_border: f32,
    pub box_placement: BoxPlacement,
    pub indicator_value: i32,
}

/// The keyword arguments of `DirectCheckButton(...)`.
#[derive(Clone)]
pub struct CheckButtonOptions {
    pub base: WidgetOptions,
    pub indicator_value: i32,
    pub box_border: f32,
    pub box_placement: BoxPlacement,
    pub box_relief: Relief,
    /// P10 (CONTRACT.md D16): a check mark picture in place of the `*` of state 1.
    pub check_mark: Option<std::path::PathBuf>,
}

impl Default for CheckButtonOptions {
    fn default() -> Self {
        Self {
            base: WidgetOptions::button(),
            indicator_value: 0,
            box_border: 0.0,
            box_placement: BoxPlacement::Left,
            box_relief: Relief::Sunken,
            check_mark: None,
        }
    }
}

fn data(world: &World, np: NodePath) -> &CheckButtonData {
    match &widget(world, np).extra {
        Extra::CheckButton(d) => d,
        _ => panic!("not a DirectCheckButton"),
    }
}

impl Widget {
    /// `DirectCheckButton(**options)`.
    pub fn new_check_button(world: &mut World, o: CheckButtonOptions) -> Widget {
        let w = Widget::create_base(
            world,
            WidgetClass::CheckButton,
            PgKind::Button(Default::default()),
            o.base.clone(),
            Extra::CheckButton(Box::new(CheckButtonData {
                indicator: NodePath::empty(),
                box_border: o.box_border,
                box_placement: o.box_placement,
                indicator_value: o.indicator_value,
            })),
        );
        let np = w.0;
        // DirectButton.__init__ (no handlers run for a subclass)
        set_command_buttons(world, np);
        if o.base.press_effect {
            apply_press_effect(world, np);
        }
        // the indicator, a two-state label
        let mut io = WidgetOptions::label();
        io.parent = Some(np);
        io.num_states = 2;
        io.state_normal = false;
        io.relief = o.box_relief;
        io.text = Some(vec![Some("X".to_string()), Some("X".to_string())]);
        let indicator = Widget::new_label(world, io).0;
        if let Extra::CheckButton(d) = &mut widget_mut(world, np).extra {
            d.indicator = indicator;
        }
        w.apply_options(world);
        set_indicator_value(world, np);
        let w = w.finish(world);
        // After the initialization with X giving it the correct size, put back space.
        let ind = Widget(indicator);
        if let Some(mark) = &o.check_mark {
            // P10: no text in the box; the check mark picture fills it in state 1
            ind.set_text(
                world,
                Some(vec![Some(" ".to_string()), Some(" ".to_string())]),
            );
            let b = widget(world, indicator).bounds;
            let (cx, cz) = ((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0);
            let half = ((b[1] - b[0]).min(b[3] - b[2]) / 2.0) * 1.02;
            {
                let mut iw = widget_mut(world, indicator);
                iw.opts.image = Some(vec![
                    None,
                    Some(super::widget::GuiImage::File(mark.clone())),
                ]);
                iw.opts.image_scale = Some(Vec3::new(half, 1.0, half));
                iw.opts.image_pos = Some(Vec3::new(cx, 0.0, cz));
            }
            ind.reinit_images(world);
            ind.set_frame_color(world, &[[1.0, 1.0, 1.0, 1.0]]);
            return w;
        }
        ind.set_text(
            world,
            Some(vec![Some(" ".to_string()), Some("*".to_string())]),
        );
        ind.set_text_pos(world, (0.0, -0.2));
        w
    }

    /// `checkButton['indicatorValue'] = value` and `setIndicatorValue()`.
    pub fn set_indicator_value(&self, world: &mut World, value: i32) {
        if let Extra::CheckButton(d) = &mut widget_mut(world, self.0).extra {
            d.indicator_value = value;
        }
        set_indicator_value(world, self.0);
    }

    /// `checkButton['indicatorValue']`.
    pub fn get_indicator_value(&self, world: &World) -> i32 {
        data(world, self.0).indicator_value
    }

    /// `checkButton.indicator`.
    pub fn indicator(&self, world: &World) -> Widget {
        Widget(data(world, self.0).indicator)
    }
}

/// `setIndicatorValue()`: `indicator.guiItem.setState(value)`.
pub fn set_indicator_value(world: &mut World, np: NodePath) {
    let (indicator, value) = {
        let d = data(world, np);
        (d.indicator, d.indicator_value)
    };
    if !indicator.is_empty() {
        item::set_state(world, indicator, value.max(0) as usize);
    }
}

/// `commandFunc(event)`: toggles the value and calls `command(value, *extraArgs)`.
pub fn command_func(ctx: &mut crate::panda::Ctx, np: NodePath) {
    let (command, args, value): (Option<Command>, Vec<EventParam>, i32) = {
        let world = ctx.world();
        if !world.entities().contains(np.entity().expect("widget")) {
            return;
        }
        let value = 1 - data(world, np).indicator_value;
        if let Extra::CheckButton(d) = &mut widget_mut(world, np).extra {
            d.indicator_value = value;
        }
        set_indicator_value(world, np);
        let w = widget(world, np);
        (w.opts.command.clone(), w.opts.extra_args.clone(), value)
    };
    if let Some(c) = command {
        let mut params = vec![EventParam::Int(i64::from(value))];
        params.extend(args);
        c(ctx, &params);
    }
}

/// `setFrameSize(fClearFrame)` of `DirectCheckButton`: the bounds of the label
/// plus room for the indicator.
pub fn set_frame_size(world: &mut World, np: NodePath, clear_frame: bool) {
    let (indicator, box_border, placement) = {
        let d = data(world, np);
        (d.indicator, d.box_border, d.box_placement)
    };
    let user_size = widget(world, np).opts.frame_size;
    let frame_type = widget(world, np).frame_styles[0].ty;
    let ibw = widget(world, indicator).opts.border_width;
    if let Some(fs) = user_size {
        widget_mut(world, np).bounds = fs;
    } else {
        measure_without_frame(world, np, clear_frame, frame_type);
        let (iw, ih) = {
            let w = widget(world, indicator);
            (
                w.bounds[1] - w.bounds[0] + 2.0 * ibw.0,
                w.bounds[3] - w.bounds[2] + 2.0 * ibw.1,
            )
        };
        let mut w = widget_mut(world, np);
        let b = &mut w.bounds;
        let diff = ih + 2.0 * box_border - (b[3] - b[2]);
        if diff > 0.0 {
            match placement {
                BoxPlacement::Left => {
                    b[0] += -(iw + 2.0 * box_border);
                    b[3] += diff / 2.0;
                    b[2] -= diff / 2.0;
                }
                BoxPlacement::Below => b[2] += -(ih + 2.0 * box_border),
                BoxPlacement::Right => {
                    b[1] += iw + 2.0 * box_border;
                    b[3] += diff / 2.0;
                    b[2] -= diff / 2.0;
                }
                BoxPlacement::Above => b[3] += ih + 2.0 * box_border,
            }
        } else {
            match placement {
                BoxPlacement::Left => b[0] += -(iw + 2.0 * box_border),
                BoxPlacement::Below => b[2] += -(ih + 2.0 * box_border),
                BoxPlacement::Right => b[1] += iw + 2.0 * box_border,
                BoxPlacement::Above => b[3] += ih + 2.0 * box_border,
            }
        }
    }
    let bw = if frame_type != FrameType::None && frame_type != FrameType::Flat {
        widget(world, np).opts.border_width
    } else {
        (0.0, 0.0)
    };
    let b = widget(world, np).bounds;
    item::set_frame(
        world,
        np,
        [b[0] - bw.0, b[1] + bw.0, b[2] - bw.1, b[3] + bw.1],
    );
    // If they didn't specify a position, put it in the center of the new area.
    if widget(world, indicator).opts.pos.is_none() {
        let bb = widget(world, np).bounds;
        let lb = widget(world, indicator).bounds;
        let mut newpos = [0.0_f32; 3];
        match placement {
            BoxPlacement::Left => {
                newpos[0] += bb[0] - lb[0] + box_border + ibw.0;
                let drop = (bb[3] - bb[2] - lb[3] + lb[2]) / 2.0 + box_border;
                newpos[2] += bb[3] - lb[3] + box_border - drop;
            }
            BoxPlacement::Right => {
                newpos[0] += bb[1] - lb[1] - box_border - ibw.0;
                let drop = (bb[3] - bb[2] - lb[3] + lb[2]) / 2.0 + box_border;
                newpos[2] += bb[3] - lb[3] + box_border - drop;
            }
            BoxPlacement::Above => {
                newpos[2] += bb[3] - lb[3] - box_border - ibw.1;
            }
            BoxPlacement::Below => {
                newpos[2] += bb[2] - lb[2] + box_border + ibw.1;
            }
        }
        indicator.set_pos(world, Vec3::new(newpos[0], newpos[1], newpos[2]));
    }
}
