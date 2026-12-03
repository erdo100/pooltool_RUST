//! A window that keeps its aspect ratio while the user drags its border
//! (CONTRACT.md section 12, deviation D17).
//!
//! pooltool does not lock the ratio: its `window_task` snaps the window back to 1.6
//! after the drag (Panda3D's main loop stands still in the Windows sizing loop). Here
//! the operating system is asked to keep the *client* area at the ratio during the drag,
//! so the frame never takes another shape and the content scales:
//!
//! * Windows: a window subclass answers `WM_SIZING` ([`lock_sizing_rect`]).
//! * macOS: `NSWindow.contentAspectRatio`.
//! * Linux/Wayland/X11: nothing (no protocol / not worth the code); `window_task`'s
//!   snap (D14, D15) does the work after the drag, as in pooltool.

use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RawHandleWrapper};

/// The window edge or corner the user drags (the `WMSZ_*` values of `WM_SIZING`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizingEdge {
    Left,
    Right,
    Top,
    TopLeft,
    TopRight,
    Bottom,
    BottomLeft,
    BottomRight,
}

impl SizingEdge {
    /// From the `wParam` of `WM_SIZING` (`WMSZ_LEFT` is 1 ... `WMSZ_BOTTOMRIGHT` is 8).
    pub fn from_wmsz(value: usize) -> Option<Self> {
        Some(match value {
            1 => Self::Left,
            2 => Self::Right,
            3 => Self::Top,
            4 => Self::TopLeft,
            5 => Self::TopRight,
            6 => Self::Bottom,
            7 => Self::BottomLeft,
            8 => Self::BottomRight,
            _ => return None,
        })
    }
}

/// A window rectangle in screen pixels (`RECT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizingRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl SizingRect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Corrects the rectangle of a `WM_SIZING` so that its client area has the aspect
/// ratio `ratio` (width / height).
///
/// `frame_extra` is the width and height the non-client frame adds to the client area.
/// `min` is the smallest client size. The edge the user drags keeps following the
/// pointer: `Left`/`Right` change the height (the bottom moves), `Top`/`Bottom` change
/// the width (the right edge moves); a corner takes the larger of the sizes the two
/// axes ask for and keeps the opposite corner fixed. A `ratio` that is not a finite
/// positive number returns the rectangle unchanged.
pub fn lock_sizing_rect(
    edge: SizingEdge,
    rect: SizingRect,
    frame_extra: (i32, i32),
    ratio: f64,
    min: (i32, i32),
) -> SizingRect {
    if !(ratio.is_finite() && ratio > 0.0) {
        return rect;
    }
    let (fx, fy) = frame_extra;
    let client_w = (rect.width() - fx).max(1);
    let client_h = (rect.height() - fy).max(1);
    let by_width = |w: i32| (f64::from(w) / ratio).round() as i32;
    let by_height = |h: i32| (f64::from(h) * ratio).round() as i32;

    let (mut w, mut h) = match edge {
        SizingEdge::Left | SizingEdge::Right => (client_w, by_width(client_w)),
        SizingEdge::Top | SizingEdge::Bottom => (by_height(client_h), client_h),
        _ => {
            if by_height(client_h) > client_w {
                (by_height(client_h), client_h)
            } else {
                (client_w, by_width(client_w))
            }
        }
    };
    // The minimum, with the ratio kept.
    let min_w = min.0.max(by_height(min.1)).max(1);
    if w < min_w {
        w = min_w;
        h = by_width(w);
    }
    let h = h.max(1);
    let (ww, wh) = (w + fx, h + fy);

    let mut out = rect;
    match edge {
        SizingEdge::Left | SizingEdge::Right | SizingEdge::Top | SizingEdge::Bottom => {
            // Width moves the right edge, height moves the bottom edge.
            if matches!(edge, SizingEdge::Left) {
                out.left = rect.right - ww;
            } else {
                out.right = rect.left + ww;
            }
            out.bottom = rect.top + wh;
            if matches!(edge, SizingEdge::Top) {
                out.bottom = rect.bottom;
                out.top = rect.bottom - wh;
            }
        }
        SizingEdge::TopLeft | SizingEdge::BottomLeft => out.left = rect.right - ww,
        SizingEdge::TopRight | SizingEdge::BottomRight => out.right = rect.left + ww,
    }
    match edge {
        SizingEdge::TopLeft | SizingEdge::TopRight => out.top = rect.bottom - wh,
        SizingEdge::BottomLeft | SizingEdge::BottomRight => out.bottom = rect.top + wh,
        _ => {}
    }
    out
}

