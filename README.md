# HonorPad

**HONOR MagicBook Art 14 触控板设置面板** —— 不装 PC 管家，直接读写触控板固件。

定位类似 G-Helper：一个轻量原生小工具，只做一件事——把「电脑管家 → 触控板设置」里那页开关搬出来，并让边缘手势在 Windows 上真正生效。

## 用它改什么

| 设置 | 固件命令 | 取值 |
|---|---|---|
| 按压灵敏度 | `0x01` | 低 / 高 |
| 震动强度 | `0x02` | 弱 / 中 / 强 |
| 文本按压动作 | `0x03` | 关 / 开 |
| 图片按压动作 | `0x04` | 关 / 开 |
| 三指拖动 | `0x05` + `0x11` | 关 / 开 |
| 类鼠标模式 | `0x06` | 关 / 开 |
| 左边沿滑动调节亮度 | `0x07` | 关 / 开 |
| 右边沿滑动调节音量 | `0x08` | 关 / 开 |
| 右边沿打开控制中心 | `0x09` | 关 / 开 |
| 顶角最小化/关闭窗口 | `0x0A` | 关 / 开 |
| 指关节轻敲截图 | `0x0B` | 关 / 开 |
| 指关节轻敲录屏 | `0x0C` | 关 / 开 |

「边缘与特殊手势」：

- **左边沿上下滑** → 屏幕亮度（优先走 HONOR ACPI-WMI `06 35 <方向>`，失败退回 `WmiSetBrightness`）
- **右边沿上下滑** → 音量（`VK_VOLUME_UP/DOWN`）
- **单指关节轻敲两下** → 全屏截图存到「图片\屏幕截图」并复制到剪贴板
- **双指关节轻敲两下** → 录屏（`Win+Alt+R`）
- **左上角 / 右上角点击** → 最小化 / 关闭窗口
- **三指左右滑动** → 切换窗口（`Alt+Tab`）

## 协议（逆向结果）

GitHub 上已有多个开源项目分别逆向出同一套协议，本工具按其中交叉验证过的部分实现：

- 设备：Goodix 压感触控板，`VID 35CC:0104`（部分批次 `27C6:0F9A`），vendor 集合 `UsagePage 0xFF00 / Usage 0x0001`
- 设置：9 字节 output report `0E CC VV 00 00 00 00 00 00`
- 手势：同一集合的 9 字节 input report `0E TT PP ...`（`03` 亮度、`04` 音量、`05` 切窗口、`06` 截图、`07` 录屏、`08` 最小化、`09` 关闭、`0A` 控制中心…）
- 固件**没有读回命令**，所以当前值由本应用保存在 `%APPDATA%\HonorPad\settings.json`，每次启动、唤醒、设备重连后自动重新下发
- 写入触控板不需要管理员权限

参考实现：

- [Wintego/Honor-PC-Helper](https://github.com/Wintego/Honor-PC-Helper)
- [hrach-gevorgyan/art14-helper](https://github.com/hrach-gevorgyan/art14-helper)
- [ZachAR3/HonorControl](https://github.com/ZachAR3/HonorControl)
- [MadhiasM/honor-magicbook-art-touchpad-gestures](https://github.com/MadhiasM/honor-magicbook-art-touchpad-gestures)
- [逆向荣耀 Art 14 的压感触摸板](https://zambar.dev/posts/hook-touchpad-of-honor/)

## 构建

需要 Rust 工具链（MSVC）与 Windows SDK（`rc.exe` 用来编译图标资源）：

```powershell
cargo build --release
# 产物：target\release\honorpad.exe（单文件，无运行时依赖）
cargo test
```

## 使用

- 双击运行，主窗口列出所有开关；关闭窗口会收进系统托盘，托盘菜单可重新打开、重新下发设置、切换开机自启或退出
- 开机自启写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
- 设置保存在 `%APPDATA%\HonorPad\settings.json`
- 未检测到触控板时开关置灰并显示提示（非 Art 14 机器也能打开界面）

## 结构

```
src/protocol.rs  固件协议：output report 编码、input 手势解析（纯函数，可单测）
src/hid.rs       Win32 HID 枚举 / 写入 / 后台读取线程
src/actions.rs   手势 → 亮度 / 音量 / 截图 / 窗口操作
src/settings.rs  JSON 持久化 + 开机自启注册表
src/events.rs    隐藏消息窗口：监听唤醒 / 设备重连
src/tray.rs      系统托盘图标与菜单
src/app.rs       egui 界面
src/icon.rs      纯代码绘制的程序图标
```
