//! GPUI 0.2.2 answers WM_NCHITTEST using the previous mouse move. Use the
//! event's actual coordinates, including the first click after a window moves.
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub fn install(window: &Window, height: f32) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    // gpui-component 0.5.1 uses TITLE_BAR_HEIGHT for each control's width.
    let scale = window.scale_factor();
    let button = (34. * scale).round() as usize;
    let height = (height * scale).round() as usize;
    let layout = if window.is_fullscreen() {
        0
    } else {
        height << 16 | button
    };
    // Reusing the callback and id updates the dimensions on zoom and DPI changes.
    unsafe {
        SetWindowSubclass(handle.hwnd.get() as HWND, Some(hit_test), 1, layout);
    }
}

fn area(x: i32, y: i32, width: i32, layout: usize) -> u32 {
    let button = (layout & 0xffff) as i32;
    if y < 0 || y >= (layout >> 16) as i32 || x < 0 || x >= width {
        return HTCLIENT;
    }
    match width - x {
        d if d <= button => HTCLOSE,
        d if d <= 2 * button => HTMAXBUTTON,
        d if d <= 3 * button => HTMINBUTTON,
        _ => HTCAPTION,
    }
}

const PRESSED: windows_sys::core::PCWSTR = windows_sys::core::w!("Motarjem.CaptionButton");

fn command(button: u32, maximized: bool) -> u32 {
    match button {
        HTMINBUTTON => SC_MINIMIZE,
        HTMAXBUTTON if maximized => SC_RESTORE,
        HTMAXBUTTON => SC_MAXIMIZE,
        HTCLOSE => SC_CLOSE,
        _ => unreachable!(),
    }
}

unsafe extern "system" fn hit_test(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    layout: usize,
) -> isize {
    // GPUI can consume a non-client mouse event before its window-control
    // handler runs. Own the whole click, including release outside the button.
    // Store the hit code (never a pointer) on the individual HWND.
    unsafe {
        match msg {
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK
                if layout != 0
                    && matches!(wp as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
                    && SetPropW(hwnd, PRESSED, wp as _) != 0 =>
            {
                SetCapture(hwnd);
                if GetCapture() == hwnd {
                    return 0;
                }
                RemovePropW(hwnd, PRESSED);
            }
            WM_CAPTURECHANGED | WM_CANCELMODE | WM_NCDESTROY => {
                RemovePropW(hwnd, PRESSED);
            }
            WM_LBUTTONUP | WM_NCLBUTTONUP => {
                let pressed = RemovePropW(hwnd, PRESSED) as usize as u32;
                if pressed != 0 {
                    if GetCapture() == hwnd {
                        ReleaseCapture();
                    }
                    let mut p = POINT {
                        x: lp as i16 as i32,
                        y: (lp >> 16) as i16 as i32,
                    };
                    if msg == WM_NCLBUTTONUP && ScreenToClient(hwnd, &mut p) == 0 {
                        return 0;
                    }
                    let mut rect = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    if GetClientRect(hwnd, &mut rect) != 0
                        && area(p.x, p.y, rect.right, layout) == pressed
                    {
                        // Queue the standard command so WM_CLOSE still runs
                        // the app's unsaved-caption confirmation.
                        PostMessageW(
                            hwnd,
                            WM_SYSCOMMAND,
                            command(pressed, IsZoomed(hwnd) != 0) as usize,
                            0,
                        );
                    }
                    return 0;
                }
            }
            _ => {}
        }
    }
    // Let Windows handle the move loop, snapping, double-click and system menu.
    if wp == HTCAPTION as usize
        && matches!(msg, WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCRBUTTONUP)
    {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    let hit = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    if msg != WM_NCHITTEST
        || layout == 0
        || !matches!(
            hit as u32,
            HTCLIENT | HTCAPTION | HTMINBUTTON | HTMAXBUTTON | HTCLOSE
        )
    {
        return hit;
    }
    let mut point = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if ScreenToClient(hwnd, &mut point) == 0 || GetClientRect(hwnd, &mut rect) == 0 {
            return hit;
        }
    }
    area(point.x, point.y, rect.right, layout) as isize
}

#[test]
fn caption_excludes_buttons_and_editor() {
    let layout = (43 << 16) | 34;
    assert_eq!(area(10, 5, 1000, 0), HTCLIENT);
    for (x, y, hit) in [
        (4, 20, HTCAPTION),
        (897, 40, HTCAPTION),
        (898, 20, HTMINBUTTON),
        (932, 20, HTMAXBUTTON),
        (966, 20, HTCLOSE),
        (20, 43, HTCLIENT),
    ] {
        assert_eq!(area(x, y, 1000, layout), hit);
    }
}

#[test]
fn windows_routes_drag_and_double_click_to_system_commands() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COMMAND: AtomicUsize = AtomicUsize::new(0);
    // Observe commands on a private hidden window without entering a move loop.
    unsafe extern "system" fn observe(
        hwnd: HWND,
        msg: u32,
        wp: usize,
        lp: isize,
        _: usize,
        _: usize,
    ) -> isize {
        if msg == WM_SYSCOMMAND {
            COMMAND.store(wp & 0xfff0, Ordering::Relaxed);
            return 0;
        }
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("BUTTON"),
            std::ptr::null(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            800,
            600,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        assert_ne!(SetWindowSubclass(hwnd, Some(observe), 2, 0), 0);
        assert_ne!(
            SetWindowSubclass(hwnd, Some(hit_test), 1, (43 << 16) | 34),
            0
        );
        let mut p = POINT { x: 140, y: 22 };
        assert_ne!(
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut p),
            0
        );
        let coords = ((p.y as isize) << 16) | (p.x as u16 as isize);
        let hit = SendMessageW(hwnd, WM_NCHITTEST, 0, coords);
        assert_eq!(hit, HTCAPTION as isize);
        for (msg, command) in [
            (WM_NCLBUTTONDOWN, SC_MOVE),
            (WM_NCLBUTTONDBLCLK, SC_MAXIMIZE),
        ] {
            SendMessageW(hwnd, msg, hit as usize, coords);
            assert_eq!(COMMAND.swap(0, Ordering::Relaxed), command as usize);
        }
        // Release over the original button queues one system command. Releasing
        // in the editor instead cancels the click.
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_ne!(GetClientRect(hwnd, &mut rect), 0);
        for (hit, offset, expected) in [
            (HTMINBUTTON, 85, SC_MINIMIZE),
            (HTMAXBUTTON, 51, SC_MAXIMIZE),
            (HTCLOSE, 17, SC_CLOSE),
            (HTCLOSE, 140, 0),
        ] {
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, hit as usize, 0);
            let coords = (22 << 16) | (rect.right - offset) as isize;
            SendMessageW(hwnd, WM_LBUTTONUP, 0, coords);
            let mut event: MSG = std::mem::zeroed();
            let found = PeekMessageW(&mut event, hwnd, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE);
            assert_eq!(found != 0, expected != 0);
            assert_eq!(event.wParam as u32, expected);
        }
        assert_eq!(command(HTMAXBUTTON, true), SC_RESTORE);
        DestroyWindow(hwnd);
    }
}
