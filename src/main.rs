//! HonorPad — HONOR MagicBook Art 14 touchpad settings (tray popup, no PC Manager required).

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

/// Converts to a NUL-terminated UTF-16 string for Win32 wide-char APIs.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() -> eframe::Result {
    // Single instance: if an instance is already running, ask it to show the popup, then exit.
    if window::is_second_instance() {
        window::signal_show();
        return Ok(());
    }
    window::start_show_listener();

    let lang = i18n::resolve(settings::Settings::load().language.as_deref());
    let title = i18n::tr(lang, "HonorPad — 触控板设置", "HonorPad — Touchpad settings");

    // Launching normally pops the popup; `--tray` (autostart) stays silently in the tray.
    let start_in_tray = std::env::args().any(|a| a == "--tray");

    // Borderless, transparent rounded corners, always on top, no taskbar button.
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

    // Segoe UI for Latin text, Microsoft YaHei for Chinese; fall back in order.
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
