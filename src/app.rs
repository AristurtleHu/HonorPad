//! egui 主界面：开关面板 + 边缘手势说明 + 状态栏。关闭窗口时最小化到托盘。

use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};

use crate::events::{self, SystemEvent};
use crate::hid;
use crate::i18n::{self, tr, Lang};
use crate::protocol::{Gesture, Setting};
use crate::settings::Settings;

enum Cmd {
    Set(Setting, u8),
    Reapply,
}

pub struct HonorPadApp {
    settings: Settings,
    lang: Lang,
    present: bool,
    gestures: Receiver<Gesture>,
    commands: Sender<Cmd>,
    last_action: Option<&'static str>,
    last_action_at: Option<Instant>,
    toast: Option<(String, bool, Instant)>,
    autostart: bool,
    hide_hint_shown: bool,
}

impl HonorPadApp {
    pub fn new(ctx: &egui::Context) -> Self {
        let (gesture_tx, gesture_rx) = std::sync::mpsc::channel::<Gesture>();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();
        let (event_tx, event_rx) = std::sync::mpsc::channel::<SystemEvent>();

        let settings_for_thread = Settings::load();
        let ctx_for_thread = ctx.clone();
        std::thread::spawn(move || background_loop(settings_for_thread, gesture_tx, cmd_rx, event_rx, ctx_for_thread));
        events::spawn_listener(event_tx);

        let settings = Settings::load();
        let lang = i18n::resolve(settings.language.as_deref());
        let autostart = crate::settings::autostart_is_enabled();
        let present = hid::touchpad_present();
        Self {
            settings,
            lang,
            present,
            gestures: gesture_rx,
            commands: cmd_tx,
            last_action: None,
            last_action_at: None,
            toast: None,
            autostart,
            hide_hint_shown: false,
        }
    }

    fn set_setting(&mut self, setting: Setting, value: u8) {
        let value = value.min(setting.max());
        self.settings.set(setting, value);
        self.settings.save();
        let _ = self.commands.send(Cmd::Set(setting, value));
        let title = i18n::setting_title(self.lang, setting);
        let label = i18n::setting_labels(self.lang, setting)[value as usize];
        self.toast = Some((
            format!("{}: {title} — {label}", tr(self.lang, "已应用", "Applied")),
            true,
            Instant::now(),
        ));
    }

    fn reapply(&mut self) {
        let _ = self.commands.send(Cmd::Reapply);
        self.toast = Some((
            tr(self.lang, "已把保存的设置重新下发到触控板", "Saved settings were reapplied to the touchpad").into(),
            true,
            Instant::now(),
        ));
    }

    fn set_autostart(&mut self, on: bool) {
        let ok = if on {
            crate::settings::autostart_enable()
        } else {
            crate::settings::autostart_disable()
        };
        if ok {
            self.autostart = on;
            self.toast = Some((
                tr(
                    self.lang,
                    if on { "已开启开机自启" } else { "已关闭开机自启" },
                    if on { "Start with Windows enabled" } else { "Start with Windows disabled" },
                )
                .into(),
                true,
                Instant::now(),
            ));
        } else {
            self.toast = Some((
                tr(self.lang, "写入开机自启注册表失败", "Failed to update the Start with Windows registry entry").into(),
                false,
                Instant::now(),
            ));
        }
    }

    fn set_language(&mut self, ctx: &egui::Context, lang: Lang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        self.settings.language = Some(lang.code().to_string());
        self.settings.save();
        crate::tray::set_language(lang);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(
            tr(lang, "HonorPad — 触控板设置", "HonorPad — Touchpad settings").to_string(),
        ));
    }

    fn drain_background(&mut self) {
        while let Ok(gesture) = self.gestures.try_recv() {
            if let Some(text) = crate::actions::perform(gesture, self.lang) {
                self.last_action = Some(text);
                self.last_action_at = Some(Instant::now());
            }
        }
        // 定期刷新设备在线状态。
        self.present = hid::touchpad_present();
    }
}

