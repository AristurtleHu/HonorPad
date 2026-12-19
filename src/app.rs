//! Main UI: borderless rounded popup (G-Helper style).
//!
//! Layout: custom draggable title bar → touchpad diagram → two setting cards → fixed footer (actions never scroll away).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    Vec2,
};

use crate::events::{self, SystemEvent};
use crate::hid;
use crate::i18n::{self, tr, Lang};
use crate::protocol::{Gesture, Setting};
use crate::settings::Settings;

const BG_PANEL: Color32 = Color32::from_rgb(22, 24, 32);
const BG_CARD: Color32 = Color32::from_rgb(30, 33, 44);
const BG_INSET: Color32 = Color32::from_rgb(16, 18, 25);
const BORDER: Color32 = Color32::from_rgb(48, 52, 70);
const ACCENT: Color32 = Color32::from_rgb(92, 124, 250);
const ACCENT_DIM: Color32 = Color32::from_rgb(52, 64, 120);
const TEXT: Color32 = Color32::from_rgb(236, 239, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(142, 150, 172);
const TEXT_DIM: Color32 = Color32::from_rgb(100, 108, 130);
const GREEN: Color32 = Color32::from_rgb(88, 214, 141);
const AMBER: Color32 = Color32::from_rgb(245, 176, 65);

const TOAST_MS: u64 = 3200;

enum Cmd {
    Set(Setting, u8),
    Reapply,
}

/// State shared between the background thread and the UI.
struct Shared {
    lang: AtomicU8,
    present: AtomicBool,
    last_action: Mutex<Option<(&'static str, Instant)>>,
}

fn lang_code(lang: Lang) -> u8 {
    match lang {
        Lang::Zh => 0,
        Lang::En => 1,
    }
}

fn lang_from_code(code: u8) -> Lang {
    if code == 0 {
        Lang::Zh
    } else {
        Lang::En
    }
}

pub struct HonorPadApp {
    settings: Settings,
    lang: Lang,
    shared: Arc<Shared>,
    commands: Sender<Cmd>,
    toast: Option<(String, bool, Instant)>,
    autostart: bool,
    was_focused: bool,
    /// Hidden to tray after launch (eframe forces the window visible after the first frame; hide it again on the next frame).
    hide_on_startup: u8,
    icon_tex: Option<egui::TextureHandle>,
}

impl HonorPadApp {
    pub fn new(ctx: &egui::Context) -> Self {
        let (gesture_tx, gesture_rx) = std::sync::mpsc::channel::<Gesture>();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();
        let (event_tx, event_rx) = std::sync::mpsc::channel::<SystemEvent>();

        let settings = Settings::load();
        let lang = i18n::resolve(settings.language.as_deref());
        let shared = Arc::new(Shared {
            lang: AtomicU8::new(lang_code(lang)),
            present: AtomicBool::new(hid::touchpad_present()),
            last_action: Mutex::new(None),
        });

        let worker_shared = shared.clone();
        let worker_settings = settings.clone();
        let ctx_for_thread = ctx.clone();
        std::thread::spawn(move || {
            background_loop(
                worker_settings,
                worker_shared,
                gesture_tx,
                gesture_rx,
                cmd_rx,
                event_rx,
                ctx_for_thread,
            )
        });
        events::spawn_listener(event_tx);

        const ICON_PX: u32 = 256;
        let icon_tex = ctx.load_texture(
            "app-icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [ICON_PX as usize, ICON_PX as usize],
                &crate::icon::render_rgba(ICON_PX),
            ),
            egui::TextureOptions {
                magnification: egui::TextureFilter::Linear,
                minification: egui::TextureFilter::Linear,
                wrap_mode: egui::TextureWrapMode::ClampToEdge,
                mipmap_mode: Some(egui::TextureFilter::Linear),
            },
        );

        Self {
            settings,
            lang,
            shared,
            commands: cmd_tx,
            toast: None,
            autostart: crate::settings::autostart_is_enabled(),
            was_focused: false,
            hide_on_startup: if std::env::args().any(|a| a == "--tray") { 2 } else { 0 },
            icon_tex: Some(icon_tex),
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
            tr(self.lang, "已重新下发全部设置", "All settings reapplied").into(),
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
            crate::tray::sync_autostart();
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

    fn set_language(&mut self, lang: Lang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        self.shared.lang.store(lang_code(lang), Ordering::SeqCst);
        self.settings.language = Some(lang.code().to_string());
        self.settings.save();
        crate::tray::set_language(lang);
    }

    fn present(&self) -> bool {
        self.shared.present.load(Ordering::SeqCst)
    }

    fn recent_action(&self) -> Option<&'static str> {
        let slot = self.shared.last_action.lock().ok()?;
        slot.and_then(|(text, at)| (at.elapsed() < Duration::from_secs(6)).then_some(text))
    }
}

fn background_loop(
    settings: Settings,
    shared: Arc<Shared>,
    gesture_tx: Sender<Gesture>,
    gestures: Receiver<Gesture>,
    commands: Receiver<Cmd>,
    events_rx: Receiver<SystemEvent>,
    ctx: egui::Context,
) {
    let mut reader = hid::GestureReader::start(gesture_tx.clone());
    // Apply the saved values (including recommended defaults) once at startup.
    let _ = settings.apply_all();
    let mut last_presence_check = Instant::now();

    loop {
        // Gesture actions run on the background thread, so they keep working while the window is hidden.
        while let Ok(gesture) = gestures.try_recv() {
            let lang = lang_from_code(shared.lang.load(Ordering::SeqCst));
            if let Some(text) = crate::actions::perform(gesture, lang) {
                if let Ok(mut slot) = shared.last_action.lock() {
                    *slot = Some((text, Instant::now()));
                }
                ctx.request_repaint();
            }
        }
        match commands.recv_timeout(Duration::from_millis(25)) {
            Ok(Cmd::Set(setting, value)) => {
                let _ = hid::apply_setting(setting, value);
            }
            Ok(Cmd::Reapply) => {
                let _ = settings.apply_all();
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // System events: reapply settings after wake / device reconnect.
        while let Ok(event) = events_rx.try_recv() {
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
        // Restart the reader thread after the device disconnects; refresh presence at a low rate.
        if last_presence_check.elapsed() >= Duration::from_millis(800) {
            last_presence_check = Instant::now();
            let present = hid::touchpad_present();
            let was = shared.present.swap(present, Ordering::SeqCst);
            if was && !present {
                reader.stop();
            } else if !was && present {
                reader = hid::GestureReader::start(gesture_tx.clone());
                let _ = settings.apply_all();
            }
            if was != present {
                ctx.request_repaint();
            }
        }
    }
}

impl eframe::App for HonorPadApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Start hidden in the tray: eframe forces the window visible after the first frame (post_rendering); hide it again on the next frame.
        if self.hide_on_startup > 0 {
            self.hide_on_startup -= 1;
            if self.hide_on_startup == 0 {
                crate::window::hide_popup();
            }
            ctx.request_repaint();
        }
        // Auto-hide on focus loss (clicking elsewhere).
        // Only track focus while visible: egui's focused may be a stale true while hidden,
        // otherwise the first frame after showing (before the focus event arrives) would be mistaken for focus loss and hide it immediately.
        let visible = crate::window::is_visible();
        let focused = ctx.input(|i| i.focused);
        if visible {
            if !self.was_focused && focused {
                // Re-read the registry every time the popup opens so the UI stays in sync with autostart changed from the tray menu.
                self.autostart = crate::settings::autostart_is_enabled();
            }
            if self.was_focused && !focused {
                crate::window::hide_popup();
            }
            self.was_focused = focused;
        } else {
            self.was_focused = false;
        }

        // Poll while the popup is visible (focus loss / gesture hint); when hidden, rely on show_popup requesting a repaint.
        if crate::window::is_visible() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        let lang = self.lang;
        let present = self.present();

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                // Leave an outer margin for the shadow; rounded background + clipped content.
                let outer = ui.max_rect().shrink(8.0);
                let shadow = egui::Shadow {
                    offset: [0, 6],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(140),
                };
                ui.painter().add(shadow.as_shape(outer, CornerRadius::same(14)));
                ui.painter().rect_filled(outer, CornerRadius::same(14), BG_PANEL);
                ui.painter().rect_stroke(
                    outer,
                    CornerRadius::same(14),
                    Stroke::new(1.0, Color32::from_rgb(56, 60, 80)),
                    egui::StrokeKind::Inside,
                );

                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(outer)
                        .layout(Layout::top_down(Align::Min)),
                );
                content.set_clip_rect(outer);

                // Title bar (draggable)
                title_bar(&mut content, self, lang, present);

                // Fixed footer
                egui::TopBottomPanel::bottom("footer")
                    .exact_height(50.0)
                    .show_separator_line(false)
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(14, 8)))
                    .show_inside(&mut content, |ui| footer(ui, self, lang));

                // Center content
                egui::CentralPanel::default()
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(14, 2)))
                    .show_inside(&mut content, |ui| {
                        let mut pending: Option<(Setting, u8)> = None;
                        // Touchpad diagram
                        Frame::NONE
                            .fill(BG_CARD)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(12))
                            .stroke(Stroke::new(1.0, BORDER))
                            .show(ui, |ui| touchpad_visual(ui, &self.settings, lang));

                        ui.add_space(12.0);

                        // Two setting cards
                        ui.columns(2, |cols| {
                            let mut set = |setting: Setting, value: u8| {
                                pending = Some((setting, value));
                            };
                            setting_card(
                                &mut cols[0],
                                tr(lang, "手感与按压", "FEEL & PRESSURE"),
                                &[
                                    Setting::Sensitivity,
                                    Setting::Vibration,
                                    Setting::PressText,
                                    Setting::PressPicture,
                                    Setting::ThreeFingerDrag,
                                    Setting::MouseLikeMode,
                                ],
                                &self.settings,
                                present,
                                lang,
                                &mut set,
                            );
                            setting_card(
                                &mut cols[1],
                                tr(lang, "边缘与手势", "EDGES & GESTURES"),
                                &[
                                    Setting::EdgeBrightness,
                                    Setting::EdgeVolume,
                                    Setting::EdgeControlCenter,
                                    Setting::EdgeCloseOrMinimize,
                                    Setting::KnuckleScreenshot,
                                    Setting::KnuckleScreenRecord,
                                ],
                                &self.settings,
                                present,
                                lang,
                                &mut set,
                            );
                        });

                        if let Some((setting, value)) = pending {
                            self.set_setting(setting, value);
                        }
                    });
            });

        // Toast overlay
        if let Some((text, ok, at)) = &self.toast {
            if at.elapsed() < Duration::from_millis(TOAST_MS) {
                egui::Area::new(egui::Id::new("toast"))
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -64.0))
                    .interactable(false)
                    .show(ctx, |ui| {
                        Frame::NONE
                            .fill(Color32::from_rgb(40, 44, 60))
                            .stroke(Stroke::new(
                                1.0,
                                if *ok { Color32::from_rgb(70, 130, 100) } else { Color32::from_rgb(150, 80, 80) },
                            ))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(14, 7))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(text).size(12.0).color(TEXT))
                                        .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.toast = None;
            }
        }
    }
}

