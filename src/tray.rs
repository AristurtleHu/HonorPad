//! System tray: left-click toggles the popup; the right-click menu has Open / Reapply all / Start with Windows / Quit.
//!
//! tray-icon's Windows implementation needs a message loop on the thread that created it, so the whole tray runs on a dedicated thread.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread;
use std::time::Duration;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use crate::i18n::{tr, Lang};

/// 0 = Chinese, 1 = English. The tray thread polls it to refresh menu text (muda menu items are Rc, not Send).
static LANG_CODE: AtomicU8 = AtomicU8::new(0);
/// Set when the main UI changes autostart; the tray thread refreshes the menu check state accordingly.
static AUTOSTART_REFRESH: AtomicBool = AtomicBool::new(false);

const ID_OPEN: &str = "open";
const ID_REAPPLY: &str = "reapply";
const ID_AUTOSTART: &str = "autostart";
const ID_QUIT: &str = "quit";

fn code_of(lang: Lang) -> u8 {
    match lang {
        Lang::Zh => 0,
        Lang::En => 1,
    }
}

fn lang_of(code: u8) -> Lang {
    if code == 0 {
        Lang::Zh
    } else {
        Lang::En
    }
}

/// Updates the marker when the main window switches language; the tray thread refreshes menu text on its next iteration.
pub fn set_language(lang: Lang) {
    LANG_CODE.store(code_of(lang), Ordering::SeqCst);
}

/// Called after the main window switches autostart so the tray menu check state follows the registry.
pub fn sync_autostart() {
    AUTOSTART_REFRESH.store(true, Ordering::SeqCst);
}

/// Creates the tray icon on the tray thread and starts pumping messages. Repeated calls are no-ops.
pub fn spawn(lang: Lang) {
    LANG_CODE.store(code_of(lang), Ordering::SeqCst);
    thread::spawn(move || {
        let open = MenuItem::with_id(ID_OPEN, tr(lang, "打开 HonorPad", "Open HonorPad"), true, None);
        let reapply = MenuItem::with_id(ID_REAPPLY, tr(lang, "重新下发全部设置", "Reapply all settings"), true, None);
        let autostart = CheckMenuItem::with_id(
            ID_AUTOSTART,
            tr(lang, "开机自启", "Start with Windows"),
            true,
            crate::settings::autostart_is_enabled(),
            None,
        );
        let quit = MenuItem::with_id(ID_QUIT, tr(lang, "退出", "Quit"), true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[
            &open,
            &PredefinedMenuItem::separator(),
            &reapply,
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ]);

        let icon = Icon::from_rgba(crate::icon::render_rgba(64), 64, 64).ok();
        let mut builder = TrayIconBuilder::new()
            .with_tooltip(match lang {
                Lang::Zh => "HonorPad — 触控板设置",
                Lang::En => "HonorPad — Touchpad settings",
            })
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false);
        if let Some(icon) = icon {
            builder = builder.with_icon(icon);
        }
        // Must keep the tray object alive, otherwise the icon is removed.
        let Ok(tray) = builder.build() else {
            // The main window still works without a tray.
            return;
        };
        let mut shown_code = code_of(lang);

        loop {
            // Tray window messages (clicks / context menu) are only received when pumped on this thread.
            unsafe {
                let mut msg: windows_sys::Win32::UI::WindowsAndMessaging::MSG = std::mem::zeroed();
                while windows_sys::Win32::UI::WindowsAndMessaging::PeekMessageW(
                    &mut msg,
                    std::ptr::null_mut(),
                    0,
                    0,
                    windows_sys::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                ) != 0
                {
                    windows_sys::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                    windows_sys::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
                }
            }
            let wanted = LANG_CODE.load(Ordering::SeqCst);
            if wanted != shown_code {
                shown_code = wanted;
                let l = lang_of(wanted);
                open.set_text(tr(l, "打开 HonorPad", "Open HonorPad"));
                reapply.set_text(tr(l, "重新下发全部设置", "Reapply all settings"));
                autostart.set_text(tr(l, "开机自启", "Start with Windows"));
                quit.set_text(tr(l, "退出", "Quit"));
                let _ = tray.set_tooltip(Some(match l {
                    Lang::Zh => "HonorPad — 触控板设置",
                    Lang::En => "HonorPad — Touchpad settings",
                }));
            }
            if AUTOSTART_REFRESH.swap(false, Ordering::SeqCst) {
                autostart.set_checked(crate::settings::autostart_is_enabled());
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                match event.id.0.as_str() {
                    ID_OPEN => crate::window::show_popup(),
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
                        // Make eframe exit its event loop.
                        crate::window::quit();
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
                    crate::window::toggle_popup();
                }
            }
            thread::sleep(Duration::from_millis(16));
        }
    });
}
