//! HonorPad — HONOR MagicBook Art 14 触控板设置（托盘弹窗，替代 PC 管家）。

#![windows_subsystem = "windows"]

mod actions;
mod app;
mod events;
mod hid;
mod i18n;
mod icon;
mod protocol;
mod settings;
mod tray;
mod window;

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// 转成以 NUL 结尾的 UTF-16 字符串，供 Win32 宽字符 API 使用。
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() -> eframe::Result {
    // 单实例：已有实例在运行时让它把弹窗弹出来，然后退出。
    if window::is_second_instance() {
        window::signal_show();
        return Ok(());
    }
    window::start_show_listener();

    let lang = i18n::resolve(settings::Settings::load().language.as_deref());
    let title = i18n::tr(lang, "HonorPad — 触控板设置", "HonorPad — Touchpad settings");

    // 双击启动默认弹出弹窗；`--tray`（开机自启）静默停在托盘。
    let start_in_tray = std::env::args().any(|a| a == "--tray");

    // 无边框、透明圆角、置顶、不占任务栏。
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([window::POPUP_W, window::POPUP_H])
            .with_min_inner_size([window::POPUP_W, window::POPUP_H])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_visible(!start_in_tray)
            .with_window_level(egui::WindowLevel::AlwaysOnTop),
        ..Default::default()
    };

    eframe::run_native(
        "HonorPad",
        options,
        Box::new(move |cc| {
            if let Ok(handle) = cc.window_handle() {
                if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                    window::init(win32.hwnd.get(), cc.egui_ctx.clone());
                    if !start_in_tray {
                        window::show_popup();
                    }
                }
            }
            setup_fonts(&cc.egui_ctx);
            setup_style(&cc.egui_ctx);
            tray::spawn(lang);
            Ok(Box::new(app::HonorPadApp::new(&cc.egui_ctx)))
        }),
    )
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // 西文用 Segoe UI，中文用微软雅黑；按顺序回退。
    for (name, path) in [
        ("segoe", "C:\\Windows\\Fonts\\segoeui.ttf"),
        ("yahei", "C:\\Windows\\Fonts\\msyh.ttc"),
        ("simhei", "C:\\Windows\\Fonts\\simhei.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            let data = egui::FontData::from_owned(bytes);
            fonts.font_data.insert(name.to_owned(), std::sync::Arc::new(data));
        }
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        if fonts.font_data.contains_key("segoe") {
            list.insert(0, "segoe".to_owned());
        }
        for name in ["yahei", "simhei"] {
            if fonts.font_data.contains_key(name) {
                list.push(name.to_owned());
            }
        }
    }
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|style| {
        style.visuals.panel_fill = egui::Color32::TRANSPARENT;
        style.visuals.window_fill = egui::Color32::from_rgb(22, 24, 32);
        style.visuals.override_text_color = Some(egui::Color32::from_rgb(236, 239, 248));
        style.spacing.item_spacing = egui::vec2(8.0, 4.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
    });
}
