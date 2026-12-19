//! Popup window: borderless, always on top, bottom-right corner (above the taskbar), like G-Helper's tray popup.
//!
//! eframe creates the window (initially hidden); show/hide is controlled directly with Win32 `ShowWindow` / `SetWindowPos`,
//! so every popup can be repositioned to the work area of the monitor under the cursor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Threading::{
    CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNORMAL,
};

/// Logical popup size (DIP); actual pixels scale with the monitor DPI.
pub const POPUP_W: f32 = 480.0;
pub const POPUP_H: f32 = 548.0;
/// Margin from the right / bottom edge of the work area.
const MARGIN: f32 = 12.0;
/// How soon after auto-hiding on focus loss a tray click counts as the same click and does not reopen the popup.
const TOGGLE_GRACE_MS: u64 = 300;

const SHOW_EVENT_NAME: &str = "Local\\HonorPad.Show";
const MUTEX_NAME: &str = "Local\\HonorPad.SingleInstance";

static HWND: OnceLock<isize> = OnceLock::new();
static CONTEXT: OnceLock<eframe::egui::Context> = OnceLock::new();
static VISIBLE: AtomicBool = AtomicBool::new(false);
static LAST_HIDDEN: Mutex<Option<Instant>> = Mutex::new(None);

/// Records the eframe window handle and egui context (called once during App initialization).
/// Used to request a repaint when the popup is shown from the tray / second instance, so no polling is needed while hidden.
pub fn init(hwnd: isize, ctx: eframe::egui::Context) {
    let _ = HWND.set(hwnd);
    let _ = CONTEXT.set(ctx);
}

fn handle() -> Option<HWND> {
    HWND.get().copied().filter(|&h| h != 0).map(|h| h as HWND)
}

pub fn is_visible() -> bool {
    // Trust Win32's actual visibility state (the window may be shown/hidden externally).
    match handle() {
        Some(hwnd) => unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) != 0 },
        None => VISIBLE.load(Ordering::SeqCst),
    }
}

/// Places the popup at the bottom-right of the monitor under the cursor and brings it to front.
pub fn show_popup() {
    let Some(hwnd) = handle() else { return };
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let work = work_area();
    let w = (POPUP_W * scale).round() as i32;
    let h = (POPUP_H * scale).round() as i32;
    let margin = (MARGIN * scale).round() as i32;
    let x = (work.right - w - margin).max(work.left);
    let y = (work.bottom - h - margin).max(work.top);
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
    VISIBLE.store(true, Ordering::SeqCst);
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Hides the popup to the tray.
pub fn hide_popup() {
    let Some(hwnd) = handle() else { return };
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
    VISIBLE.store(false, Ordering::SeqCst);
    if let Ok(mut slot) = LAST_HIDDEN.lock() {
        *slot = Some(Instant::now());
    }
}

/// Tray left-click: hide if visible, show if hidden.
pub fn toggle_popup() {
    if is_visible() {
        hide_popup();
        return;
    }
    // Clicking the tray makes the popup lose focus and hide first; avoid the following click-up reopening it right away.
    let just_hidden = LAST_HIDDEN
        .lock()
        .ok()
        .and_then(|slot| *slot)
        .is_some_and(|at| at.elapsed() < Duration::from_millis(TOGGLE_GRACE_MS));
    if just_hidden {
        return;
    }
    show_popup();
}

/// Work area (excluding the taskbar) of the monitor under the cursor, in physical pixels.
fn work_area() -> RECT {
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            return info.rcWork;
        }
        RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
    }
}

/// Single instance: returns true if another instance is already running.
pub fn is_second_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name = crate::wide(MUTEX_NAME);
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    unsafe { GetLastError() == ERROR_ALREADY_EXISTS }
}

/// Asks the running instance to show the popup.
pub fn signal_show() {
    let name = crate::wide(SHOW_EVENT_NAME);
    let ev = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if !ev.is_null() {
        unsafe {
            SetEvent(ev);
            CloseHandle(ev);
        }
    }
}

/// Background thread waiting for the "show popup" event (triggered by launching a second instance).
pub fn start_show_listener() {
    thread::spawn(|| {
        let name = crate::wide(SHOW_EVENT_NAME);
        let ev = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        if ev.is_null() {
            return;
        }
        loop {
            let r = unsafe { WaitForSingleObject(ev, INFINITE) };
            if r == windows_sys::Win32::Foundation::WAIT_OBJECT_0 {
                show_popup();
            }
        }
    });
}

/// Actually exits the app (tray menu "Quit").
///
/// Not using `WM_CLOSE`: eframe handles `CloseRequested` on the next repaint, and a hidden window never repaints,
/// so the close request would hang forever. Settings are saved on every change, so exit directly.
pub fn quit() {
    std::process::exit(0);
}
