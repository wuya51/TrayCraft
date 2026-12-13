# TrayCraft

**Windows 11 任务栏增强设置面板** —— 用完即走，不常驻后台。

> 打开 → 调整 → 实时生效 → 关闭。进程关闭后完全退出，不占用任何系统资源。
> 纯 Rust 原生单文件 EXE，约 4 MB，毛玻璃浅色主题。

---

## 界面预览

| 托盘图标管理 | 任务栏对齐与缩放 |
|:---:|:---:|
| ![托盘图标](docs/media/gui-tray.png) | ![任务栏](docs/media/gui-taskbar.png) |

*说明页（含全部技术限制说明）：*

![说明页](docs/media/gui-about.png)

---

## 设计定位

TrayCraft **不是**后台监控程序，而是"高级设置面板"：

- **零常驻**：关闭窗口后进程完全退出，没有后台服务、没有托盘驻留、没有开机自启。
- **实时生效**：所有修改通过写注册表 + 广播系统消息 / 调用 Win32 API 立即应用。
- **小而快**：单文件 EXE（约 4 MB），启动即用，不依赖 WebView2 等重型运行时。
- **毛玻璃**：Win11 DWM 系统背板材质（Mica / Acrylic），浅色主题。

## 功能

### 一、托盘图标管理器

- 用 UI Automation 枚举 Win11 通知区（右下角）的图标，打开即列出。
- 每个图标显示名称、屏幕位置、隐藏开关；鼠标悬停/卡片内可看详情。
- 结果本地缓存，下次打开秒显（后台自动更新）。
- 点击"刷新列表"可重新扫描。

> **关于 exe 路径**：Win11 的托盘按钮在 UIA 中归属于 `explorer.exe`，拿不到图标程序的真实路径。要拿到路径必须全局 Hook `WM_COPYDATA`（注入其它进程），这与"零常驻/小体积"直接冲突，因此本工具明确标注"需 Hook"，不提供虚假的路径信息。

> **关于隐藏开关**：微软没有公开 API 控制第三方托盘图标。本工具向 `Shell_TrayWnd` 发送 `WM_COPYDATA`（未文档化协议）并在本会话内维护隐藏状态；成功率依 Windows 版本而异，关闭软件后失效（不写注册表、不常驻）。

### 二、任务栏对齐与开始按钮

- 任务栏图标 **左对齐 / 居中** 一键切换（`TaskbarAl` 注册表 + 广播刷新）。
- 图标缩放档位（仅居中模式下可调，不低于系统默认基准）。
- "重启资源管理器 · 立即应用全部设置"按钮，让更改瞬间呈现。

> **关于"开始按钮保持左对齐"**：Win11 的开始按钮是 XAML 组件，没有独立窗口句柄，无法用 `SetWindowPos` 在非驻留模式下强制左移——持续修正必须与零常驻冲突。妥协方案：安装**一次性登录计划任务**，每次登录/资源管理器重启时静默尝试一次，跑完即退出（非常驻）。UIA 属于尽力而为，不保证绝对成功。

### 三、技术限制（如实说明）

| 限制 | 原因 |
|:---|:---|
| 托盘 exe 路径无法读取 | Win11 XAML 托盘归属 explorer，需全局 Hook 才能拿，与零常驻冲突 |
| 折叠区图标不显示 | 微软：UIA 不表示未展开的 UI 对象 |
| 隐藏第三方图标不稳定 | 无公开 API，WM_COPYDATA 为未文档化协议 |
| 开始按钮无法真正左移 | XAML 组件无独立 HWND，需常驻 UIA 轮询 |
| 图标缩放可能无视觉变化 | Win11 22H2+ 微软移除了 `TaskbarSi` 缩放支持 |

## 为什么用 egui，而不是 Tauri / Slint

- **Tauri** 依赖 WebView2 运行时，内存上百 MB、体积大，与"软件要小、内存低、用完即走"冲突。
- **Slint** 需要额外运行时与授权考量。
- **egui/eframe** 是纯 Rust 原生渲染，单文件 EXE、启动快、内存小，且可直接调用 Win32/DWM API 实现毛玻璃与托盘控制。

## 使用

1. 从 [Releases](https://github.com/wuya51/TrayCraft/releases) 下载 `traycraft.exe`，双击运行（无需安装）。
2. 三个标签页："托盘图标" / "任务栏" / "说明"。
3. 改完任务栏设置后，点"重启资源管理器 · 立即应用全部设置"（任务栏会短暂消失再恢复）。
4. 关闭窗口即完全退出，不留后台。

> 需要 Windows 11。托盘图标枚举用 UI Automation；任务栏设置需要当前用户有写入注册表的权限。

## 从源码构建

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc --bin traycraft
```

EXE 输出在 `target/x86_64-pc-windows-msvc/release/traycraft.exe`。

## 自测

```powershell
cargo run --release --bin traycraft-selftest
```

验证注册表读写、进程路径、经典托盘枚举与 UIA 枚举。

## 许可证

MIT