/// Custom title bar: icon + title + connection status + close button; drag an empty area to move the window.
fn title_bar(ui: &mut egui::Ui, app: &HonorPadApp, lang: Lang, present: bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click_and_drag());
    if resp.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }

    let painter = ui.painter().with_clip_rect(rect);
    // App icon
    if let Some(tex) = &app.icon_tex {
        let icon_rect = Rect::from_min_size(rect.left_top() + Vec2::new(16.0, 12.0), Vec2::splat(22.0));
        painter.image(
            tex.id(),
            icon_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.text(
        egui::pos2(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        "HonorPad",
        FontId::proportional(15.0),
        TEXT,
    );

    // Connection status
    let (label, color) = if present {
        (tr(lang, "已连接", "Connected"), GREEN)
    } else {
        (tr(lang, "未检测到触控板", "No touchpad"), AMBER)
    };
    let galley = painter.layout_no_wrap(label.to_string(), FontId::proportional(11.5), color);
    let text_x = rect.right() - 48.0 - galley.size().x;
    painter.circle_filled(egui::pos2(text_x - 9.0, rect.center().y), 3.5, color);
    painter.galley(
        egui::pos2(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );

    // Collapse button
    let btn_rect = Rect::from_min_size(egui::pos2(rect.right() - 40.0, rect.top() + 9.0), Vec2::splat(28.0));
    let btn = egui::Button::new(RichText::new("×").size(18.0).color(TEXT_MUTED))
        .frame(false)
        .min_size(Vec2::splat(28.0));
    let btn_resp = ui.put(btn_rect, btn).on_hover_text(tr(lang, "收起到托盘", "Hide to tray"));
    if btn_resp.clicked() {
        crate::window::hide_popup();
    }
}

/// One settings card: heading + setting rows.
fn setting_card(
    ui: &mut egui::Ui,
    title: &str,
    settings: &[Setting],
    current: &Settings,
    present: bool,
    lang: Lang,
    on_change: &mut dyn FnMut(Setting, u8),
) {
    Frame::NONE
        .fill(BG_CARD)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0, BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(10.5).color(TEXT_DIM).strong());
            ui.add_space(6.0);
            for (i, &setting) in settings.iter().enumerate() {
                if i > 0 {
                    ui.add_space(2.0);
                }
                if let Some(value) = setting_row(ui, current, setting, present, lang) {
                    on_change(setting, value);
                }
            }
        });
}