fn background_loop(
    settings: Settings,
    gesture_sink: Sender<Gesture>,
    commands: Receiver<Cmd>,
    event_rx: Receiver<SystemEvent>,
    ctx: egui::Context,
) {
    let mut reader = hid::GestureReader::start(gesture_sink.clone());
    // 启动时把用户保存过的值下发（固件睡醒/重连会丢设置）。
    let _ = settings.apply_all();
    loop {
        match commands.recv_timeout(Duration::from_millis(400)) {
            Ok(Cmd::Set(setting, value)) => {
                let _ = hid::apply_setting(setting, value);
            }
            Ok(Cmd::Reapply) => {
                let _ = settings.apply_all();
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // 设备掉线后重启读取线程。
                if !hid::touchpad_present() {
                    reader.stop();
                    std::thread::sleep(Duration::from_millis(800));
                    reader = hid::GestureReader::start(gesture_sink.clone());
                    let _ = settings.apply_all();
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // 系统事件：唤醒 / 设备重连后重新下发设置。
        while let Ok(event) = event_rx.try_recv() {
            match event {
                SystemEvent::Resume => {
                    let _ = settings.apply_all();
                }
                SystemEvent::DeviceArrived => {
                    if hid::touchpad_present() {
                        let _ = settings.apply_all();
                    }
                }
            }
            ctx.request_repaint();
        }
    }
}

impl eframe::App for HonorPadApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_background();

        // 托盘「打开」：显示窗口并置前。
        if crate::tray::take_show_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        // 关闭按钮 = 最小化到托盘（托盘菜单「退出」才真正退出）。
        if ctx.input(|i| i.viewport().close_requested()) && !crate::tray::exit_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hide_hint_shown = true;
        }

        let lang = self.lang;
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::from_rgb(18, 18, 24)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("HonorPad").size(24.0).strong().color(Color32::WHITE));
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "HONOR MagicBook Art 14 触控板设置 · 无需 PC 管家",
                                    "Touchpad settings for HONOR MagicBook Art 14 · no PC Manager required",
                                ))
                                .size(12.5)
                                .color(Color32::from_gray(150)),
                            );
                        });
                    });
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        let (dot, text, color) = if self.present {
                            (
                                "●",
                                tr(lang, "已连接：HONOR 触控板（35CC:0104）", "Connected: HONOR touchpad (35CC:0104)"),
                                Color32::from_rgb(110, 220, 140),
                            )
                        } else {
                            (
                                "○",
                                tr(
                                    lang,
                                    "未检测到 HONOR 触控板（35CC:0104 / 27C6:0F9A）",
                                    "No HONOR touchpad found (35CC:0104 / 27C6:0F9A)",
                                ),
                                Color32::from_rgb(240, 170, 90),
                            )
                        };
                        ui.label(RichText::new(dot).color(color).size(11.0));
                        ui.label(RichText::new(text).color(color).size(12.5));
                    });
                    ui.add_space(10.0);

                    let mut pending: Option<(Setting, u8)> = None;
                    {
                        let settings = &self.settings;
                        let present = self.present;
                        card(
                            ui,
                            tr(lang, "触控板设置", "Touchpad settings"),
                            tr(
                                lang,
                                "所有值写入触控板固件，无需安装任何软件。",
                                "Every value is written straight to the touchpad firmware — no software needed.",
                            ),
                            |ui| {
                                for setting in Setting::ALL {
                                    if let Some(value) = setting_row(ui, settings, setting, present, lang) {
                                        pending = Some((setting, value));
                                    }
                                }
                            },
                        );
                    }
                    if let Some((setting, value)) = pending {
                        self.set_setting(setting, value);
                    }

                    ui.add_space(8.0);

                    card(
                        ui,
                        tr(lang, "边缘与特殊手势", "Edge & special gestures"),
                        tr(
                            lang,
                            "开启对应开关后，用触控板上的手势触发：",
                            "Turn the matching switch on, then use the gesture on the touchpad:",
                        ),
                        |ui| {
                            pad_diagram(ui, lang);
                            ui.add_space(8.0);
                            let rows: [(&str, &str); 6] = [
                                (
                                    tr(lang, "左边沿上下滑动", "Left-edge slide"),
                                    tr(lang, "调节屏幕亮度（单指沿左边缘滑）", "Screen brightness (one finger along the left edge)"),
                                ),
                                (
                                    tr(lang, "右边沿上下滑动", "Right-edge slide"),
                                    tr(lang, "调节音量（单指沿右边缘滑）", "Volume (one finger along the right edge)"),
                                ),
                                (
                                    tr(lang, "单指关节轻敲两下", "One-knuckle double knock"),
                                    tr(lang, "全屏截图，存到「图片\\屏幕截图」并复制到剪贴板", "Screenshot to Pictures\\Screenshots and the clipboard"),
                                ),
                                (
                                    tr(lang, "双指关节轻敲两下", "Two-knuckle double knock"),
                                    tr(lang, "开始/结束录屏（Win+Alt+R）", "Start or stop screen recording (Win+Alt+R)"),
                                ),
                                (
                                    tr(lang, "左上角 / 右上角点击", "Top-left / top-right tap"),
                                    tr(lang, "最小化窗口 / 关闭窗口", "Minimize / close the window"),
                                ),
                                (
                                    tr(lang, "三指左右滑动", "Three-finger swipe"),
                                    tr(lang, "切换窗口", "Switch windows (Alt+Tab)"),
                                ),
                            ];
                            for (name, desc) in rows {
                                ui.horizontal(|ui| {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new("•").color(Color32::from_rgb(120, 140, 255)));
                                    ui.label(RichText::new(name).color(Color32::from_gray(225)).size(13.0));
                                    ui.label(RichText::new("—").color(Color32::from_gray(90)));
                                    ui.label(RichText::new(desc).color(Color32::from_gray(150)).size(12.0));
                                });
                                ui.add_space(2.0);
                            }
                        },
                    );

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        if ui.button(tr(lang, "重新下发全部设置", "Reapply all settings")).clicked() {
                            self.reapply();
                        }
                        let auto_label = if self.autostart {
                            tr(lang, "✓ 开机自启", "✓ Start with Windows")
                        } else {
                            tr(lang, "开机自启", "Start with Windows")
                        };
                        if ui.button(auto_label).clicked() {
                            self.set_autostart(!self.autostart);
                        }
                        if ui.button(tr(lang, "恢复推荐默认值", "Restore defaults")).clicked() {
                            self.settings.reset_to_defaults();
                            self.settings.save();
                            self.reapply();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(16.0);
                            let target = if lang == Lang::Zh { Lang::En } else { Lang::Zh };
                            let label = if lang == Lang::Zh { "English" } else { "中文" };
                            if ui.button(label).on_hover_text(tr(lang, "切换界面语言", "Switch UI language")).clicked() {
                                self.set_language(ctx, target);
                            }
                        });
                    });

                    if let Some((text, ok, at)) = &self.toast {
                        if at.elapsed() < Duration::from_secs(4) {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                ui.label(
                                    RichText::new(text)
                                        .size(12.5)
                                        .color(if *ok { Color32::from_rgb(120, 220, 150) } else { Color32::from_rgb(240, 120, 120) }),
                                );
                            });
                        } else {
                            self.toast = None;
                        }
                    }

                    if let (Some(action), Some(at)) = (self.last_action, self.last_action_at) {
                        if at.elapsed() < Duration::from_secs(5) {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                ui.label(
                                    RichText::new(format!("{}: {action}", tr(lang, "最近手势", "Last gesture")))
                                        .size(12.0)
                                        .color(Color32::from_gray(130)),
                                );
                            });
                        }
                    }
                    ui.add_space(16.0);
                });
            });

        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

