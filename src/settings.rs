//! 应用持久化设置：保存在 `%APPDATA%\HonorPad\settings.json`。
//!
//! 固件不提供读回（没有 readback 命令），所以「当前值」只能由本应用保存；
//! 每次启动、设备重连、休眠唤醒后都会把保存的值重新下发一遍。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::protocol::Setting;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// key = Setting::key()，value = 0..=max。
    #[serde(default)]
    pub values: BTreeMap<String, u8>,
    /// 界面语言："zh" / "en"；None = 跟随 Windows 显示语言。
    #[serde(default)]
    pub language: Option<String>,
}

impl Settings {
    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }

    fn path() -> Option<PathBuf> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join("HonorPad").join("settings.json"))
    }

    /// 未设置过的取推荐默认值。
    pub fn get(&self, setting: Setting) -> u8 {
        self.values
            .get(setting.key())
            .copied()
            .unwrap_or_else(|| setting.default_value())
            .min(setting.max())
    }

    /// 用户是否显式设置过（用于启动时决定要不要下发：没设过的保持固件默认，不打扰）。
    #[allow(dead_code)]
    pub fn is_set(&self, setting: Setting) -> bool {
        self.values.contains_key(setting.key())
    }

    pub fn set(&mut self, setting: Setting, value: u8) {
        self.values.insert(setting.key().to_string(), value.min(setting.max()));
    }

    pub fn reset_to_defaults(&mut self) {
        self.values.clear();
        for setting in Setting::ALL {
            self.values
                .insert(setting.key().to_string(), setting.default_value());
        }
    }

    /// 把保存过的所有值按固定顺序重新写入固件。返回成功写入的设置数。
    pub fn apply_all(&self) -> Result<usize, String> {
        let mut applied = 0;
        for setting in Setting::ALL {
            if let Some(&value) = self.values.get(setting.key()) {
                crate::hid::apply_setting(setting, value)?;
                applied += 1;
            }
        }
        Ok(applied)
    }
}

impl Setting {
    pub fn key(self) -> &'static str {
        match self {
            Setting::Sensitivity => "sensitivity",
            Setting::Vibration => "vibration",
            Setting::PressText => "press_text",
            Setting::PressPicture => "press_picture",
            Setting::ThreeFingerDrag => "three_finger_drag",
            Setting::MouseLikeMode => "mouse_like_mode",
            Setting::EdgeBrightness => "edge_brightness",
            Setting::EdgeVolume => "edge_volume",
            Setting::EdgeControlCenter => "edge_control_center",
            Setting::EdgeCloseOrMinimize => "edge_close_or_minimize",
            Setting::KnuckleScreenshot => "knuckle_screenshot",
            Setting::KnuckleScreenRecord => "knuckle_screen_record",
        }
    }
}

/// 开机自启：写 HKCU\Software\Microsoft\Windows\CurrentVersion\Run。
pub mod autostart {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_SZ,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "HonorPad";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_run() -> Option<HKEY> {
        let sub = wide(RUN_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut key) };
        (status == ERROR_SUCCESS).then_some(key)
    }

    pub fn enable() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let Some(key) = open_run() else { return false };
        let name = wide(VALUE_NAME);
        let value = wide(&format!("\"{}\" --tray", exe.display()));
        let bytes = (value.len() - 1) * 2;
        let status = unsafe {
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, bytes as u32)
        };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS
    }

    pub fn disable() -> bool {
        let Some(key) = open_run() else { return false };
        let name = wide(VALUE_NAME);
        let status = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS || status == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND
    }

    /// 当前是否已写入自启项。
    pub fn is_enabled() -> bool {
        use windows_sys::Win32::System::Registry::{RegQueryValueExW, KEY_READ, REG_VALUE_TYPE};
        let sub = wide(RUN_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut key) };
        if status != ERROR_SUCCESS {
            return false;
        }
        let name = wide(VALUE_NAME);
        let mut kind: REG_VALUE_TYPE = 0;
        let mut len: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(key, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut len)
        };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS
    }
}

pub fn autostart_is_enabled() -> bool {
    autostart::is_enabled()
}

pub fn autostart_enable() -> bool {
    autostart::enable()
}

pub fn autostart_disable() -> bool {
    autostart::disable()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_when_unset() {
        let settings = Settings::default();
        for setting in Setting::ALL {
            assert_eq!(settings.get(setting), setting.default_value());
            assert!(!settings.is_set(setting));
        }
    }

    #[test]
    fn set_get_and_clamp() {
        let mut settings = Settings::default();
        settings.set(Setting::Vibration, 2);
        settings.set(Setting::Vibration, 9);
        assert_eq!(settings.get(Setting::Vibration), 2);
        assert!(settings.is_set(Setting::Vibration));
        assert_eq!(settings.get(Setting::EdgeBrightness), 1);
    }

    #[test]
    fn json_round_trip() {
        let mut settings = Settings::default();
        settings.set(Setting::KnuckleScreenshot, 1);
        settings.set(Setting::Vibration, 1);
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(settings, back);
        assert_eq!(back.get(Setting::KnuckleScreenshot), 1);
        assert_eq!(back.get(Setting::Vibration), 1);
    }

    #[test]
    fn reset_fills_all_keys_with_defaults() {
        let mut settings = Settings::default();
        settings.reset_to_defaults();
        for setting in Setting::ALL {
            assert!(settings.is_set(setting));
            assert_eq!(settings.get(setting), setting.default_value());
        }
    }
}
