//! HONOR MagicBook Art 14 touchpad firmware protocol (Goodix force touchpad).
//!
//! Tested device: HID `VID_35CC&PID_0104` (some batches `27C6:0F9A`), vendor collection
//! Usage Page `0xFF00` / Usage `0x0001`.
//!
//! Settings are sent as a 9-byte output report:
//!
//! ```text
//! 0E CC VV 00 00 00 00 00 00
//! ```
//!
//! Gesture events are reported by the same collection as input reports in the same format (`0E TT PP ...`).
//! Protocol cross-validated from HonorControl / Art14Helper / honor-magicbook-art-touchpad-gestures reverse engineering.

pub const REPORT_ID: u8 = 0x0E;
pub const REPORT_LEN: usize = 9;
pub const VENDOR_USAGE_PAGE: u16 = 0xFF00;
pub const VENDOR_USAGE: u16 = 0x0001;

/// Touchpad models using this protocol (Goodix force touchpad). Release is informational only and not used for matching.
pub const KNOWN_MODELS: [(u16, u16); 2] = [(0x35CC, 0x0104), (0x27C6, 0x0F9A)];

pub fn is_known_model(vid: u16, pid: u16) -> bool {
    KNOWN_MODELS.contains(&(vid, pid))
}

/// Firmware switches. The value is the second byte of the output report (command).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Setting {
    Sensitivity = 0x01,
    Vibration = 0x02,
    PressText = 0x03,
    PressPicture = 0x04,
    ThreeFingerDrag = 0x05,
    MouseLikeMode = 0x06,
    EdgeBrightness = 0x07,
    EdgeVolume = 0x08,
    EdgeControlCenter = 0x09,
    EdgeCloseOrMinimize = 0x0A,
    KnuckleScreenshot = 0x0B,
    KnuckleScreenRecord = 0x0C,
}

impl Setting {
    pub const ALL: [Setting; 12] = [
        Setting::Sensitivity,
        Setting::Vibration,
        Setting::PressText,
        Setting::PressPicture,
        Setting::ThreeFingerDrag,
        Setting::MouseLikeMode,
        Setting::EdgeBrightness,
        Setting::EdgeVolume,
        Setting::EdgeControlCenter,
        Setting::EdgeCloseOrMinimize,
        Setting::KnuckleScreenshot,
        Setting::KnuckleScreenRecord,
    ];

    pub fn command(self) -> u8 {
        self as u8
    }

    /// Three-finger drag needs an extra companion report (0x11), otherwise the firmware ignores it.
    pub fn companion_command(self) -> Option<u8> {
        (self == Setting::ThreeFingerDrag).then_some(0x11)
    }

    /// Value upper bound: haptics 0..=2, everything else 0..=1.
    pub fn max(self) -> u8 {
        match self {
            Setting::Vibration => 2,
            _ => 1,
        }
    }

    /// Recommended defaults when not changed in PC Manager.
    pub fn default_value(self) -> u8 {
        match self {
            Setting::Sensitivity => 0,
            Setting::Vibration => 0,
            Setting::PressText => 1,
            Setting::PressPicture => 1,
            Setting::ThreeFingerDrag => 0,
            Setting::MouseLikeMode => 0,
            Setting::EdgeBrightness => 1,
            Setting::EdgeVolume => 1,
            Setting::EdgeControlCenter => 1,
            Setting::EdgeCloseOrMinimize => 0,
            Setting::KnuckleScreenshot => 1,
            Setting::KnuckleScreenRecord => 1,
        }
    }
}

/// Builds a 9-byte output report: `0E CC VV 00..`.
pub fn build_report(command: u8, value: u8) -> [u8; REPORT_LEN] {
    let mut report = [0u8; REPORT_LEN];
    report[0] = REPORT_ID;
    report[1] = command;
    report[2] = value;
    report
}

/// All reports for one setting (three-finger drag is two: 0x05 followed by 0x11).
pub fn reports_for(setting: Setting, value: u8) -> Vec<[u8; REPORT_LEN]> {
    let value = value.min(setting.max());
    let mut reports = vec![build_report(setting.command(), value)];
    if let Some(companion) = setting.companion_command() {
        reports.push(build_report(companion, value));
    }
    reports
}

/// Gesture events in firmware input reports (byte1 = type, byte2 = parameter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// 0x03: left-edge swipe, parameter 1 up / 2 down.
    Brightness(bool),
    /// 0x04: right-edge swipe, parameter 1 up / 2 down.
    Volume(bool),
    /// 0x05: switch window.
    SwitchWindow,
    /// 0x06: knuckle double-knock screenshot.
    Screenshot,
    /// 0x07: knuckle double-knock screen recording.
    ScreenRecord,
    /// 0x08: minimize window.
    MinimizeWindow,
    /// 0x09: close window.
    CloseWindow,
    /// 0x0A: Control Center.
    ControlCenter,
    /// 0x0B: single-finger heavy press.
    HeavyPress,
    /// 0x0C: three-finger drag.
    ThreeFingerDrag,
    /// 0x0F: two-finger heavy press.
    DoublePress,
    /// 0x10: three-finger light touch.
    ThreeFingerLightTouch,
}