/// One setting row: name on the left (tooltip hint, truncated if too long), toggle or segmented selector on the right.
fn setting_row(ui: &mut egui::Ui, settings: &Settings, setting: Setting, present: bool, lang: Lang) -> Option<u8> {
    let current = settings.get(setting);
    let mut picked = None;
    let title = i18n::setting_title(lang, setting);
    let is_bool = is_boolean(setting, lang);
    // Right-side control width: 38 for a toggle; segmented selectors use the measured text width (same as segmented()).
    let control_w = if is_bool {
        38.0
    } else {
        let font = FontId::proportional(11.5);
        i18n::setting_labels(lang, setting)
            .iter()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap(label.to_string(), font.clone(), TEXT)
                    .size()
                    .x
                    + 14.0
            })
            .sum::<f32>()
            + 4.0
    };

    let row = ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            // Left text area: width-limited, ellipsized when too long so it never overlaps the right-side control.
            let text_w = (ui.available_width() - control_w - 8.0).max(40.0);
            ui.allocate_ui_with_layout(
                Vec2::new(text_w, 34.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(title).size(12.5).color(TEXT))
                            .truncate(),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if is_bool {
                    let mut on = current == 1;
                    if toggle(ui, &mut on, present) {
                        picked = Some(if on { 1 } else { 0 });
                    }
                } else if let Some(v) = segmented(ui, setting.key(), i18n::setting_labels(lang, setting), current, present) {
                    picked = Some(v);
                }
            });
        },
    );
    row.response.on_hover_text(i18n::setting_hint(lang, setting));
    picked
}

