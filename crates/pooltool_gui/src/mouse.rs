//! Port of pooltool/ani/mouse.py
//!
//! `Mouse` reads the pointer through Panda's `MouseWatcherNode`: `x` and `y` are
//! normalized window coordinates in [-1, 1] (y up), `has_mouse` is false while
//! the cursor is outside the window. In relative mode (`M_relative`) the cursor is
//! hidden and locked and the position accumulates raw device motion, converted to
//! the same units (x by half the window width, y by half the window height).
//!
//! The Python class derives from `ClockObject` and uses a clock of its own that is
//! never ticked: `getRealTime()` is the time since the mouse was created and
//! `getDt()` is 0, so [`Mouse::get_dt`] is the time since the last
//! [`Mouse::touch`]. The clock is a field here (`Clock::manual` in tests).
//!
//! `win.requestProperties(props)` becomes an entry in [`Mouse::requests`] that
//! `panda::window::flush_window_requests` hands to the window at the end of the
//! frame (and `Global::flush_mouse_requests` does at once, for tests).

use pooltool::str_enum;

use crate::panda::clock::Clock;
use crate::panda::window::{WindowMouseMode, WindowProperties};

str_enum! {
    /// `MouseMode`
    pub enum MouseMode {
        ABSOLUTE = "absolute",
        RELATIVE = "relative",
    }
}

/// What Panda's `MouseWatcherNode` reports.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MouseWatcher {
    /// `hasMouse()`.
    pub has_mouse: bool,
    /// `getMouseX()`: -1 at the left edge, 1 at the right edge.
    pub x: f32,
    /// `getMouseY()`: -1 at the bottom edge, 1 at the top edge.
    pub y: f32,
}

impl MouseWatcher {
    /// The cursor moved to a pixel position of a window of `size` pixels.
    pub fn move_to_pixel(&mut self, px: f32, py: f32, size: (u32, u32)) {
        self.has_mouse = true;
        self.x = 2.0 * px / size.0 as f32 - 1.0;
        self.y = 1.0 - 2.0 * py / size.1 as f32;
    }

    /// Raw motion of `dx`, `dy` pixels (right, down) in relative mode.
    pub fn move_by_pixels(&mut self, dx: f32, dy: f32, size: (u32, u32)) {
        self.x += dx / (size.0 as f32 / 2.0);
        self.y -= dy / (size.1 as f32 / 2.0);
    }
}

/// `Mouse`.
#[derive(Debug, Clone)]
pub struct Mouse {
    /// The state of `MouseWatcherNode` (fed by `window::data_loop`).
    pub watcher: MouseWatcher,
    pub relative_requested: bool,
    pub initialized: bool,
    clock: Clock,
    last_x: f32,
    last_y: f32,
    last_t: f64,
    /// Window property changes waiting for the window.
    pub requests: Vec<WindowProperties>,
}

impl Default for Mouse {
    fn default() -> Self {
        Self::new()
    }
}

impl Mouse {
    /// `Mouse()`: not initialized (`mode` does nothing until [`Mouse::init`]).
    pub fn new() -> Self {
        Self::with_clock(Clock::new())
    }

    /// A mouse with the given clock (tests pass `Clock::manual()`).
    pub fn with_clock(clock: Clock) -> Self {
        Self {
            watcher: MouseWatcher::default(),
            relative_requested: false,
            initialized: false,
            clock,
            last_x: 0.0,
            last_y: 0.0,
            last_t: 0.0,
            requests: Vec::new(),
        }
    }

    /// The clock of the mouse (`getRealTime`, `getDt`).
    pub fn clock_mut(&mut self) -> &mut Clock {
        &mut self.clock
    }

    /// `__exit__`: `touch()` (Python's `with mouse:` block).
    pub fn with_touch<R>(&mut self, f: impl FnOnce(&mut Mouse) -> R) -> R {
        let result = f(self);
        self.touch();
        result
    }

    /// `mode(mouse_mode)`: silently returns if the mouse is uninitialized.
    pub fn mode(&mut self, mouse_mode: MouseMode) {
        if !self.initialized {
            return;
        }
        match mouse_mode {
            MouseMode::ABSOLUTE => {
                self.show();
                self.absolute();
            }
            MouseMode::RELATIVE => {
                // The Python reads the module-level `mouse` here instead of
                // `self`; they are the same object.
                self.hide();
                self.relative();
            }
        }
        self.track();
    }

    /// `init()`: `base.disableMouse()` and the first `touch()`.
    pub fn init(&mut self) {
        self.touch();
        self.initialized = true;
    }

    /// `hide()`.
    pub fn hide(&mut self) {
        self.requests.push(WindowProperties {
            cursor_hidden: Some(true),
            ..WindowProperties::default()
        });
    }

    /// `show()`.
    pub fn show(&mut self) {
        self.requests.push(WindowProperties {
            cursor_hidden: Some(false),
            ..WindowProperties::default()
        });
    }

    /// `absolute()`.
    pub fn absolute(&mut self) {
        self.requests.push(WindowProperties {
            mouse_mode: Some(WindowMouseMode::Absolute),
            ..WindowProperties::default()
        });
        if self.relative_requested {
            self.relative_requested = false;
        }
    }

    /// `relative()`: only possible while the cursor is in the window; otherwise
    /// it is requested and granted by the next `touch()` that finds it there.
    pub fn relative(&mut self) {
        if self.watcher.has_mouse {
            self.requests.push(WindowProperties {
                mouse_mode: Some(WindowMouseMode::Relative),
                ..WindowProperties::default()
            });
            self.relative_requested = false;
        } else {
            self.relative_requested = true;
        }
    }