#[cfg(windows)]
pub mod win32 {
    use super::{SizingEdge, SizingRect, lock_sizing_rect};
    use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect, WM_SIZING};

    /// The ratio as `f64` bits; 0 turns the lock off.
    static RATIO_BITS: AtomicU64 = AtomicU64::new(0);
    static MIN_WIDTH: AtomicI32 = AtomicI32::new(1);
    static MIN_HEIGHT: AtomicI32 = AtomicI32::new(1);

    const SUBCLASS_ID: usize = 0x706f_6f6c; // "pool"

    /// Sets the locked ratio and the smallest client size (0 ratio: unlocked).
    pub fn set_lock(ratio: f64, min_width: i32, min_height: i32) {
        RATIO_BITS.store(ratio.to_bits(), Ordering::Relaxed);
        MIN_WIDTH.store(min_width, Ordering::Relaxed);
        MIN_HEIGHT.store(min_height, Ordering::Relaxed);
    }

    /// Subclasses the window `hwnd` (once; a second call replaces nothing). Must run on
    /// the thread that created the window. Returns whether the subclass is installed.
    ///
    /// # Safety
    /// `hwnd` must be a live window of the calling thread.
    pub unsafe fn install(hwnd: isize) -> bool {
        // SAFETY: the caller guarantees the window; the procedure is a plain function.
        unsafe { SetWindowSubclass(hwnd as HWND, Some(subclass_proc), SUBCLASS_ID, 0) != 0 }
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == WM_SIZING {
            let ratio = f64::from_bits(RATIO_BITS.load(Ordering::Relaxed));
            if let (Some(edge), true) = (SizingEdge::from_wmsz(wparam), lparam != 0) {
                // SAFETY: for WM_SIZING lParam points to the window's RECT.
                let rect = unsafe { &mut *(lparam as *mut RECT) };
                let mut window = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let mut client = window;
                // SAFETY: plain queries of the window the message is for.
                let ok = unsafe {
                    GetWindowRect(hwnd, &mut window) != 0 && GetClientRect(hwnd, &mut client) != 0
                };
                if ok && ratio > 0.0 {
                    let extra = (
                        (window.right - window.left) - (client.right - client.left),
                        (window.bottom - window.top) - (client.bottom - client.top),
                    );
                    let fixed = lock_sizing_rect(
                        edge,
                        SizingRect {
                            left: rect.left,
                            top: rect.top,
                            right: rect.right,
                            bottom: rect.bottom,
                        },
                        extra,
                        ratio,
                        (
                            MIN_WIDTH.load(Ordering::Relaxed),
                            MIN_HEIGHT.load(Ordering::Relaxed),
                        ),
                    );
                    rect.left = fixed.left;
                    rect.top = fixed.top;
                    rect.right = fixed.right;
                    rect.bottom = fixed.bottom;
                    return 1; // TRUE: the rectangle was changed
                }
            }
        }
        // SAFETY: the next procedure of the chain.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }
}

/// `NSWindow.contentAspectRatio` of the window that owns `ns_view`.
#[cfg(target_os = "macos")]
fn lock_macos(ns_view: *mut std::ffi::c_void, ratio: f64) -> bool {
    use objc2::encode::{Encode, Encoding};
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NsSize {
        width: f64,
        height: f64,
    }
    // SAFETY: NSSize is CGSize, two doubles.
    unsafe impl Encode for NsSize {
        const ENCODING: Encoding =
            Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]);
    }

    if ns_view.is_null() {
        return false;
    }
    // SAFETY: the pointer is the NSView of a live winit window; this runs on the main
    // thread (the system takes a `NonSendMarker`).
    unsafe {
        let view = ns_view as *mut AnyObject;
        let window: *mut AnyObject = msg_send![view, window];
        if window.is_null() {
            return false;
        }
        let size = NsSize {
            width: ratio * 1000.0,
            height: 1000.0,
        };
        let _: () = msg_send![window, setContentAspectRatio: size];
    }
    true
}

/// Installs the lock on the primary window once its native handle exists.
fn install_aspect_lock(
    _main_thread: bevy::ecs::system::NonSendMarker,
    windows: Query<(&Window, &RawHandleWrapper), With<PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Ok((window, handle)) = windows.single() else {
        return;
    };
    let ratio = pooltool::config::settings()
        .system()
        .map(|s| s.aspect_ratio)
        .unwrap_or_else(|_| pooltool::config::SystemConfig::default().aspect_ratio);
    let raw = handle.get_window_handle();
    #[cfg(windows)]
    if let raw_window_handle::RawWindowHandle::Win32(h) = raw {
        win32::set_lock(
            ratio,
            window.resize_constraints.min_width as i32,
            window.resize_constraints.min_height as i32,
        );
        // SAFETY: the window was made by winit on this (the main) thread.
        let installed = unsafe { win32::install(h.hwnd.get()) };
        info!("aspect lock {ratio}: window subclass installed: {installed}");
        *done = true;
    }
    #[cfg(target_os = "macos")]
    if let raw_window_handle::RawWindowHandle::AppKit(h) = raw {
        let locked = lock_macos(h.ns_view.as_ptr(), ratio);
        info!("aspect lock {ratio}: contentAspectRatio set: {locked}");
        *done = true;
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        // No lock on this platform: window_task's snap (D14, D15) holds the ratio.
        *done = true;
    }
    let _ = (window, raw, ratio);
}