/// Parses one input report. Returns None for non-gestures (other report ids, capability response 0xF0, unknown events, invalid direction).
pub fn parse_gesture(report: &[u8]) -> Option<Gesture> {
    if report.len() < 3 || report[0] != REPORT_ID {
        return None;
    }
    let (kind, param) = (report[1], report[2]);
    match kind {
        0x03 => match param {
            1 => Some(Gesture::Brightness(true)),
            2 => Some(Gesture::Brightness(false)),
            _ => None,
        },
        0x04 => match param {
            1 => Some(Gesture::Volume(true)),
            2 => Some(Gesture::Volume(false)),
            _ => None,
        },
        0x05 => Some(Gesture::SwitchWindow),
        0x06 => Some(Gesture::Screenshot),
        0x07 => Some(Gesture::ScreenRecord),
        0x08 => Some(Gesture::MinimizeWindow),
        0x09 => Some(Gesture::CloseWindow),
        0x0A => Some(Gesture::ControlCenter),
        0x0B => Some(Gesture::HeavyPress),
        0x0C => Some(Gesture::ThreeFingerDrag),
        0x0F => Some(Gesture::DoublePress),
        0x10 => Some(Gesture::ThreeFingerLightTouch),
        _ => None,
    }
}

/// Event dedup interval for continuous 0x03 / 0x04 swipes (milliseconds).
pub const SWIPE_REPEAT_MS: u64 = 150;
/// One knuckle knock may emit several reports; take only one screenshot within this window.
pub const KNUCKLE_DEBOUNCE_MS: u64 = 800;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_layout_is_padded_to_nine_bytes() {
        assert_eq!(
            build_report(Setting::Vibration.command(), 1),
            [0x0E, 0x02, 0x01, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            build_report(Setting::KnuckleScreenshot.command(), 0),
            [0x0E, 0x0B, 0x00, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn every_setting_has_unique_command_and_valid_default() {
        let mut seen = std::collections::HashSet::new();
        for setting in Setting::ALL {
            assert!(seen.insert(setting.command()), "{setting:?} duplicate command");
            assert!(setting.default_value() <= setting.max());
            assert_eq!(crate::i18n::setting_labels(crate::i18n::Lang::Zh, setting).len(), setting.max() as usize + 1);
        }
    }

    #[test]
    fn three_finger_drag_sends_companion_report() {
        let reports = reports_for(Setting::ThreeFingerDrag, 1);
        assert_eq!(reports.len(), 2);
        assert_eq!(&reports[0][..3], &[0x0E, 0x05, 0x01]);
        assert_eq!(&reports[1][..3], &[0x0E, 0x11, 0x01]);
        assert_eq!(reports_for(Setting::Vibration, 2).len(), 1);
    }

    #[test]
    fn value_is_clamped_to_setting_range() {
        assert_eq!(reports_for(Setting::Sensitivity, 9)[0][2], 1);
        assert_eq!(reports_for(Setting::Vibration, 9)[0][2], 2);
        assert_eq!(reports_for(Setting::Vibration, 2)[0][2], 2);
    }

    #[test]
    fn parses_gesture_reports() {
        assert_eq!(parse_gesture(&[0x0E, 0x03, 0x01]), Some(Gesture::Brightness(true)));
        assert_eq!(parse_gesture(&[0x0E, 0x03, 0x02, 0, 0]), Some(Gesture::Brightness(false)));
        assert_eq!(parse_gesture(&[0x0E, 0x04, 0x01]), Some(Gesture::Volume(true)));
        assert_eq!(parse_gesture(&[0x0E, 0x04, 0x02]), Some(Gesture::Volume(false)));
        assert_eq!(parse_gesture(&[0x0E, 0x06, 0x00]), Some(Gesture::Screenshot));
        assert_eq!(parse_gesture(&[0x0E, 0x07, 0x00]), Some(Gesture::ScreenRecord));
        assert_eq!(parse_gesture(&[0x0E, 0x08, 0x00]), Some(Gesture::MinimizeWindow));
        assert_eq!(parse_gesture(&[0x0E, 0x09, 0x00]), Some(Gesture::CloseWindow));
        assert_eq!(parse_gesture(&[0x0E, 0x0A, 0x03]), Some(Gesture::ControlCenter));
    }

    #[test]
    fn ignores_non_gesture_reports() {
        assert_eq!(parse_gesture(&[0x0D, 0x03, 0x01]), None); // other report id
        assert_eq!(parse_gesture(&[0x0E, 0x03, 0x03]), None); // invalid direction
        assert_eq!(parse_gesture(&[0x0E, 0x02, 0x01]), None); // setting echo
        assert_eq!(parse_gesture(&[0x0E, 0xF0, 0x00]), None); // capability query response
        assert_eq!(parse_gesture(&[0x0E, 0x03]), None); // too short
        assert_eq!(parse_gesture(&[]), None);
    }

    #[test]
    fn known_models_match() {
        assert!(is_known_model(0x35CC, 0x0104));
        assert!(is_known_model(0x27C6, 0x0F9A));
        assert!(!is_known_model(0x046D, 0xC52B));
    }
}
