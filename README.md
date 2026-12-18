<p align="center">
  <img src="assets/icon.png" width="96" alt="HonorPad icon">
</p>

<h1 align="center">HonorPad</h1>

<p align="center">
  <b>Touchpad settings for the HONOR MagicBook Art 14 — no PC Manager required.</b><br>
  English · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <img alt="platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6">
  <img alt="language" src="https://img.shields.io/badge/language-Rust-orange">
  <img alt="license" src="https://img.shields.io/badge/license-MIT-green">
</p>

---

<p align="center">
  <img src="assets/screenshot-en.png" width="480" alt="HonorPad popup">
</p>

HonorPad is a tiny native tray app in the spirit of [G-Helper](https://github.com/seerge/g-helper): one job done well — it exposes the HONOR MagicBook Art 14 force-touchpad settings that normally live inside the bloated HONOR PC Manager, and makes the edge gestures actually work on Windows.

No installer, no service, no telemetry, no admin rights needed to write the touchpad. One self-contained `.exe`.

## Features

- **Tray popup, like G-Helper** — sits in the system tray and opens a compact borderless panel in the bottom-right corner above the taskbar; click the tray icon again, click elsewhere, or press the × to hide it
- **All 12 firmware switches** written straight to the touchpad (no HONOR software needed), arranged in two cards with instant-apply toggles
- **Live touchpad diagram** — enabled edges and gestures light up on a mini trackpad so you can see what's on at a glance
- **Edge & special gestures** turned into real Windows actions
- **Settings survive sleep and reconnects** — the firmware forgets them, HonorPad reapplies automatically
- **English / 简体中文**, follows the Windows display language, switchable in the UI or with `--lang`
- **Per-user JSON config**, **start with Windows** (HKCU Run), **single instance** (launching again pops up the existing tray instance)

### Firmware settings

| Setting | Command | Values |
|---|---|---|
| Press sensitivity | `0x01` | Low / High |
| Vibration strength | `0x02` | Low / Medium / High |
| Pressure action on text | `0x03` | Off / On |
| Pressure action on pictures | `0x04` | Off / On |
| Three-finger drag | `0x05` + `0x11` | Off / On |
| Mouse-like mode | `0x06` | Off / On |
| Left-edge swipe: brightness | `0x07` | Off / On |
| Right-edge swipe: volume | `0x08` | Off / On |
| Edge swipe: Control Center | `0x09` | Off / On |
| Top corners: minimize / close | `0x0A` | Off / On |
| Knuckle double-tap: screenshot | `0x0B` | Off / On |
| Knuckle double-tap: screen recording | `0x0C` | Off / On |

### Edge & special gestures

| Gesture | Windows action |
|---|---|
| Slide one finger along the **left edge** | Screen brightness (HONOR ACPI-WMI `06 35 <dir>`, falls back to `WmiSetBrightness`) |
| Slide one finger along the **right edge** | Volume up / down (`VK_VOLUME_*`) |
| Double-knock with **one knuckle** | Full-screen screenshot to `Pictures\Screenshots` + clipboard |
| Double-knock with **two knuckles** | Screen recording (`Win+Alt+R`) |
| Tap the **top-left / top-right corner** | Minimize / close the foreground window |
| **Three-finger swipe** | Switch windows (`Alt+Tab`) |
| Three-finger light touch | Search (`Win+S`) |

## Protocol

The touchpad is a Goodix force pad exposed as a vendor HID collection:

- **Device**: `VID 35CC:PID 0104` (some batches `27C6:0F9A`), Usage Page `0xFF00` / Usage `0x0001`
- **Settings**: 9-byte output report `0E CC VV 00 00 00 00 00 00` (`CC` = command, `VV` = value)
- **Gestures**: 9-byte input report on the same collection, `0E TT PP ...` (`TT` = event type, `PP` = parameter):
  `03` brightness · `04` volume · `05` switch window · `06` screenshot · `07` screen recording · `08` minimize · `09` close · `0A` Control Center · `0B` heavy press · `0C` three-finger drag · `0F` double-finger press · `10` three-finger light touch
- **No readback** — firmware never reports the current value, so HonorPad keeps the desired state in `%APPDATA%\HonorPad\settings.json` and rewrites it at startup, after resume and after the device reconnects
- Writing settings needs **no administrator rights**

This protocol was cross-checked against several open-source reverse-engineering projects:

- [Wintego/Honor-PC-Helper](https://github.com/Wintego/Honor-PC-Helper)
- [hrach-gevorgyan/art14-helper](https://github.com/hrach-gevorgyan/art14-helper)
- [ZachAR3/HonorControl](https://github.com/ZachAR3/HonorControl)
- [MadhiasM/honor-magicbook-art-touchpad-gestures](https://github.com/MadhiasM/honor-magicbook-art-touchpad-gestures)
- [Reverse-engineering the HONOR Art 14 pressure touchpad](https://zambar.dev/posts/hook-touchpad-of-honor/)

## Build

Requirements: Rust toolchain (MSVC target) and the Windows SDK (`rc.exe` is used to embed the icon resource).

```powershell
cargo build --release
# output: target\release\honorpad.exe (single file, no runtime dependencies)
cargo test
```

## Usage

- Run `honorpad.exe`. It opens the popup in the bottom-right corner of the monitor the cursor is on and stays in the **system tray**. Left-click the tray icon to toggle it; it also hides itself when it loses focus. `--tray` starts silently in the tray (used by autostart).
- The popup is a frameless, always-on-top panel with a draggable header, two setting cards, and a fixed footer: **Start with Windows** (toggle), **Reapply**, **Reset defaults**, language switch.
- Tray right-click menu: **Open HonorPad**, **Reapply all settings**, **Start with Windows**, **Quit**.
- CLI flags: `--lang en` / `--lang zh` force the UI language (otherwise it follows Windows and remembers your in-app choice).
- Settings are stored in `%APPDATA%\HonorPad\settings.json`.
- Autostart is written to `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
- On a machine without a HONOR touchpad the switches are greyed out and a hint is shown.

## Project layout

```
src/protocol.rs   Firmware protocol: output report encoding, gesture parsing (pure, unit-tested)
src/hid.rs        Win32 HID enumeration / writes / background reader thread
src/actions.rs    Gesture → brightness / volume / screenshot / window actions
src/settings.rs   JSON persistence + autostart registry
src/events.rs     Hidden message window: resume & device-arrival notifications
src/i18n.rs       English / Simplified Chinese strings
src/tray.rs       System tray icon and menu
src/window.rs     Frameless popup positioning (bottom-right of work area) & show/hide
src/app.rs        egui user interface
src/icon.rs       Procedurally drawn application icon
```

## License

[MIT](LICENSE)
