<p align="center">
  <img src="assets/icon.png" width="96" alt="HonorPad 图标">
</p>

<h1 align="center">HonorPad</h1>

<p align="center">
  <b>HONOR MagicBook Art 14 触控板设置面板 —— 不装 PC 管家。</b><br>
  <a href="README.md">English</a> · 简体中文
</p>

<p align="center">
  <img alt="platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6">
  <img alt="language" src="https://img.shields.io/badge/language-Rust-orange">
  <img alt="license" src="https://img.shields.io/badge/license-MIT-green">
</p>

---

<p align="center">
  <img src="assets/screenshot-zh.png" width="480" alt="HonorPad 弹窗">
</p>

HonorPad 是一个类似 [G-Helper](https://github.com/seerge/g-helper) 的原生小工具：只做一件事——把「HONOR 电脑管家 → 触控板设置」里那页开关搬出来，让 HONOR MagicBook Art 14 的压感触控板设置和边缘手势在 Windows 上真正生效，而不必安装臃肿的电脑管家。

无需安装、无后台服务、无遥测，写入触控板**不需要管理员权限**。单个自包含 `.exe`。

## 功能

- **G-Helper 式托盘弹窗** —— 常驻系统托盘，左键点托盘图标在右下角（任务栏上方）弹出无边框圆角面板；再点托盘图标、点别处或点 × 即收起
- **12 个固件开关**直接写入触控板（不需要任何 HONOR 软件），分两张卡片排布，点一下立即生效
- **实时触控板示意图** —— 开启的边缘/手势会在小触控板上点亮，一眼看清哪些开着
- **边缘与特殊手势**映射为真正的 Windows 动作
- **睡眠 / 重连后自动恢复** —— 固件会忘记设置，HonorPad 自动重新下发
- **English / 简体中文**，默认跟随 Windows 显示语言，可在界面里切换或用 `--lang` 指定
- **每用户 JSON 配置**、**开机自启**（HKCU Run）、**单实例**（再次启动会唤起已运行的弹窗）

### 固件设置

| 设置 | 命令 | 取值 |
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

### 边缘与特殊手势

| 手势 | Windows 动作 |
|---|---|
| 单指沿**左边沿**上下滑动 | 调节屏幕亮度（优先 HONOR ACPI-WMI `06 35 <方向>`，失败退回 `WmiSetBrightness`） |
| 单指沿**右边沿**上下滑动 | 音量加 / 减（`VK_VOLUME_*`） |
| **单指**关节轻敲两下 | 全屏截图到「图片\屏幕截图」并复制到剪贴板 |
| **双指**关节轻敲两下 | 录屏（`Win+Alt+R`） |
| 点击**左上角 / 右上角** | 最小化 / 关闭前台窗口 |
| **三指左右滑动** | 切换窗口（`Alt+Tab`） |
| 三指轻触 | 搜索（`Win+S`） |

## 协议

触控板是 Goodix 压感触控板，以 vendor HID 集合暴露：

- **设备**：`VID 35CC:PID 0104`（部分批次 `27C6:0F9A`），Usage Page `0xFF00` / Usage `0x0001`
- **设置**：9 字节 output report `0E CC VV 00 00 00 00 00 00`（`CC` = 命令，`VV` = 取值）
- **手势**：同一集合的 9 字节 input report，`0E TT PP ...`（`TT` = 事件类型，`PP` = 参数）：
  `03` 亮度 · `04` 音量 · `05` 切换窗口 · `06` 截图 · `07` 录屏 · `08` 最小化 · `09` 关闭 · `0A` 控制中心 · `0B` 重压 · `0C` 三指拖动 · `0F` 双指重压 · `10` 三指轻触
- **没有读回命令** —— 固件从不返回当前值，所以 HonorPad 把期望状态保存在 `%APPDATA%\HonorPad\settings.json`，并在启动、唤醒、设备重连后重新下发
- 写入设置**不需要管理员权限**

协议由以下开源逆向项目交叉验证：

- [Wintego/Honor-PC-Helper](https://github.com/Wintego/Honor-PC-Helper)
- [hrach-gevorgyan/art14-helper](https://github.com/hrach-gevorgyan/art14-helper)
- [ZachAR3/HonorControl](https://github.com/ZachAR3/HonorControl)
- [MadhiasM/honor-magicbook-art-touchpad-gestures](https://github.com/MadhiasM/honor-magicbook-art-touchpad-gestures)
- [逆向荣耀 Art 14 的压感触摸板](https://zambar.dev/posts/hook-touchpad-of-honor/)

## 构建

需要 Rust 工具链（MSVC 目标）与 Windows SDK（`rc.exe` 用来编译图标资源）：

```powershell
cargo build --release
# 产物：target\release\honorpad.exe（单文件，无运行时依赖）
cargo test
```

## 使用

- 运行 `honorpad.exe`。启动后直接在鼠标所在显示器的右下角弹出面板，并常驻**系统托盘**；左键点托盘图标可再次切换显示，点别处失焦或点 × 收起。`--tray` 启动时静默停在托盘（开机自启用）。
- 弹窗是无边框置顶面板：顶部可拖动标题栏，中间两张设置卡片，底部固定操作栏：**开机自启**（开关）、**重新下发**、**恢复默认**、语言切换。
- 托盘右键菜单：**打开 HonorPad**、**重新下发全部设置**、**开机自启**、**退出**。
- 命令行参数：`--lang en` / `--lang zh` 强制界面语言（否则跟随 Windows 显示语言，并记住界面里的选择）。
- 设置保存在 `%APPDATA%\HonorPad\settings.json`。
- 开机自启写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。
- 非 HONOR 触控板机器上开关置灰并显示提示。

## 目录结构

```
src/protocol.rs   固件协议：output report 编码、手势解析（纯函数，可单测）
src/hid.rs        Win32 HID 枚举 / 写入 / 后台读取线程
src/actions.rs    手势 → 亮度 / 音量 / 截图 / 窗口操作
src/settings.rs   JSON 持久化 + 开机自启注册表
src/events.rs     隐藏消息窗口：监听唤醒 / 设备重连
src/i18n.rs       English / 简体中文字符串
src/tray.rs       系统托盘图标与菜单
src/window.rs     无边框弹窗定位（工作区右下角）与显示/隐藏
src/app.rs        egui 界面
src/icon.rs       纯代码绘制的程序图标
```

## 许可

[MIT](LICENSE)