/// Only two-option Off/On switches are booleans; sensitivity (Low/High) and haptics (Low/Medium/High) use segmented selectors.
fn is_boolean(setting: Setting, lang: Lang) -> bool {
    let labels = i18n::setting_labels(lang, setting);
    labels.len() == 2 && (labels[0] == "关" || labels[0] == "Off")
}

/// Toggle: pill track + sliding knob. Returns whether it was clicked to switch.
fn toggle(ui: &mut egui::Ui, on: &mut bool, enabled: bool) -> bool {
    let (rect, mut resp) = ui.allocate_exact_size(
        Vec2::new(38.0, 22.0),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let hovered = enabled && resp.hovered();

    let off_track = if hovered { Color32::from_rgb(70, 76, 96) } else { Color32::from_rgb(54, 58, 76) };
    let track = if enabled { lerp_color(off_track, ACCENT, t) } else { Color32::from_rgb(42, 46, 60) };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), track);

    let knob_r = 8.0;
    let min_x = rect.left() + 3.0 + knob_r;
    let max_x = rect.right() - 3.0 - knob_r;
    let cx = min_x + (max_x - min_x) * t;
    let knob_color = if enabled { Color32::from_rgb(250, 251, 255) } else { Color32::from_rgb(120, 126, 146) };
    painter.circle_filled(egui::pos2(cx, rect.center().y), knob_r, knob_color);

    if resp.clicked() && enabled {
        *on = !*on;
        resp.mark_changed();
        return true;
    }
    false
}