fn card(ui: &mut egui::Ui, title: &str, subtitle: &str, add: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE
        .fill(Color32::from_rgb(28, 29, 38))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .outer_margin(Margin::symmetric(16, 0))
        .stroke(Stroke::new(1.0, Color32::from_rgb(44, 46, 60)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(14.0).strong().color(Color32::from_gray(235)));
            ui.add_space(2.0);
            ui.label(RichText::new(subtitle).size(11.5).color(Color32::from_gray(135)));
            ui.add_space(8.0);
            add(ui);
        });
}

/// 画一张触控板示意图：左右边缘高亮（亮度/音量），四角标注最小化/关闭。
fn pad_diagram(ui: &mut egui::Ui, lang: Lang) {
    let width = ui.available_width().min(420.0);
    let height = 128.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let painter = ui.painter();
    let bg = Color32::from_rgb(24, 26, 36);
    let border = Color32::from_rgb(74, 82, 120);
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.2, border),
        egui::StrokeKind::Inside,
    );
    let left_band = egui::Rect::from_min_max(rect.min + Vec2::new(0.0, 10.0), egui::pos2(rect.left() + 26.0, rect.bottom() - 10.0));
    let right_band = egui::Rect::from_min_max(egui::pos2(rect.right() - 26.0, rect.top() + 10.0), rect.max - Vec2::new(0.0, 10.0));
    painter.rect_filled(left_band, CornerRadius::same(6), Color32::from_rgba_unmultiplied(110, 140, 255, 46));
    painter.rect_filled(right_band, CornerRadius::same(6), Color32::from_rgba_unmultiplied(110, 220, 180, 46));
    let font = egui::FontId::proportional(11.0);
    painter.text(
        left_band.center(),
        egui::Align2::CENTER_CENTER,
        "☀",
        font.clone(),
        Color32::from_rgb(150, 175, 255),
    );
    painter.text(
        right_band.center(),
        egui::Align2::CENTER_CENTER,
        "♪",
        font.clone(),
        Color32::from_rgb(130, 225, 190),
    );
    let center = rect.center();
    painter.text(
        center - Vec2::new(0.0, 10.0),
        egui::Align2::CENTER_CENTER,
        tr(lang, "触控板", "Touchpad"),
        egui::FontId::proportional(13.0),
        Color32::from_gray(140),
    );
    painter.text(
        center + Vec2::new(0.0, 12.0),
        egui::Align2::CENTER_CENTER,
        tr(
            lang,
            "左边缘上下滑 = 亮度 · 右边缘上下滑 = 音量 · 轻敲 = 截图",
            "Left edge = brightness · Right edge = volume · Knock = screenshot",
        ),
        egui::FontId::proportional(10.5),
        Color32::from_gray(120),
    );
    let corner_font = egui::FontId::proportional(10.0);
    painter.text(
        rect.min + Vec2::new(34.0, 12.0),
        egui::Align2::LEFT_TOP,
        tr(lang, "最小化", "Minimize"),
        corner_font.clone(),
        Color32::from_gray(150),
    );
    painter.text(
        rect.max - Vec2::new(34.0, 12.0),
        egui::Align2::RIGHT_BOTTOM,
        tr(lang, "关闭", "Close"),
        corner_font,
        Color32::from_gray(150),
    );
}

