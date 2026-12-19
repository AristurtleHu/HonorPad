//! Gestures → system actions: brightness, volume, screenshot, minimize/close window, Control Center.
//!
//! The firmware only reports gestures (except volume, which some models handle in firmware);
//! the actual system actions are performed here — the same thing PC Manager does on Windows.

use std::cell::RefCell;
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_DIB;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYEVENTF_KEYUP, VK_LWIN, VK_MENU,
};
use windows_sys::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Screenshots, KF_FLAG_DEFAULT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, PostMessageW, ShowWindow, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_MINIMIZE, WM_CLOSE,
};

use crate::protocol::Gesture;

const VK_TAB: u8 = 0x09;
const VK_R: u8 = 0x52;
const VK_A: u8 = 0x41;
const VK_S: u8 = 0x53;
const VK_VOLUME_UP: u8 = 0xAF;
const VK_VOLUME_DOWN: u8 = 0xAE;

fn tap(vk: u8) {
    unsafe {
        keybd_event(vk, 0, 0, 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn combo(modifiers: &[u8], key: u8) {
    unsafe {
        for &m in modifiers {
            keybd_event(m, 0, 0, 0);
        }
        tap(key);
        for &m in modifiers.iter().rev() {
            keybd_event(m, 0, KEYEVENTF_KEYUP, 0);
        }
    }
}

thread_local! {
    /// Last performed gesture and time (used for swipe/knock debouncing).
    static LAST_GESTURE: std::cell::RefCell<Option<(Gesture, std::time::Instant)>> =
        const { std::cell::RefCell::new(None) };
}

/// Performs the same gesture only once inside the debounce window: 150 ms for swipes, 800 ms for knocks.
fn debounced(gesture: Gesture) -> bool {
    let window = match gesture {
        Gesture::Brightness(_) | Gesture::Volume(_) => crate::protocol::SWIPE_REPEAT_MS,
        Gesture::Screenshot | Gesture::ScreenRecord => crate::protocol::KNUCKLE_DEBOUNCE_MS,
        _ => 0,
    };
    if window == 0 {
        return false;
    }
    LAST_GESTURE.with(|cell| {
        let mut last = cell.borrow_mut();
        let now = std::time::Instant::now();
        if let Some((prev, at)) = *last {
            if prev == gesture && now.duration_since(at).as_millis() < window as u128 {
                return true;
            }
        }
        *last = Some((gesture, now));
        false
    })
}

/// Executes the system action for a gesture. Returns a localized action description (for the UI hint); None means no action.
pub fn perform(gesture: Gesture, lang: crate::i18n::Lang) -> Option<&'static str> {
    use crate::i18n::tr;
    if debounced(gesture) {
        return None;
    }
    match gesture {
        Gesture::Brightness(up) => {
            step_brightness(up);
            Some(if up {
                tr(lang, "亮度 +", "Brightness +")
            } else {
                tr(lang, "亮度 -", "Brightness -")
            })
        }
        Gesture::Volume(up) => {
            tap(if up { VK_VOLUME_UP } else { VK_VOLUME_DOWN });
            Some(if up {
                tr(lang, "音量 +", "Volume +")
            } else {
                tr(lang, "音量 -", "Volume -")
            })
        }
        Gesture::SwitchWindow => {
            combo(&[VK_MENU as u8], VK_TAB);
            Some(tr(lang, "切换窗口", "Switch window"))
        }
        Gesture::Screenshot => match take_screenshot() {
            Ok(_) => Some(tr(lang, "截图", "Screenshot")),
            Err(_) => Some(tr(lang, "截图失败", "Screenshot failed")),
        },
        Gesture::ScreenRecord => {
            combo(&[VK_LWIN as u8, VK_MENU as u8], VK_R);
            Some(tr(lang, "录屏", "Screen recording"))
        }
        Gesture::MinimizeWindow => {
            let hwnd = unsafe { GetForegroundWindow() };
            if !hwnd.is_null() {
                unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            }
            Some(tr(lang, "最小化窗口", "Minimize window"))
        }
        Gesture::CloseWindow => {
            let hwnd = unsafe { GetForegroundWindow() };
            if !hwnd.is_null() {
                unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
            }
            Some(tr(lang, "关闭窗口", "Close window"))
        }
        Gesture::ControlCenter => {
            combo(&[VK_LWIN as u8], VK_A);
            Some(tr(lang, "控制中心", "Control Center"))
        }
        Gesture::ThreeFingerLightTouch => {
            combo(&[VK_LWIN as u8], VK_S);
            Some(tr(lang, "搜索", "Search"))
        }
        Gesture::HeavyPress | Gesture::ThreeFingerDrag | Gesture::DoublePress => None,
    }
}

// ───────────────────────────── Brightness ─────────────────────────────

thread_local! {
    static WMI: RefCell<Option<wmi::WMIConnection>> = const { RefCell::new(None) };
}

fn with_wmi<T>(f: impl FnOnce(&wmi::WMIConnection) -> Result<T, String>) -> Result<T, String> {
    WMI.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let com = wmi::COMLibrary::new().map_err(|e| e.to_string())?;
            let con = wmi::WMIConnection::with_namespace_path("ROOT\\WMI", com).map_err(|e| e.to_string())?;
            *slot = Some(con);
        }
        f(slot.as_ref().unwrap())
    })
}