/// Segmented selector (2–3 options). Returns the newly selected value.
fn segmented(
    ui: &mut egui::Ui,
    salt: &'static str,
    options: &[&str],
    current: u8,
    enabled: bool,
) -> Option<u8> {
    let height = 24.0;
    let font = FontId::proportional(11.5);
    let pad = 7.0;
    let widths: Vec<f32> = options
        .iter()
        .map(|label| {
            let w = ui
                .painter()
                .layout_no_wrap(label.to_string(), font.clone(), TEXT)
                .size()
                .x;
            w + pad * 2.0
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), BG_INSET);

    let mut picked = None;
    let mut x = rect.left() + 2.0;
    for (i, label) in options.iter().enumerate() {
        let w = widths[i];
        let item = Rect::from_min_size(egui::pos2(x, rect.top() + 2.0), Vec2::new(w, height - 4.0));
        let id = ui.make_persistent_id(("seg", salt, i));
        let resp = ui.interact(item, id, if enabled { Sense::click() } else { Sense::hover() });
        let selected = current as usize == i;
        let hovered = enabled && resp.hovered();
        if selected {
            let fill = if enabled { ACCENT } else { ACCENT_DIM };
            ui.painter().rect_filled(item, CornerRadius::same(6), fill);
        } else if hovered {
            ui.painter().rect_filled(item, CornerRadius::same(6), Color32::from_rgb(40, 44, 60));
        }
        let color = if selected {
            Color32::WHITE
        } else if !enabled {
            TEXT_DIM
        } else if hovered {
            TEXT
        } else {
            TEXT_MUTED
        };
        let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), color);
        ui.painter().galley(
            egui::pos2(item.center().x - galley.size().x / 2.0, item.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        if resp.clicked() && enabled && !selected {
            picked = Some(i as u8);
        }
        x += w;
    }
    picked
}

/// Touchpad diagram: enabled edges/corners light up.
fn touchpad_visual(ui: &mut egui::Ui, settings: &Settings, lang: Lang) {
    let width = ui.available_width();
    let height = 112.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);

    painter.rect_filled(rect, CornerRadius::same(10), BG_INSET);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, Color32::from_rgb(58, 64, 88)),
        egui::StrokeKind::Inside,
    );

    let on_edge = |s: Setting| settings.get(s) == 1;
    let brightness_on = on_edge(Setting::EdgeBrightness);
    let volume_on = on_edge(Setting::EdgeVolume);
    let corners_on = on_edge(Setting::EdgeCloseOrMinimize);
    let shot_on = on_edge(Setting::KnuckleScreenshot);
    let record_on = on_edge(Setting::KnuckleScreenRecord);

    // Left/right edge bands
    let band_w = 22.0;
    let left_band = Rect::from_min_max(
        egui::pos2(rect.left() + 8.0, rect.top() + 10.0),
        egui::pos2(rect.left() + 8.0 + band_w, rect.bottom() - 10.0),
    );
    let right_band = Rect::from_min_max(
        egui::pos2(rect.right() - 8.0 - band_w, rect.top() + 10.0),
        egui::pos2(rect.right() - 8.0, rect.bottom() - 10.0),
    );
    let dim_band = Color32::from_rgb(34, 37, 50);
    painter.rect_filled(
        left_band,
        CornerRadius::same(6),
        if brightness_on { Color32::from_rgba_unmultiplied(92, 124, 250, 90) } else { dim_band },
    );
    painter.rect_filled(
        right_band,
        CornerRadius::same(6),
        if volume_on { Color32::from_rgba_unmultiplied(88, 214, 141, 80) } else { dim_band },
    );
    let band_font = FontId::proportional(11.0);
    painter.text(
        left_band.center(),
        Align2::CENTER_CENTER,
        "☀",
        band_font.clone(),
        if brightness_on { Color32::from_rgb(190, 205, 255) } else { TEXT_DIM },
    );
    painter.text(
        right_band.center(),
        Align2::CENTER_CENTER,
        "♪",
        band_font,
        if volume_on { Color32::from_rgb(160, 235, 200) } else { TEXT_DIM },
    );

    // Top-corner labels
    let corner_font = FontId::proportional(10.0);
    let corner_color = if corners_on { Color32::from_rgb(190, 205, 255) } else { TEXT_DIM };
    painter.text(
        egui::pos2(left_band.right() + 8.0, rect.top() + 12.0),
        Align2::LEFT_TOP,
        tr(lang, "最小化", "Minimize"),
        corner_font.clone(),
        corner_color,
    );
    painter.text(
        egui::pos2(right_band.left() - 8.0, rect.top() + 12.0),
        Align2::RIGHT_TOP,
        tr(lang, "关闭", "Close"),
        corner_font,
        corner_color,
    );

    // Center caption
    painter.text(
        egui::pos2(rect.center().x, rect.center().y - 8.0),
        Align2::CENTER_CENTER,
        tr(lang, "触控板", "Touchpad"),
        FontId::proportional(12.0),
        TEXT_MUTED,
    );
    let mut hints: Vec<&str> = Vec::new();
    if shot_on {
        hints.push(tr(lang, "轻敲截图", "knock: screenshot"));
    }
    if record_on {
        hints.push(tr(lang, "双指轻敲录屏", "2-knuckle: record"));
    }
    let line = if hints.is_empty() {
        tr(lang, "开启右侧开关后，手势会点亮这里", "Turn on a switch to light up a zone").to_string()
    } else {
        hints.join(" · ")
    };
    painter.text(
        egui::pos2(rect.center().x, rect.center().y + 10.0),
        Align2::CENTER_CENTER,
        line,
        FontId::proportional(10.0),
        TEXT_DIM,
    );
}

