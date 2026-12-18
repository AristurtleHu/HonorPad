//! 弹窗窗口：无边框、置顶、贴右下角（任务栏上方），类似 G-Helper 的托盘弹窗。
//!
//! 窗口由 eframe 创建（初始隐藏），显示/隐藏直接用 Win32 `ShowWindow` / `SetWindowPos` 控制，
//! 这样每次弹出都能按当前鼠标所在显示器的工作区重新定位。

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

/// 弹窗逻辑尺寸（DIP）；实际像素按显示器 DPI 缩放。
pub const POPUP_W: f32 = 480.0;
pub const POPUP_H: f32 = 548.0;
/// 距工作区右边缘 / 下边缘的留白。
const MARGIN: f32 = 12.0;
/// 失焦收起后多久内的托盘点击视为「刚才那次点击」，不再重新弹出。
const TOGGLE_GRACE_MS: u64 = 300;

const SHOW_EVENT_NAME: &str = "Local\\HonorPad.Show";
const MUTEX_NAME: &str = "Local\\HonorPad.SingleInstance";

static HWND: OnceLock<isize> = OnceLock::new();
static VISIBLE: AtomicBool = AtomicBool::new(false);
static LAST_HIDDEN: Mutex<Option<Instant>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 记录 eframe 创建的窗口句柄（在 App 初始化时调用一次）。
pub fn init(hwnd: isize) {
    let _ = HWND.set(hwnd);
}

fn handle() -> Option<HWND> {
    HWND.get().copied().filter(|&h| h != 0).map(|h| h as HWND)
}

pub fn is_visible() -> bool {
    // 以 Win32 的实际可见状态为准（窗口可能在外部被显示/隐藏）。
    match handle() {
        Some(hwnd) => unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) != 0 },
        None => VISIBLE.load(Ordering::SeqCst),
    }
}

/// 把弹窗摆到鼠标所在显示器的右下角并置前。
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
}

/// 收起到托盘。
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

/// 托盘左键：可见则收起，不可见则弹出。
pub fn toggle_popup() {
    if is_visible() {
        hide_popup();
        return;
    }
    // 点击托盘时弹窗会先因失焦而收起，避免紧接着的 click-up 又把它弹回来。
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

/// 鼠标所在显示器的工作区（已排除任务栏），物理像素。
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

/// 单实例：已有实例在运行时返回 true。
pub fn is_second_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name = wide(MUTEX_NAME);
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    unsafe { GetLastError() == ERROR_ALREADY_EXISTS }
}

/// 通知已运行的实例把弹窗弹出来。
pub fn signal_show() {
    let name = wide(SHOW_EVENT_NAME);
    let ev = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if !ev.is_null() {
        unsafe {
            SetEvent(ev);
            CloseHandle(ev);
        }
    }
}

/// 后台线程等待「显示弹窗」事件（第二次启动程序时触发）。
pub fn start_show_listener() {
    thread::spawn(|| {
        let name = wide(SHOW_EVENT_NAME);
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

/// 真正退出程序（托盘菜单「退出」）。
pub fn quit() {
    if let Some(hwnd) = handle() {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                0,
                0,
            );
        }
        // 窗口隐藏时 eframe 可能不会立刻处理 WM_CLOSE，兜底直接退出，保证点「退出」一定生效。
        thread::spawn(|| {
            thread::sleep(Duration::from_millis(300));
            std::process::exit(0);
        });
    } else {
        std::process::exit(0);
    }
}
