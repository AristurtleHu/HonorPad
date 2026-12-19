//! System event listener: a hidden message window watching for resume from sleep (WM_POWERBROADCAST)
//! and device arrival (WM_DEVICECHANGE), notifying the background thread to reapply firmware settings.
//!
//! The touchpad firmware forgets all settings after sleep/reconnect (observed by Art14Helper / Honor-PC-Helper),
//! so settings must be written again after wake and reconnect.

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

/// Starts the message window on a dedicated thread and sends system events to `sink`.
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
