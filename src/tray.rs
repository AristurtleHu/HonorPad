//! 系统托盘：左键打开主窗口，右键菜单提供「打开 / 重新下发 / 开机自启 / 退出」。
//!
//! tray-icon 的 Windows 实现依赖创建线程上的消息循环，所以整个托盘跑在独立线程里。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static CTX: OnceLock<eframe::egui::Context> = OnceLock::new();

const ID_OPEN: &str = "open";
const ID_REAPPLY: &str = "reapply";
const ID_AUTOSTART: &str = "autostart";
const ID_QUIT: &str = "quit";

/// 在托盘线程里创建图标并开始泵消息。重复调用无效。
pub fn spawn(ctx: eframe::egui::Context) {
    let _ = CTX.set(ctx);
    thread::spawn(|| {
        let open = MenuItem::with_id(ID_OPEN, "打开 HonorPad", true, None);
        let reapply = MenuItem::with_id(ID_REAPPLY, "重新下发全部设置", true, None);
        let autostart = CheckMenuItem::with_id(
            ID_AUTOSTART,
            "开机自启",
            true,
            crate::settings::autostart_is_enabled(),
            None,
        );
        let quit = MenuItem::with_id(ID_QUIT, "退出", true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[
            &open,
            &PredefinedMenuItem::separator(),
            &reapply,
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ]);

        let icon = Icon::from_rgba(crate::icon::render_rgba(), 64, 64).ok();
        let mut builder = TrayIconBuilder::new()
            .with_tooltip("HonorPad — 触控板设置")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false);
        if let Some(icon) = icon {
            builder = builder.with_icon(icon);
        }
        let _tray = builder.build();
        // 还要持有 tray 对象，否则图标会被移除。
        let tray = _tray;
        if tray.is_err() {
            // 没有托盘也能照常运行主窗口。
            return;
        }

        loop {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                match event.id.0.as_str() {
                    ID_OPEN => request_show(),
                    ID_REAPPLY => {
                        thread::spawn(|| {
                            let _ = crate::settings::Settings::load().apply_all();
                        });
                    }
                    ID_AUTOSTART => {
                        let now = crate::settings::autostart_is_enabled();
                        if now {
                            crate::settings::autostart_disable();
                        } else {
                            crate::settings::autostart_enable();
                        }
                        autostart.set_checked(crate::settings::autostart_is_enabled());
                    }
                    ID_QUIT => {
                        EXIT_REQUESTED.store(true, Ordering::SeqCst);
                        request_show();
                    }
                    _ => {}
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    request_show();
                }
            }
            thread::sleep(Duration::from_millis(40));
        }
    });
}

fn request_show() {
    SHOW_REQUESTED.store(true, Ordering::SeqCst);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// 主窗口取走「打开」请求。
pub fn take_show_requested() -> bool {
    SHOW_REQUESTED.swap(false, Ordering::SeqCst)
}

/// 是否请求了退出（关闭窗口时不再最小化到托盘）。
pub fn exit_requested() -> bool {
    EXIT_REQUESTED.load(Ordering::SeqCst)
}
