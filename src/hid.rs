//! Win32 HID access layer: enumerate the touchpad vendor collection, send 9-byte output reports, read gesture input reports in the background.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CR_SUCCESS,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps,
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};

use crate::protocol::{self, Gesture};

pub const READ_ACCESS: u32 = GENERIC_READ;
pub const WRITE_ACCESS: u32 = GENERIC_WRITE;

#[derive(Clone, Debug)]
pub struct HidInterface {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: u16,
    pub output_report_len: u16,
}

impl HidInterface {
    /// Setting-write target: known model + vendor collection (0xFF00:0001) + output report at least 3 bytes.
    pub fn is_control(&self) -> bool {
        protocol::is_known_model(self.vendor_id, self.product_id)
            && self.usage_page == protocol::VENDOR_USAGE_PAGE
            && self.usage == protocol::VENDOR_USAGE
            && self.output_report_len >= 3
    }

    /// Gesture report source: known model + any vendor-defined page (>= 0xFF00).
    pub fn is_event_source(&self) -> bool {
        protocol::is_known_model(self.vendor_id, self.product_id) && self.usage_page >= 0xFF00
    }
}

/// Lists all present HID interfaces (no administrator rights needed).
pub fn list_present() -> Vec<HidInterface> {
    let mut hid_guid: GUID = GUID::default();
    unsafe { HidD_GetHidGuid(&mut hid_guid) };

    let mut length: u32 = 0;
    let cr = unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &mut length,
            &hid_guid,
            std::ptr::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if cr != CR_SUCCESS || length == 0 {
        return Vec::new();
    }

    let mut buffer = vec![0u16; length as usize];
    let cr = unsafe {
        CM_Get_Device_Interface_ListW(
            &hid_guid,
            std::ptr::null(),
            buffer.as_mut_ptr(),
            length,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if cr != CR_SUCCESS {
        return Vec::new();
    }

    let mut found = Vec::new();
    let mut start = 0usize;
    while start < buffer.len() && buffer[start] != 0 {
        let end = buffer[start..]
            .iter()
            .position(|&c| c == 0)
            .map(|p| start + p)
            .unwrap_or(buffer.len());
        let path = String::from_utf16_lossy(&buffer[start..end]);
        start = end + 1;
        if let Some(info) = query_interface(&path) {
            found.push(info);
        }
    }
    found
}

fn query_interface(path: &str) -> Option<HidInterface> {
    let wpath = crate::wide(path);
    let handle = unsafe {
        CreateFileW(
            wpath.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return None;
    }

    let result = (|| {
        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        if !unsafe { HidD_GetAttributes(handle, &mut attrs) } {
            return None;
        }

        let mut caps = HIDP_CAPS::default();
        let mut preparsed: isize = 0;
        if unsafe { HidD_GetPreparsedData(handle, &mut preparsed) } && preparsed != 0 {
            let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
            unsafe { HidD_FreePreparsedData(preparsed) };
            if status != HIDP_STATUS_SUCCESS {
                caps = HIDP_CAPS::default();
            }
        }

        Some(HidInterface {
            path: path.to_string(),
            vendor_id: attrs.VendorID,
            product_id: attrs.ProductID,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_report_len: caps.InputReportByteLength,
            output_report_len: caps.OutputReportByteLength,
        })
    })();

    unsafe { CloseHandle(handle) };
    result
}

/// Finds the vendor collection used for writing settings.
pub fn find_control() -> Option<HidInterface> {
    list_present().into_iter().find(HidInterface::is_control)
}

fn open(path: &str, access: u32, overlapped: bool) -> Result<HANDLE, String> {
    let wpath = crate::wide(path);
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { 0 };
    let handle = unsafe {
        CreateFileW(
            wpath.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            flags,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        Err(format!("无法打开触控板设备（错误码 {}）", unsafe { GetLastError() }))
    } else {
        Ok(handle)
    }
}

/// Writes one output report. Buffer length uses the device's OutputReportByteLength (usually 9).
pub fn write_report(path: &str, report: &[u8], output_report_len: u16) -> Result<(), String> {
    let len = (output_report_len as usize).max(report.len()).max(3);
    let mut buf = vec![0u8; len];
    let copy = report.len().min(len);
    buf[..copy].copy_from_slice(&report[..copy]);

    let handle = open(path, WRITE_ACCESS, false)?;
    let mut written: u32 = 0;
    let ok = unsafe { WriteFile(handle, buf.as_ptr(), buf.len() as u32, &mut written, std::ptr::null_mut()) };
    let err = unsafe { GetLastError() };
    unsafe { CloseHandle(handle) };
    if ok == 0 || written as usize != buf.len() {
        return Err(format!("写入触控板失败（错误码 {err}）"));
    }
    Ok(())
}

/// Finds the vendor collection and writes one report (retries once: the old path goes stale after reconnect).
pub fn send_report(report: &[u8]) -> Result<(), String> {
    let mut last_err = String::from("未找到 HONOR 触控板（VID 35CC:0104 / 27C6:0F9A）");
    for _ in 0..2 {
        let Some(device) = find_control() else {
            last_err = "未找到 HONOR 触控板（VID 35CC:0104 / 27C6:0F9A）".into();
            continue;
        };
        match write_report(&device.path, report, device.output_report_len) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// Sends the report(s) for one setting (three-finger drag sends two).
pub fn apply_setting(setting: protocol::Setting, value: u8) -> Result<(), String> {
    for report in protocol::reports_for(setting, value) {
        send_report(&report)?;
    }
    Ok(())
}

/// Whether the device is present (one enumeration only).
pub fn touchpad_present() -> bool {
    find_control().is_some()
}

/// Background gesture reader. Stops the thread on Drop.
pub struct GestureReader {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl GestureReader {
    /// Starts the reader thread. Each parsed gesture is sent through `sink`.
    pub fn start(sink: Sender<Gesture>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let thread = thread::spawn(move || reader_loop(&stop_flag, &sink));
        Self { stop, thread: Some(thread) }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for GestureReader {
    fn drop(&mut self) {
        self.stop();
    }
}

const RETRY_MS: u64 = 1000;

fn reader_loop(stop: &AtomicBool, sink: &Sender<Gesture>) {
    while !stop.load(Ordering::SeqCst) {
        let sources: Vec<HidInterface> = list_present()
            .into_iter()
            .filter(HidInterface::is_event_source)
            .collect();
        if sources.is_empty() {
            thread::sleep(Duration::from_millis(RETRY_MS));
            continue;
        }

        // Read only the first vendor collection that opens: gesture reports appear on only one collection,
        // and opening several handles at once would make them steal reports from each other.
        let mut consumed = false;
        for source in &sources {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            if read_device(source, stop, sink) {
                consumed = true;
                break;
            }
        }
        if !consumed {
            thread::sleep(Duration::from_millis(RETRY_MS));
        }
    }
}

/// Block-reads one device until stopped or disconnected. Returns true if it opened successfully (normal stop).
fn read_device(source: &HidInterface, stop: &AtomicBool, sink: &Sender<Gesture>) -> bool {
    let Ok(handle) = open(&source.path, READ_ACCESS, true) else {
        return false;
    };
    let size = (source.input_report_len as usize).max(64);
    let mut buffer = vec![0u8; size];
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if event.is_null() {
        unsafe { CloseHandle(handle) };
        return false;
    }

    let mut opened = true;
    while !stop.load(Ordering::SeqCst) {
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event;
        unsafe { ResetEvent(event) };
        let mut read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                handle,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                &mut overlapped,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                opened = false;
                break;
            }
            // Wait for the read to complete while polling the stop flag.
            let mut done = false;
            while !done {
                let wait = unsafe { WaitForSingleObject(event, 100) };
                if wait == WAIT_OBJECT_0 {
                    let mut transferred: u32 = 0;
                    let res = unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, 1) };
                    if res == 0 {
                        opened = false;
                    }
                    read = transferred;
                    done = true;
                } else if stop.load(Ordering::SeqCst) {
                    unsafe { CancelIoEx(handle, &overlapped) };
                    let mut transferred: u32 = 0;
                    unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, 1) };
                    done = true;
                    opened = true;
                }
            }
        }
        if !opened {
            break;
        }
        if read > 0 {
            if let Some(gesture) = protocol::parse_gesture(&buffer[..read as usize]) {
                if sink.send(gesture).is_err() {
                    opened = true;
                    break;
                }
            }
        }
    }

    unsafe {
        CloseHandle(event);
        CloseHandle(handle);
    }
    opened
}