/// 画一行设置，返回新选中的值（未改动为 None）。
fn setting_row(ui: &mut egui::Ui, settings: &Settings, setting: Setting, present: bool, lang: Lang) -> Option<u8> {
    let current = settings.get(setting);
    let mut picked = None;
    // 固定行高：左侧文字区按内容宽度，右侧按钮组靠右排列。
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 44.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let hint = i18n::setting_hint(lang, setting);
            ui.vertical(|ui| {
                ui.label(RichText::new(i18n::setting_title(lang, setting)).size(13.5).color(Color32::from_gray(230)));
                ui.add(
                    egui::Label::new(RichText::new(hint).size(11.0).color(Color32::from_gray(125))).truncate(),
                )
                .on_hover_text(hint);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (value, label) in i18n::setting_labels(lang, setting).iter().enumerate().rev() {
                    let value = value as u8;
                    let selected = value == current;
                    let text = RichText::new(*label).size(12.5).color(if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_gray(170)
                    });
                    let button = egui::Button::new(text)
                        .min_size(Vec2::new(40.0, 26.0))
                        .fill(if selected { Color32::from_rgb(86, 110, 232) } else { Color32::from_rgb(40, 42, 56) })
                        .corner_radius(CornerRadius::same(6));
                    if ui.add_enabled(present, button).clicked() && !selected {
                        picked = Some(value);
                    }
                }
            });
        },
    );
    ui.separator();
    ui.add_space(2.0);
    picked
}
