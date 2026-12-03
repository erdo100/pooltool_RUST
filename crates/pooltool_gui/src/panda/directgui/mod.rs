//! No Python original (Panda3D DirectGui)
//!
//! `DirectFrame`, `DirectLabel`, `DirectButton`, `DirectOptionMenu`,
//! `DirectCheckButton`, `DirectEntry`, `DirectScrolledFrame` and
//! `DirectScrollBar`, built on the `PGItem` family of Panda's `pgui` library.
//!
//! | module | Panda3D |
//! |---|---|
//! | [`item`] | `PGItem`: frame, state definitions, focus; the cull-time logic of the subclasses ([`item::sync_pg_items`]) |
//! | [`frame_style`] | `PGFrameStyle`: the frame geometry of every relief |
//! | [`widget`] | `DirectGuiWidget`, `DirectFrame`, `DirectLabel`: options, components, frame size, bounds |
//! | [`button`] | `DirectButton`, `PGButton` |
//! | [`check_button`] | `DirectCheckButton` |
//! | [`option_menu`] | `DirectOptionMenu` |
//! | [`entry`] | `DirectEntry`, `PGEntry` |
//! | [`scroll`] | `DirectScrollBar`, `PGSliderBar`, `DirectScrolledFrame`, `PGScrollFrame` |
//! | [`mouse`] | the mouse regions of `PGTop` and the events of the items; [`mouse::install`] adds the two tasks (`pgMouse`, `pgSync`) that make the widgets live |
//! | [`copy`] | `NodePath.copyTo` for the 2D layer (image and geom components) |
//!
//! A widget is a node with a [`PgItem`]; the Python widget object is the
//! [`widget::GuiWidget`] component on it, and [`Widget`] is the handle (a
//! `NodePath`). The constructors (`Widget::new_frame`, `new_button`, ...) take an
//! options struct that stands for the Python keyword arguments.
//!
//! The scissor of a scrolled frame and of an overflowing entry is recorded as
//! [`item::ScissorRect`] on the node it applies to; `gui2d` cuts the geometry
//! below that node to it, and [`mouse::collect_regions`] cuts the mouse regions.

pub mod button;
pub mod check_button;
pub mod copy;
pub mod entry;
pub mod frame_style;
pub mod item;
pub mod mouse;
pub mod option_menu;
pub mod scroll;
pub mod widget;

pub use frame_style::{FrameGeom, FrameStyle, FrameType};
pub use item::PgItem;
pub use widget::{Command, GuiImage, Relief, TextOptions, Widget, WidgetClass, WidgetOptions};
