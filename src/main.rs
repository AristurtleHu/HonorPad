//! HonorPad — HONOR MagicBook Art 14 触控板设置面板（替代 PC 管家）。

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

use eframe::egui;

fn main() -> eframe::Result {
    // 单实例：已有实例在运行时把它的窗口唤到前台后退出。
    if is_second_instance() {
        focus_existing_window();
        return Ok(());
    }

    let icon_data = egui::IconData {
        rgba: icon::render_rgba(),
        width: 64,
        height: 64,
    };

    let lang = i18n::resolve(settings::Settings::load().language.as_deref());
    let title = i18n::tr(lang, "HonorPad — 触控板设置", "HonorPad — Touchpad settings");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([720.0, 860.0])
            .with_min_inner_size([560.0, 620.0])
            .with_icon(icon_data),
        ..Default::default()
    };

    eframe::run_native(
        "HonorPad",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            setup_style(&cc.egui_ctx);
            tray::spawn(cc.egui_ctx.clone(), lang);
            Ok(Box::new(app::HonorPadApp::new(&cc.egui_ctx)))
        }),
    )
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    for candidate in [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\Deng.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(candidate) {
            let data = egui::FontData::from_owned(bytes);
            fonts.font_data.insert("cjk".to_owned(), std::sync::Arc::new(data));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push("cjk".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|style| {
        style.visuals.panel_fill = egui::Color32::from_rgb(18, 18, 24);
        style.visuals.window_fill = egui::Color32::from_rgb(24, 25, 33);
        style.visuals.widgets.noninteractive.bg_stroke =
            egui::Stroke::new(1.0, egui::Color32::from_rgb(50, 52, 68));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
    });
}

/// 用命名互斥量判断是否已有实例在运行（句柄故意不释放，随进程退出）。
fn is_second_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\HonorPad.SingleInstance"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    unsafe { GetLastError() == ERROR_ALREADY_EXISTS }
}

/// 按窗口标题找到已运行的 HonorPad 窗口并恢复/置前。
fn focus_existing_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };
    let title: Vec<u16> = "HonorPad — 触控板设置"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
    }
}