/// Fixed footer: action buttons + last gesture + language switch.
fn footer(ui: &mut egui::Ui, app: &mut HonorPadApp, lang: Lang) {
    ui.horizontal_centered(|ui| {
        let btn = |text: &str, accent: bool| {
            let color = if accent { Color32::WHITE } else { TEXT_MUTED };
            let fill = if accent { ACCENT } else { Color32::from_rgb(36, 39, 52) };
            egui::Button::new(RichText::new(text).size(12.0).color(color))
                .fill(fill)
                .stroke(Stroke::new(1.0, if accent { ACCENT } else { BORDER }))
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(0.0, 28.0))
        };

        // Autostart goes first, with a hand-drawn mini switch on the right showing its state (✓ is missing from Segoe UI).
        let auto_label = tr(lang, "开机自启", "Start with Windows");
        let font = FontId::proportional(12.0);
        let text_galley = ui
            .painter()
            .layout_no_wrap(auto_label.to_string(), font, TEXT_MUTED);
        let switch_w = 26.0;
        let gap = 8.0;
        let pad_x = 10.0;
        let auto_size = Vec2::new(
            pad_x * 2.0 + text_galley.size().x + gap + switch_w,
            28.0,
        );
        let (auto_rect, auto_resp) = ui.allocate_exact_size(auto_size, Sense::click());
        let auto_hovered = auto_resp.hovered();
        let painter = ui.painter();
        painter.rect_filled(auto_rect, CornerRadius::same(8), Color32::from_rgb(36, 39, 52));
        painter.rect_stroke(
            auto_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, if auto_hovered { ACCENT_DIM } else { BORDER }),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            egui::pos2(auto_rect.left() + pad_x, auto_rect.center().y - text_galley.size().y / 2.0),
            text_galley,
            TEXT_MUTED,
        );
        let switch_rect = Rect::from_min_size(
            egui::pos2(
                auto_rect.right() - pad_x - switch_w,
                auto_rect.center().y - 7.0,
            ),
            Vec2::new(switch_w, 14.0),
        );
        let track = if app.autostart { ACCENT } else { Color32::from_rgb(52, 56, 72) };
        painter.rect_filled(switch_rect, CornerRadius::same(7), track);
        let knob_x = if app.autostart {
            switch_rect.right() - 7.0
        } else {
            switch_rect.left() + 7.0
        };
        painter.circle_filled(
            egui::pos2(knob_x, switch_rect.center().y),
            5.0,
            if app.autostart { Color32::WHITE } else { Color32::from_rgb(150, 156, 176) },
        );
        if auto_resp.clicked() {
            let next = !app.autostart;
            app.set_autostart(next);
        }

        ui.add_space(4.0);
        if ui.add(btn(tr(lang, "重新下发", "Reapply"), false)).clicked() {
            app.reapply();
        }
        ui.add_space(4.0);
        if ui.add(btn(tr(lang, "恢复默认", "Reset defaults"), false)).clicked() {
            app.settings.reset_to_defaults();
            app.settings.save();
            let _ = app.commands.send(Cmd::Reapply);
            app.toast = Some((
                tr(app.lang, "已恢复默认设置", "Defaults restored").into(),
                true,
                Instant::now(),
            ));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let target = if lang == Lang::Zh { Lang::En } else { Lang::Zh };
            let label = if lang == Lang::Zh { "English" } else { "中文" };
            if ui
                .add(btn(label, false))
                .on_hover_text(tr(lang, "切换界面语言", "Switch UI language"))
                .clicked()
            {
                app.set_language(target);
            }
            if let Some(action) = app.recent_action() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("{}: {action}", tr(lang, "最近手势", "Last gesture")))
                        .size(11.0)
                        .color(TEXT_DIM),
                );
            }
        });
    });
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}