/// Adds the aspect lock of the primary window.
pub struct AspectLockPlugin;

impl Plugin for AspectLockPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, install_aspect_lock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f64 = 1.6;
    const FRAME: (i32, i32) = (16, 39);
    const MIN: (i32, i32) = (180, 120);

    fn rect(w: i32, h: i32) -> SizingRect {
        SizingRect {
            left: 100,
            top: 200,
            right: 100 + w,
            bottom: 200 + h,
        }
    }

    fn client_ratio(r: SizingRect, frame: (i32, i32)) -> f64 {
        f64::from(r.width() - frame.0) / f64::from(r.height() - frame.1)
    }

    #[test]
    fn every_edge_ends_at_the_ratio_and_keeps_the_fixed_side() {
        use SizingEdge::*;
        let start = rect(1500 + FRAME.0, 700 + FRAME.1);
        for edge in [
            Left,
            Right,
            Top,
            Bottom,
            TopLeft,
            TopRight,
            BottomLeft,
            BottomRight,
        ] {
            let out = lock_sizing_rect(edge, start, FRAME, R, MIN);
            assert!((client_ratio(out, FRAME) - R).abs() < 0.002, "{edge:?}");
            match edge {
                Left | TopLeft | BottomLeft => assert_eq!(out.right, start.right, "{edge:?}"),
                _ => assert_eq!(out.left, start.left, "{edge:?}"),
            }
            match edge {
                Top | TopLeft | TopRight => assert_eq!(out.bottom, start.bottom, "{edge:?}"),
                _ => assert_eq!(out.top, start.top, "{edge:?}"),
            }
        }
    }

    #[test]
    fn dragged_edge_keeps_its_axis() {
        let start = rect(1500 + FRAME.0, 700 + FRAME.1);
        let r = lock_sizing_rect(SizingEdge::Right, start, FRAME, R, MIN);
        assert_eq!(r.width(), start.width());
        assert_eq!(r.height() - FRAME.1, (1500.0f64 / R).round() as i32);
        let b = lock_sizing_rect(SizingEdge::Bottom, start, FRAME, R, MIN);
        assert_eq!(b.height(), start.height());
        assert_eq!(b.width() - FRAME.0, (700.0f64 * R).round() as i32);
    }

    #[test]
    fn corner_takes_the_larger_axis() {
        let wide = rect(1600 + FRAME.0, 500 + FRAME.1);
        let out = lock_sizing_rect(SizingEdge::BottomRight, wide, FRAME, R, MIN);
        assert_eq!(out.width(), wide.width());
        let tall = rect(800 + FRAME.0, 900 + FRAME.1);
        let out = lock_sizing_rect(SizingEdge::BottomRight, tall, FRAME, R, MIN);
        assert_eq!(out.height(), tall.height());
    }

    #[test]
    fn too_small_rect_is_lifted_to_the_minimum_with_the_ratio() {
        let tiny = rect(20, 20);
        let out = lock_sizing_rect(SizingEdge::BottomRight, tiny, FRAME, R, MIN);
        let (cw, ch) = (out.width() - FRAME.0, out.height() - FRAME.1);
        assert!(cw >= MIN.0 && ch >= MIN.1, "{cw}x{ch}");
        assert!((client_ratio(out, FRAME) - R).abs() < 0.01);
        // a minimum taller than wide for the ratio
        let out = lock_sizing_rect(SizingEdge::Left, tiny, FRAME, R, (100, 300));
        assert!(out.height() - FRAME.1 >= 300);
    }

    #[test]
    fn odd_frames_and_ratios_stay_well_inside_five_percent() {
        for frame in [(0, 0), (1, 1), (17, 40), (15, 7), (31, 62)] {
            for ratio in [1.6, 4.0 / 3.0, 16.0 / 9.0, 1.0] {
                for (w, h) in [(333, 777), (1001, 599), (2559, 1333), (181, 121)] {
                    for edge in [
                        SizingEdge::Left,
                        SizingEdge::Top,
                        SizingEdge::TopLeft,
                        SizingEdge::BottomRight,
                    ] {
                        let out = lock_sizing_rect(edge, rect(w, h), frame, ratio, MIN);
                        let got = client_ratio(out, frame);
                        assert!(
                            (got - ratio).abs() / ratio < 0.01,
                            "{frame:?} {ratio} {w}x{h} {edge:?}: {got}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_bad_ratio_changes_nothing() {
        let start = rect(900, 500);
        for ratio in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                lock_sizing_rect(SizingEdge::Left, start, FRAME, ratio, MIN),
                start
            );
        }
    }
}
