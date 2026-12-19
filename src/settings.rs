//! Persisted app settings: stored in `%APPDATA%\HonorPad\settings.json`.
//!
//! The firmware offers no readback (no readback command), so "current values" can only be saved by this app;
//! every startup, device reconnect and resume from sleep reapplies the saved values.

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
    /// UI language: "zh" / "en"; None = follow the Windows display language.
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

    /// Returns the recommended default when never set.
    pub fn get(&self, setting: Setting) -> u8 {
        self.values
            .get(setting.key())
            .copied()
            .unwrap_or_else(|| setting.default_value())
            .min(setting.max())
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

    /// Writes all 12 settings (recommended defaults for unset ones) to the firmware in fixed order. Returns the number successfully written.
    pub fn apply_all(&self) -> Result<usize, String> {
        let mut applied = 0;
        let mut last_err = None;
        for setting in Setting::ALL {
            if let Err(err) = crate::hid::apply_setting(setting, self.get(setting)) {
                last_err = Some(err);
            } else {
                applied += 1;
            }
        }
        if applied == 0 {
            return Err(last_err.unwrap_or_else(|| "未找到 HONOR 触控板".into()));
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

/// Start with Windows: writes HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
pub mod autostart {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_SZ,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "HonorPad";

    fn open_run() -> Option<HKEY> {
        let sub = crate::wide(RUN_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut key) };
        (status == ERROR_SUCCESS).then_some(key)
    }

    pub fn enable() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let Some(key) = open_run() else { return false };
        let name = crate::wide(VALUE_NAME);
        let value = crate::wide(&format!("\"{}\" --tray", exe.display()));
        let bytes = (value.len() - 1) * 2;
        let status = unsafe {
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, bytes as u32)
        };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS
    }

    pub fn disable() -> bool {
        let Some(key) = open_run() else { return false };
        let name = crate::wide(VALUE_NAME);
        let status = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS || status == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND
    }

    /// Whether the autostart entry is currently present.
    pub fn is_enabled() -> bool {
        use windows_sys::Win32::System::Registry::{RegQueryValueExW, KEY_READ, REG_VALUE_TYPE};
        let sub = crate::wide(RUN_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut key) };
        if status != ERROR_SUCCESS {
            return false;
        }
        let name = crate::wide(VALUE_NAME);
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
            assert!(!settings.values.contains_key(setting.key()));
        }
    }

    #[test]
    fn set_get_and_clamp() {
        let mut settings = Settings::default();
        settings.set(Setting::Vibration, 2);
        settings.set(Setting::Vibration, 9);
        assert_eq!(settings.get(Setting::Vibration), 2);
        assert!(settings.values.contains_key(Setting::Vibration.key()));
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
            assert!(settings.values.contains_key(setting.key()));
            assert_eq!(settings.get(setting), setting.default_value());
        }
    }
}