/// HONOR ACPI-WMI requires administrator rights; after one failure fall back for the rest of the session instead of retrying on every swipe.
static HONOR_WMI_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Prefer HONOR ACPI-WMI's `06 35 <direction>` (the firmware adjusts brightness and Windows shows the OSD);
/// on failure fall back to `WmiSetBrightness` to change the percentage directly.
fn step_brightness(up: bool) {
    if !HONOR_WMI_UNAVAILABLE.load(Ordering::Relaxed) {
        if honor_brightness_step(up).is_ok() {
            return;
        }
        HONOR_WMI_UNAVAILABLE.store(true, Ordering::Relaxed);
    }
    let _ = wmi_brightness_by(if up { 3 } else { -3 });
}

fn honor_brightness_step(up: bool) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct OemWmiInstance {
        #[serde(rename = "__Path")]
        path: String,
        #[serde(rename = "InstanceName")]
        instance_name: Option<String>,
    }

    with_wmi(|con| {
        let instances: Vec<OemWmiInstance> = con
            .raw_query("SELECT * FROM OemWMIMethod")
            .map_err(|e| e.to_string())?;
        let instance = instances
            .iter()
            .find(|i| {
                i.instance_name
                    .as_deref()
                    .is_some_and(|n| n.ends_with("HWMI_0"))
            })
            .or_else(|| instances.first())
            .ok_or_else(|| "OemWMIMethod 不存在".to_string())?;

        let class = con.get_object("OemWMIMethod").map_err(|e| e.to_string())?;
        let method = class
            .get_method("OemWMIfun")
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "OemWMIfun 不存在".to_string())?;
        let in_params = method.spawn_instance().map_err(|e| e.to_string())?;
        let mut input = [0u8; 64];
        input[0] = 0x06; // group: display
        input[1] = 0x35; // command: brightness step
        input[2] = if up { 0x00 } else { 0x01 };
        in_params
            .put_property("u8Input", input.to_vec())
            .map_err(|e| e.to_string())?;
        let out = con
            .exec_method(&instance.path, "OemWMIfun", Some(&in_params))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "BIOS 无响应".to_string())?;
        let output: Vec<u8> = out
            .get_property("u8Output")
            .map_err(|e| e.to_string())?
            .try_into()
            .map_err(|_| "BIOS 响应格式异常".to_string())?;
        if output.first().copied().unwrap_or(1) != 0 {
            return Err(format!("BIOS 拒绝（代码 {}）", output.first().copied().unwrap_or(255)));
        }
        Ok(())
    })
}

fn wmi_brightness_by(delta: i32) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct MonitorBrightness {
        #[serde(rename = "CurrentBrightness")]
        current: Option<u32>,
    }
    #[derive(serde::Deserialize)]
    struct MonitorMethod {
        #[serde(rename = "__Path")]
        path: String,
    }

    with_wmi(|con| {
        let current: Vec<MonitorBrightness> = con
            .raw_query("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=True")
            .map_err(|e| e.to_string())?;
        let current = current
            .iter()
            .find_map(|m| m.current)
            .ok_or_else(|| "没有可调亮度的内置屏幕".to_string())?;
        let target = (current as i32 + delta).clamp(0, 100) as u8;

        let methods: Vec<MonitorMethod> = con
            .raw_query("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=True")
            .map_err(|e| e.to_string())?;
        let class = con
            .get_object("WmiMonitorBrightnessMethods")
            .map_err(|e| e.to_string())?;
        let method = class
            .get_method("WmiSetBrightness")
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "WmiSetBrightness 不存在".to_string())?;
        for monitor in &methods {
            let in_params = method.spawn_instance().map_err(|e| e.to_string())?;
            in_params
                .put_property("Timeout", 0u32)
                .map_err(|e| e.to_string())?;
            in_params
                .put_property("Brightness", target)
                .map_err(|e| e.to_string())?;
            con.exec_method(&monitor.path, "WmiSetBrightness", Some(&in_params))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

// ───────────────────────────── Screenshot ─────────────────────────────

struct Shot {
    width: i32,
    height: i32,
    /// Top-down, BGRA.
    bgra: Vec<u8>,
}

fn capture_virtual_screen() -> Result<Shot, String> {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if width <= 0 || height <= 0 {
            return Err("屏幕尺寸无效".into());
        }

        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return Err("GetDC 失败".into());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateCompatibleDC 失败".into());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateDIBSection 失败".into());
        }

        let old = SelectObject(mem_dc, bitmap);
        let ok = BitBlt(mem_dc, 0, 0, width, height, screen_dc, x, y, SRCCOPY);
        SelectObject(mem_dc, old);
        let result = if ok != 0 {
            let len = width as usize * height as usize * 4;
            let mut bgra = vec![0u8; len];
            std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), len);
            Ok(Shot { width, height, bgra })
        } else {
            Err("BitBlt 失败".into())
        };
        DeleteObject(bitmap);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        result
    }
}

