//! HONOR MagicBook Art 14 触控板固件协议（Goodix 全域压感触控板）。
//!
//! 实测设备：HID `VID_35CC&PID_0104`（部分批次 `27C6:0F9A`），vendor 集合
//! Usage Page `0xFF00` / Usage `0x0001`。
//!
//! 设置通过 9 字节 output report 下发：
//!
//! ```text
//! 0E CC VV 00 00 00 00 00 00
//! ```
//!
//! 手势事件由同一集合以同样格式的 input report 上报（`0E TT PP ...`）。
//! 协议来自 HonorControl / Art14Helper / honor-magicbook-art-touchpad-gestures 的逆向结果。

pub const REPORT_ID: u8 = 0x0E;
pub const REPORT_LEN: usize = 9;
pub const VENDOR_USAGE_PAGE: u16 = 0xFF00;
pub const VENDOR_USAGE: u16 = 0x0001;

/// 使用该协议的触控板型号（Goodix 压感触控板）。release 仅作参考，不参与匹配。
pub const KNOWN_MODELS: [(u16, u16); 2] = [(0x35CC, 0x0104), (0x27C6, 0x0F9A)];

pub fn is_known_model(vid: u16, pid: u16) -> bool {
    KNOWN_MODELS.contains(&(vid, pid))
}

/// 固件开关。值是 output report 的第二个字节（command）。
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

    /// 三指拖动需要额外补发一条 companion report（0x11），否则固件不认。
    pub fn companion_command(self) -> Option<u8> {
        (self == Setting::ThreeFingerDrag).then_some(0x11)
    }

    /// 取值上限：震动强度 0..=2，其余 0..=1。
    pub fn max(self) -> u8 {
        match self {
            Setting::Vibration => 2,
            _ => 1,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Setting::Sensitivity => "按压灵敏度",
            Setting::Vibration => "震动强度",
            Setting::PressText => "文本按压动作",
            Setting::PressPicture => "图片按压动作",
            Setting::ThreeFingerDrag => "三指拖动",
            Setting::MouseLikeMode => "类鼠标模式",
            Setting::EdgeBrightness => "左边沿滑动调节亮度",
            Setting::EdgeVolume => "右边沿滑动调节音量",
            Setting::EdgeControlCenter => "右边沿打开控制中心",
            Setting::EdgeCloseOrMinimize => "顶角最小化/关闭窗口",
            Setting::KnuckleScreenshot => "指关节轻敲截图",
            Setting::KnuckleScreenRecord => "指关节轻敲录屏",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Setting::Sensitivity => "低 = 需要更用力按下，高 = 轻按即可触发。",
            Setting::Vibration => "按压反馈的震动强度。",
            Setting::PressText => "用力按压文本时执行预览等动作。",
            Setting::PressPicture => "用力按压图片时执行预览等动作。",
            Setting::ThreeFingerDrag => "三指拖动窗口或选中项。",
            Setting::MouseLikeMode => "固件提供的另一种指针响应模式。",
            Setting::EdgeBrightness => "单指沿触控板左边缘上下滑动，调节屏幕亮度。",
            Setting::EdgeVolume => "单指沿触控板右边缘上下滑动，调节音量。",
            Setting::EdgeControlCenter => "触控板边缘手势呼出控制中心。",
            Setting::EdgeCloseOrMinimize => "点击触控板左上角最小化窗口，右上角关闭窗口。",
            Setting::KnuckleScreenshot => "单指关节轻敲两下，保存截图到「图片\\屏幕截图」并复制到剪贴板。",
            Setting::KnuckleScreenRecord => "双指关节轻敲两下，开始/结束录屏。",
        }
    }

    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Setting::Sensitivity => &["低", "高"],
            Setting::Vibration => &["弱", "中", "强"],
            _ => &["关", "开"],
        }
    }

    /// 未在 PC 管家里改过时的推荐默认值。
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
            Setting::KnuckleScreenRecord => 0,
        }
    }

    pub fn label(self, value: u8) -> &'static str {
        let labels = self.labels();
        labels.get(value as usize).copied().unwrap_or("?")
    }
}

/// 构造一条 9 字节 output report：`0E CC VV 00..`。
pub fn build_report(command: u8, value: u8) -> [u8; REPORT_LEN] {
    let mut report = [0u8; REPORT_LEN];
    report[0] = REPORT_ID;
    report[1] = command;
    report[2] = value;
    report
}

/// 某个设置对应的全部 report（三指拖动为两条：0x05 后跟 0x11）。
pub fn reports_for(setting: Setting, value: u8) -> Vec<[u8; REPORT_LEN]> {
    let value = value.min(setting.max());
    let mut reports = vec![build_report(setting.command(), value)];
    if let Some(companion) = setting.companion_command() {
        reports.push(build_report(companion, value));
    }
    reports
}

/// 固件 input report 里的手势事件（byte1 = 类型，byte2 = 参数）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// 0x03：左边沿滑动，参数 1 向上 / 2 向下。
    Brightness(bool),
    /// 0x04：右边沿滑动，参数 1 向上 / 2 向下。
    Volume(bool),
    /// 0x05：切换窗口。
    SwitchWindow,
    /// 0x06：指关节轻敲截图。
    Screenshot,
    /// 0x07：指关节轻敲录屏。
    ScreenRecord,
    /// 0x08：最小化窗口。
    MinimizeWindow,
    /// 0x09：关闭窗口。
    CloseWindow,
    /// 0x0A：控制中心。
    ControlCenter,
    /// 0x0B：单指重压。
    HeavyPress,
    /// 0x0C：三指拖动。
    ThreeFingerDrag,
    /// 0x0F：双指重压。
    DoublePress,
    /// 0x10：三指轻触。
    ThreeFingerLightTouch,
}

/// 解析一条 input report。非手势（其他 report id、能力查询响应 0xF0、未知事件、无效方向）返回 None。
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

/// 0x03 / 0x04 连续滑动时的事件去重间隔（毫秒）。
pub const SWIPE_REPEAT_MS: u64 = 150;
/// 指关节轻敲一次可能连发多条 report，此窗口内只截一张。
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
            assert!(!setting.labels().is_empty());
            assert_eq!(setting.labels().len(), setting.max() as usize + 1);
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
        assert_eq!(parse_gesture(&[0x0D, 0x03, 0x01]), None); // 其他 report id
        assert_eq!(parse_gesture(&[0x0E, 0x03, 0x03]), None); // 无效方向
        assert_eq!(parse_gesture(&[0x0E, 0x02, 0x01]), None); // 设置回显
        assert_eq!(parse_gesture(&[0x0E, 0xF0, 0x00]), None); // 能力查询响应
        assert_eq!(parse_gesture(&[0x0E, 0x03]), None); // 太短
        assert_eq!(parse_gesture(&[]), None);
    }

    #[test]
    fn known_models_match() {
        assert!(is_known_model(0x35CC, 0x0104));
        assert!(is_known_model(0x27C6, 0x0F9A));
        assert!(!is_known_model(0x046D, 0xC52B));
    }
}
