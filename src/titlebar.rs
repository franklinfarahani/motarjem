//! GPUI 0.2.2 answers WM_NCHITTEST using the previous mouse move. Use the
//! event's actual coordinates, including the first click after a window moves.
use gpui::{Bounds, Pixels, Size, Window, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ScreenToClient,
    },
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub fn minimum_size() -> Size<Pixels> {
    size(px(950.), px(620.))
}

// GPUI 0.2.2 reports full monitor bounds, but uses WINDOWPLACEMENT work-area
// coordinates when opening a normal window. Keep the taskbar outside the editor.
pub fn initial_bounds(cx: &gpui::App) -> Bounds<Pixels> {
    let mut work = Bounds::maximized(None, cx).size;
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        let screen = info.rcMonitor;
        let area = info.rcWork;
        // Convert the physical work area to the logical pixels of this display.
        work.width *= (area.right - area.left) as f32 / (screen.right - screen.left) as f32;
        work.height *= (area.bottom - area.top) as f32 / (screen.bottom - screen.top) as f32;
    }
    centered_editor(work)
}

fn centered_editor(work: Size<Pixels>) -> Bounds<Pixels> {
    let min = minimum_size();
    let width = (work.width - px(48.)).clamp(min.width, px(1440.));
    let height = (work.height - px(48.)).clamp(min.height, px(900.));
    let x = ((work.width - width) / 2.).max(px(0.));
    let y = ((work.height - height) / 2.).max(px(0.));
    Bounds::new(point(x, y), size(width, height))
}

#[test]
fn window_fits_work_area_and_keeps_title_bar_reachable() {
    let desktop = centered_editor(size(px(1920.), px(1032.)));
    assert_eq!(desktop.size, size(px(1440.), px(900.)));
    assert_eq!(desktop.origin, point(px(240.), px(66.)));
    let laptop = centered_editor(size(px(1366.), px(720.)));
    assert_eq!(laptop.size, size(px(1318.), px(672.)));
    assert_eq!(laptop.origin, point(px(24.), px(24.)));
    let small = centered_editor(size(px(960.), px(600.)));
    assert_eq!(small.size, minimum_size());
    assert_eq!(small.origin, point(px(5.), px(0.)));
}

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

unsafe fn area_at(hwnd: HWND, lp: isize, screen_coords: bool, layout: usize) -> Option<u32> {
    let mut p = POINT {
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
        if (screen_coords && ScreenToClient(hwnd, &mut p) == 0)
            || GetClientRect(hwnd, &mut rect) == 0
        {
            return None;
        }
    }
    Some(area(p.x, p.y, rect.right, layout))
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
    // The controls are drawn in the client area. A press can arrive with
    // either a non-client hit code or ordinary client coordinates.
    unsafe {
        match msg {
            WM_SYSCOLORCHANGE | WM_SETTINGCHANGE | WM_THEMECHANGED => crate::palette::changed(),
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK
                if layout != 0 =>
            {
                let hit = if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                    area_at(hwnd, lp, false, layout).unwrap_or(HTCLIENT)
                } else {
                    wp as u32
                };
                if matches!(hit, HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
                    && SetPropW(hwnd, PRESSED, hit as usize as _) != 0
                {
                    SetCapture(hwnd);
                    if GetCapture() == hwnd {
                        return 0;
                    }
                    RemovePropW(hwnd, PRESSED);
                }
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
                    if area_at(hwnd, lp, msg == WM_NCLBUTTONUP, layout) == Some(pressed) {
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
    unsafe { area_at(hwnd, lp, true, layout) }.map_or(hit, |code| code as isize)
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
        let client_point = |offset: i32| (22 << 16) | (rect.right - offset) as isize;
        // Client clicks carry a mouse-key mask, not a non-client hit code.
        for (down, start, end, expected) in [
            (WM_LBUTTONDOWN, 85, 85, SC_MINIMIZE),
            (WM_LBUTTONDOWN, 51, 51, SC_MAXIMIZE),
            (WM_LBUTTONDOWN, 17, 17, SC_CLOSE),
            (WM_LBUTTONDBLCLK, 51, 51, SC_MAXIMIZE),
            (WM_LBUTTONDOWN, 17, 51, 0),
            (WM_LBUTTONDOWN, 140, 17, 0),
        ] {
            SendMessageW(hwnd, down, 1, client_point(start));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, client_point(end));
            let mut event: MSG = std::mem::zeroed();
            let found = PeekMessageW(&mut event, hwnd, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE);
            assert_eq!(found != 0, expected != 0, "client click {start} -> {end}");
            assert_eq!(event.wParam as u32, expected);
        }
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