    /// `touch()`: forget the movement so far (the next delta starts from here).
    pub fn touch(&mut self) {
        if self.relative_requested {
            self.relative();
        }
        let (x, y) = self.get_xy();
        self.last_x = x;
        self.last_y = y;
        self.last_t = self.clock.real_time() - self.clock.dt();
    }

    /// `track()`.
    pub fn track(&mut self) {
        if self.watcher.has_mouse {
            self.touch();
        }
    }

    /// `get_x()`: 0 while the cursor is outside the window.
    pub fn get_x(&self) -> f32 {
        if self.watcher.has_mouse {
            self.watcher.x
        } else {
            0.0
        }
    }

    /// `get_y()`.
    pub fn get_y(&self) -> f32 {
        if self.watcher.has_mouse {
            self.watcher.y
        } else {
            0.0
        }
    }

    /// `get_xy()`.
    pub fn get_xy(&self) -> (f32, f32) {
        (self.get_x(), self.get_y())
    }

    /// `get_dx()`: movement since the last `touch()`, in window units.
    pub fn get_dx(&self) -> f32 {
        self.get_x() - self.last_x
    }

    /// `get_dy()`.
    pub fn get_dy(&self) -> f32 {
        self.get_y() - self.last_y
    }

    /// `get_vel_x()`: `inf` when no time has passed (`np.inf`).
    pub fn get_vel_x(&self) -> f64 {
        let dt = self.get_dt();
        if dt == 0.0 {
            return f64::INFINITY;
        }
        f64::from(self.get_dx()) / dt
    }

    /// `get_vel_y()`.
    pub fn get_vel_y(&self) -> f64 {
        let dt = self.get_dt();
        if dt == 0.0 {
            return f64::INFINITY;
        }
        f64::from(self.get_dy()) / dt
    }

    /// `get_dt()`: seconds since the last `touch()`.
    pub fn get_dt(&self) -> f64 {
        self.clock.real_time() - self.last_t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse() -> Mouse {
        let mut m = Mouse::with_clock(Clock::manual());
        m.init();
        m
    }

    #[test]
    fn pixel_positions_become_normalized_units() {
        let mut w = MouseWatcher::default();
        w.move_to_pixel(700.0, 437.5, (1400, 875));
        assert!(w.has_mouse);
        assert!((w.x - 0.0).abs() < 1e-6 && (w.y - 0.0).abs() < 1e-6);
        w.move_to_pixel(0.0, 0.0, (1400, 875));
        assert_eq!((w.x, w.y), (-1.0, 1.0));
        w.move_to_pixel(1400.0, 875.0, (1400, 875));
        assert_eq!((w.x, w.y), (1.0, -1.0));
    }

    #[test]
    fn relative_motion_uses_half_the_window_size() {
        let mut w = MouseWatcher {
            has_mouse: true,
            x: 0.0,
            y: 0.0,
        };
        w.move_by_pixels(350.0, 0.0, (1400, 875));
        assert!((w.x - 0.5).abs() < 1e-6);
        w.move_by_pixels(0.0, 437.5, (1400, 875));
        assert!((w.y + 1.0).abs() < 1e-6, "{}", w.y);
    }

    #[test]
    fn deltas_start_at_touch() {
        let mut m = mouse();
        m.watcher.move_to_pixel(700.0, 437.5, (1400, 875));
        m.touch();
        m.watcher.move_to_pixel(805.0, 437.5, (1400, 875));
        assert!((m.get_dx() - 0.15).abs() < 1e-6);
        assert!(m.get_dy().abs() < 1e-6);
        m.touch();
        assert_eq!(m.get_dx(), 0.0);
    }

    #[test]
    fn position_is_zero_without_a_cursor() {
        let mut m = mouse();
        m.watcher.move_to_pixel(100.0, 100.0, (1400, 875));
        m.watcher.has_mouse = false;
        assert_eq!(m.get_xy(), (0.0, 0.0));
    }

    #[test]
    fn velocity_is_infinite_without_elapsed_time() {
        let mut m = mouse();
        m.clock_mut().set_real_time(5.0);
        m.touch();
        assert_eq!(m.get_vel_x(), f64::INFINITY);
        m.watcher.move_to_pixel(805.0, 437.5, (1400, 875));
        m.clock_mut().set_real_time(5.5);
        assert!((m.get_dt() - 0.5).abs() < 1e-12);
        assert!((m.get_vel_x() - f64::from(m.get_dx()) / 0.5).abs() < 1e-9);
    }

    #[test]
    fn uninitialized_mouse_ignores_mode() {
        let mut m = Mouse::with_clock(Clock::manual());
        m.mode(MouseMode::RELATIVE);
        assert!(m.requests.is_empty());
    }

    #[test]
    fn relative_is_deferred_until_the_cursor_is_inside() {
        let mut m = mouse();
        m.mode(MouseMode::RELATIVE);
        assert!(m.relative_requested);
        // hide() was requested, the mouse mode was not.
        assert_eq!(m.requests.len(), 1);
        assert_eq!(m.requests[0].cursor_hidden, Some(true));
        m.watcher.move_to_pixel(10.0, 10.0, (1400, 875));
        m.touch();
        assert!(!m.relative_requested);
        assert_eq!(
            m.requests.last().unwrap().mouse_mode,
            Some(WindowMouseMode::Relative)
        );
    }

    #[test]
    fn absolute_mode_shows_the_cursor_and_cancels_a_pending_relative() {
        let mut m = mouse();
        m.mode(MouseMode::RELATIVE);
        m.mode(MouseMode::ABSOLUTE);
        assert!(!m.relative_requested);
        assert_eq!(m.requests[1].cursor_hidden, Some(false));
        assert_eq!(m.requests[2].mouse_mode, Some(WindowMouseMode::Absolute));
    }
}
