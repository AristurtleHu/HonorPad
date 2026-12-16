//! 系统事件监听：一个隐藏的消息窗口，监听休眠唤醒（WM_POWERBROADCAST）与
//! 设备到达（WM_DEVICECHANGE），通知后台线程重新下发固件设置。
//!
//! 触控板固件在睡眠/重连后会忘掉所有设置（见 Art14Helper / Honor-PC-Helper 的实测），
//! 所以唤醒和重连后必须重新写一遍。

use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use std::thread;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, HWND_MESSAGE,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WM_DEVICECHANGE, WM_POWERBROADCAST, WNDCLASSW,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    Resume,
    DeviceArrived,
}

static SINK: OnceLock<Sender<SystemEvent>> = OnceLock::new();

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            if wparam as u32 == PBT_APMRESUMEAUTOMATIC || wparam as u32 == PBT_APMRESUMESUSPEND {
                if let Some(sink) = SINK.get() {
                    let _ = sink.send(SystemEvent::Resume);
                }
            }
            1 // TRUE
        }
        WM_DEVICECHANGE => {
            if let Some(sink) = SINK.get() {
                let _ = sink.send(SystemEvent::DeviceArrived);
            }
            1
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 在独立线程里启动消息窗口，把系统事件发到 `sink`。
pub fn spawn_listener(sink: Sender<SystemEvent>) {
    if SINK.set(sink).is_err() {
        return;
    }
    thread::spawn(|| unsafe {
        let class_name: Vec<u16> = "HonorPad.EventWindow\0".encode_utf16().collect();
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    });
}
