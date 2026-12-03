//! Package P11: the window keeps its aspect ratio while the border is dragged.
//!
//! The rectangle arithmetic is unit-tested in `panda::aspect_lock`. Here the Windows
//! subclass is checked against a real (hidden) Win32 window in this process:
//! `WM_SIZING` is sent with a rectangle off the ratio and must come back corrected.
//! (A cross-process `WM_SIZING` does not marshal the pointer, hence in-process.)

#[cfg(windows)]
mod windows_subclass {
    use pooltool_gui::panda::aspect_lock::win32;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClientRect, GetWindowRect, SendMessageW, WM_SIZING,
        WMSZ_BOTTOM, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_TOPLEFT, WS_OVERLAPPEDWINDOW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn client_size(r: &RECT, extra: (i32, i32)) -> (i32, i32) {
        (r.right - r.left - extra.0, r.bottom - r.top - extra.1)
    }

    #[test]
    fn wm_sizing_comes_back_at_the_ratio() {
        let class = wide("STATIC");
        let title = wide("p11");
        // SAFETY: plain Win32 calls on a window made and used by this thread only.
        unsafe {
            let hwnd: HWND = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                900,
                700,
                0,
                0,
                0,
                std::ptr::null(),
            );
            assert!(hwnd != 0, "no window");
            win32::set_lock(1.6, 180, 120);
            assert!(win32::install(hwnd as isize));

            let mut window: RECT = std::mem::zeroed();
            let mut client: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut window);
            GetClientRect(hwnd, &mut client);
            let extra = (
                (window.right - window.left) - (client.right - client.left),
                (window.bottom - window.top) - (client.bottom - client.top),
            );
            assert!(extra.0 > 0 && extra.1 > 0, "a window with a frame");

            // Bottom right: the larger axis wins, the top left stays.
            let mut r = RECT {
                left: 50,
                top: 60,
                right: 50 + 1200 + extra.0,
                bottom: 60 + 500 + extra.1,
            };
            let answer = SendMessageW(
                hwnd,
                WM_SIZING,
                WMSZ_BOTTOMRIGHT as usize,
                &mut r as *mut RECT as isize,
            );
            assert_eq!(answer, 1, "WM_SIZING is answered with TRUE");
            let (w, h) = client_size(&r, extra);
            assert_eq!((r.left, r.top), (50, 60));
            assert!((f64::from(w) / f64::from(h) - 1.6).abs() < 0.01, "{w}x{h}");
            assert_eq!(w, 1200);

            // Left edge: the height follows, the right edge stays.
            let mut r = RECT {
                left: 10,
                top: 20,
                right: 10 + 800 + extra.0,
                bottom: 20 + 800 + extra.1,
            };
            SendMessageW(
                hwnd,
                WM_SIZING,
                WMSZ_LEFT as usize,
                &mut r as *mut RECT as isize,
            );
            let (w, h) = client_size(&r, extra);
            assert_eq!(r.right, 10 + 800 + extra.0);
            assert_eq!((w, h), (800, 500));

            // Bottom edge: the width follows.
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 1000 + extra.0,
                bottom: 400 + extra.1,
            };
            SendMessageW(
                hwnd,
                WM_SIZING,
                WMSZ_BOTTOM as usize,
                &mut r as *mut RECT as isize,
            );
            assert_eq!(client_size(&r, extra), (640, 400));

            // Top left: the bottom right stays; a tiny rectangle is lifted to the minimum.
            let mut r = RECT {
                left: 500,
                top: 500,
                right: 520 + extra.0,
                bottom: 520 + extra.1,
            };
            SendMessageW(
                hwnd,
                WM_SIZING,
                WMSZ_TOPLEFT as usize,
                &mut r as *mut RECT as isize,
            );
            let (w, h) = client_size(&r, extra);
            assert_eq!((r.right, r.bottom), (520 + extra.0, 520 + extra.1));
            assert!(w >= 180 && h >= 120, "{w}x{h}");

            // An unlocked window passes the rectangle through (the chain answers 0).
            win32::set_lock(0.0, 1, 1);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 400,
            };
            SendMessageW(
                hwnd,
                WM_SIZING,
                WMSZ_BOTTOM as usize,
                &mut r as *mut RECT as isize,
            );
            assert_eq!((r.right, r.bottom), (1000, 400));

            DestroyWindow(hwnd);
        }
    }
}

#[cfg(not(windows))]
#[test]
fn the_rectangle_arithmetic_is_unit_tested_in_the_crate() {}