fn bgra_to_rgba(shot: &Shot) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(shot.bgra.len());
    for px in shot.bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    rgba
}

/// Bottom-up 32-bit CF_DIB (BITMAPINFOHEADER + pixels).
fn dib_bytes(shot: &Shot) -> Vec<u8> {
    let header_len = std::mem::size_of::<BITMAPINFOHEADER>();
    let stride = shot.width as usize * 4;
    let mut dib = vec![0u8; header_len + stride * shot.height as usize];
    let header = BITMAPINFOHEADER {
        biSize: header_len as u32,
        biWidth: shot.width,
        biHeight: shot.height, // positive = bottom-up
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: (stride * shot.height as usize) as u32,
        ..Default::default()
    };
    dib[..header_len].copy_from_slice(unsafe {
        std::slice::from_raw_parts(&header as *const BITMAPINFOHEADER as *const u8, header_len)
    });
    for row in 0..shot.height as usize {
        let src = row * stride;
        let dst = header_len + (shot.height as usize - 1 - row) * stride;
        dib[dst..dst + stride].copy_from_slice(&shot.bgra[src..src + stride]);
    }
    dib
}

fn screenshots_folder() -> PathBuf {
    unsafe {
        let mut ptr: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut ptr);
        if hr == 0 && !ptr.is_null() {
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            CoTaskMemFree(ptr as *const c_void);
            return PathBuf::from(path);
        }
    }
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    profile.join("Pictures").join("Screenshots")
}

fn timestamp_name() -> String {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    format!(
        "Screenshot_{:04}{:02}{:02}_{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

/// Full-screen screenshot: saves a PNG to Pictures\Screenshots and copies it to the clipboard. Returns the saved path.
pub fn take_screenshot() -> Result<PathBuf, String> {
    let shot = capture_virtual_screen()?;
    let rgba = bgra_to_rgba(&shot);

    let folder = screenshots_folder();
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let stem = timestamp_name();
    let mut path = folder.join(format!("{stem}.png"));
    let mut copy = 2;
    while path.exists() {
        path = folder.join(format!("{stem}_{copy}.png"));
        copy += 1;
    }

    let file = fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), shot.width as u32, shot.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    drop(writer);

    let _ = copy_to_clipboard(&shot, &rgba);
    Ok(path)
}

fn copy_to_clipboard(shot: &Shot, rgba: &[u8]) -> bool {
    // Re-encode a PNG copy under the "PNG" clipboard format so browsers/chat apps can paste it directly.
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, shot.width as u32, shot.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = encoder.write_header() {
            let _ = writer.write_image_data(rgba);
        }
    }
    let dib = dib_bytes(shot);

    unsafe {
        // The clipboard may be briefly held by another app; retry a few times.
        let mut opened = false;
        for _ in 0..3 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            return false;
        }
        EmptyClipboard();
        let png_format = RegisterClipboardFormatW(crate::wide("PNG").as_ptr());
        let mut ok = put_clipboard(CF_DIB as u32, &dib);
        if png_format != 0 {
            ok |= put_clipboard(png_format, &png_bytes);
        }
        CloseClipboard();
        ok
    }
}

unsafe fn put_clipboard(format: u32, data: &[u8]) -> bool {
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
    if mem.is_null() {
        return false;
    }
    let ptr = GlobalLock(mem) as *mut u8;
    if ptr.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
    GlobalUnlock(mem);
    if SetClipboardData(format, mem).is_null() {
        return false;
    }
    true
}
