//! UI language: Chinese / English. Defaults to the Windows display language; switchable in the footer and persisted.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    /// Picks the language from the Windows UI language: Chinese systems use Chinese, others use English.
    pub fn detect() -> Self {
        let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        if lang_id & 0x3FF == 0x04 {
            Lang::Zh
        } else {
            Lang::En
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        let lower = code.trim().to_ascii_lowercase();
        match lower.as_str() {
            "zh" | "zh-cn" | "zh-hans" | "cn" | "chinese" => Some(Lang::Zh),
            "en" | "en-us" | "en-gb" | "english" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
        }
    }
}

/// Resolves the language from CLI args `--lang zh|en` or saved settings; otherwise follows the system.
pub fn resolve(saved: Option<&str>) -> Lang {
    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--lang=") {
            if let Some(lang) = Lang::from_code(value) {
                return lang;
            }
        }
    }
    let args: Vec<String> = std::env::args().collect();
    for pair in args.windows(2) {
        if pair[0] == "--lang" {
            if let Some(lang) = Lang::from_code(&pair[1]) {
                return lang;
            }
        }
    }
    if let Some(lang) = saved.and_then(Lang::from_code) {
        return lang;
    }
    Lang::detect()
}

/// Returns the string for the given language.
pub fn tr(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

use crate::protocol::Setting;

pub fn setting_title(lang: Lang, setting: Setting) -> &'static str {
    match setting {
        Setting::Sensitivity => tr(lang, "按压灵敏度", "Press sensitivity"),
        Setting::Vibration => tr(lang, "震动强度", "Haptics"),
        Setting::PressText => tr(lang, "文本按压动作", "Text pressure action"),
        Setting::PressPicture => tr(lang, "图片按压动作", "Image pressure action"),
        Setting::ThreeFingerDrag => tr(lang, "三指拖动", "Three-finger drag"),
        Setting::MouseLikeMode => tr(lang, "类鼠标模式", "Mouse-like mode"),
        Setting::EdgeBrightness => tr(lang, "左边沿滑动调节亮度", "Left edge: brightness"),
        Setting::EdgeVolume => tr(lang, "右边沿滑动调节音量", "Right edge: volume"),
        Setting::EdgeControlCenter => tr(lang, "右边沿打开控制中心", "Edge: Control Center"),
        Setting::EdgeCloseOrMinimize => tr(lang, "顶角最小化/关闭窗口", "Corners: minimize / close"),
        Setting::KnuckleScreenshot => tr(lang, "指关节轻敲截图", "Knuckle: screenshot"),
        Setting::KnuckleScreenRecord => tr(lang, "指关节轻敲录屏", "Knuckle: recording"),
    }
}

pub fn setting_hint(lang: Lang, setting: Setting) -> &'static str {
    match setting {
        Setting::Sensitivity => tr(
            lang,
            "低 = 需要更用力按下，高 = 轻按即可触发。",
            "Low needs a firmer press; High triggers on a light press.",
        ),
        Setting::Vibration => tr(
            lang,
            "按压反馈的震动强度。",
            "Haptic feedback strength of the force pad.",
        ),
        Setting::PressText => tr(
            lang,
            "用力按压文本时执行预览等动作。",
            "A firm press on text performs the preview action.",
        ),
        Setting::PressPicture => tr(
            lang,
            "用力按压图片时执行预览等动作。",
            "A firm press on pictures performs the preview action.",
        ),
        Setting::ThreeFingerDrag => tr(
            lang,
            "三指拖动窗口或选中项。",
            "Drag windows or selected items with three fingers.",
        ),
        Setting::MouseLikeMode => tr(
            lang,
            "固件提供的另一种指针响应模式。",
            "The firmware's alternate pointer response mode.",
        ),
        Setting::EdgeBrightness => tr(
            lang,
            "单指沿触控板左边缘上下滑动，调节屏幕亮度。",
            "Slide one finger up or down along the left edge to change screen brightness.",
        ),
        Setting::EdgeVolume => tr(
            lang,
            "单指沿触控板右边缘上下滑动，调节音量。",
            "Slide one finger up or down along the right edge to change volume.",
        ),
        Setting::EdgeControlCenter => tr(
            lang,
            "触控板边缘手势呼出控制中心。",
            "Edge gesture opens the Control Center.",
        ),
        Setting::EdgeCloseOrMinimize => tr(
            lang,
            "点击触控板左上角最小化窗口，右上角关闭窗口。",
            "Tap the top-left corner to minimize, the top-right corner to close the window.",
        ),
        Setting::KnuckleScreenshot => tr(
            lang,
            "单指关节轻敲两下，保存截图到「图片\\屏幕截图」并复制到剪贴板。",
            "Double-knock with one knuckle: saves a screenshot to Pictures\\Screenshots and copies it to the clipboard.",
        ),
        Setting::KnuckleScreenRecord => tr(
            lang,
            "双指关节轻敲两下，开始/结束录屏。",
            "Double-knock with two knuckles starts or stops screen recording.",
        ),
    }
}

pub fn setting_labels(lang: Lang, setting: Setting) -> &'static [&'static str] {
    match setting {
        Setting::Sensitivity => match lang {
            Lang::Zh => &["低", "高"],
            Lang::En => &["Low", "High"],
        },
        Setting::Vibration => match lang {
            Lang::Zh => &["弱", "中", "强"],
            Lang::En => &["Low", "Medium", "High"],
        },
        _ => match lang {
            Lang::Zh => &["关", "开"],
            Lang::En => &["Off", "On"],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(Lang::from_code("zh"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("en-US"), Some(Lang::En));
        assert_eq!(Lang::from_code("fr"), None);
    }

    #[test]
    fn every_setting_has_both_languages() {
        for setting in Setting::ALL {
            for lang in [Lang::Zh, Lang::En] {
                assert!(!setting_title(lang, setting).is_empty());
                assert!(!setting_hint(lang, setting).is_empty());
                assert_eq!(setting_labels(lang, setting).len(), setting.max() as usize + 1);
            }
            assert_ne!(setting_title(Lang::Zh, setting), setting_title(Lang::En, setting));
        }
    }
}
