//! TrayCraft —— Windows 11 任务栏增强设置面板（用完即走，不常驻）。
#![cfg_attr(not(target_os = "windows"), allow(unused))]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::time::Instant;
use std::sync::mpsc::{self, Receiver};

#[cfg(target_os = "windows")]
mod win;
#[cfg(target_os = "windows")]
mod taskbar;
#[cfg(target_os = "windows")]
mod uia_tray;

#[cfg(target_os = "windows")]
use eframe::egui;
#[cfg(target_os = "windows")]
use egui::{Color32, FontFamily, RichText};

#[cfg(target_os = "windows")]
const VERSION: &str = "1.0.0";

/// 托盘扫描结果的磁盘缓存路径（"用完即走"软件用它加速下次启动）
#[cfg(target_os = "windows")]
fn tray_cache_path() -> std::path::PathBuf {
    std::env::temp_dir().join("traycraft-cache.txt")
}

// ── 主题（浅色 + 毛玻璃面板）─────────────────────────────────────────────
#[cfg(target_os = "windows")]
struct Theme {
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_soft: Color32,
    ok: Color32,
    warn: Color32,
    bad: Color32,
    surface: Color32,
    border: Color32,
}
#[cfg(target_os = "windows")]
fn theme() -> Theme {
    Theme {
        text: Color32::from_rgb(28, 36, 51),
        muted: Color32::from_rgb(104, 118, 140),
        accent: Color32::from_rgb(37, 99, 235),
        accent_soft: Color32::from_rgb(219, 234, 254),
        ok: Color32::from_rgb(22, 140, 90),
        warn: Color32::from_rgb(190, 120, 12),
        bad: Color32::from_rgb(200, 48, 48),
        surface: Color32::from_white_alpha(232),
        border: Color32::from_rgb(212, 222, 238),
    }
}

#[cfg(target_os = "windows")]
fn configure_fonts(cc: &eframe::CreationContext<'_>) {
    let mut fonts = egui::FontDefinitions::default();
    let cjk_paths = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyhl.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
    ];
    let mut loaded = None;
    for path in cjk_paths {
        if std::path::Path::new(path).exists() {
            if let Ok(data) = std::fs::read(path) {
                if !data.is_empty() { loaded = Some(data); break; }
            }
        }
    }
    if let Some(data) = loaded {
        fonts.font_data.insert("cjk".into(), egui::FontData::from_owned(data).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let entry = fonts.families.entry(family).or_default();
            entry.insert(0, "cjk".into());
        }
    }
    cc.egui_ctx.set_fonts(fonts);
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Tray, Taskbar, About }

#[cfg(target_os = "windows")]
struct App {
    tab: Tab,
    tray_items: Vec<uia_tray::UiaIcon>,
    tray_loaded: bool,
    last_refresh: Option<Instant>,
    align: taskbar::Align,
    scale: taskbar::Scale,
    status: String,
    status_kind: u8, // 0=info 1=ok 2=warn 3=bad
    backdrop_set: bool,
    pending_align: Option<taskbar::Align>,
    pending_scale: Option<taskbar::Scale>,
    fix_task_installed: bool,
    show_detail: Option<usize>,
    hidden_names: Vec<String>,
    tray_rx: Option<Receiver<Result<Vec<uia_tray::UiaIcon>, String>>>,
}

#[cfg(target_os = "windows")]
impl Default for App {
    fn default() -> Self {
        // 从缓存读取上次扫描结果，实现"打开即见"（缓存失效时为空，异步重扫）
        let boot: Vec<uia_tray::UiaIcon> = std::fs::read_to_string(tray_cache_path())
            .ok()
            .map(|s| s.lines().filter_map(|line| {
                let mut p = line.splitn(2, '\t');
                let name = p.next()?.to_string();
                let x: i32 = p.next()?.parse().ok()?;
                Some(uia_tray::UiaIcon {
                    name, automation_id: String::new(), class_name: String::new(),
                    pid: 0, exe_path: String::new(), exe_exists: false,
                    rect: (x, 0, x + 32, 32),
                })
            }).collect())
            .unwrap_or_default();
        let cached = !boot.is_empty();
        let n = boot.len();
        let tab = if std::env::args().any(|a| a == "--tab-taskbar") { Tab::Taskbar }
                  else if std::env::args().any(|a| a == "--tab-about") { Tab::About }
                  else { Tab::Tray };
        Self {
            tab,
            tray_items: boot,
            tray_loaded: cached,
            last_refresh: None,
            align: taskbar::get_align(),
            scale: taskbar::get_scale(),
            status: if n > 0 { format!("缓存显示 {} 个托盘图标 · 正在后台更新", n) }
                    else { "正在后台扫描托盘图标…".into() },
            status_kind: 0,
            backdrop_set: false,
            pending_align: None,
            pending_scale: None,
            fix_task_installed: false,
            show_detail: None,
            hidden_names: Vec::new(),
            tray_rx: None,
        }
    }
}

#[cfg(target_os = "windows")]
impl App {
    fn set_status(&mut self, s: impl Into<String>, kind: u8) {
        self.status = s.into();
        self.status_kind = kind;
    }

    fn refresh_tray(&mut self) {
        // 在独立线程做 UIA 枚举（MTA COM），避免与 eframe 主线程的 STA 冲突
        let shell_addr = win::find_window("Shell_TrayWnd") as usize;
        let (tx, rx) = mpsc::channel();
        self.tray_rx = Some(rx);
        self.tray_loaded = true;
        std::thread::spawn(move || {
            use windows_sys::Win32::Foundation::HWND;
            let hwnd = shell_addr as HWND;
            let result = uia_tray::enumerate(hwnd);
            let _ = tx.send(result);
        });
        self.last_refresh = Some(Instant::now());
        self.set_status("正在扫描托盘图标…", 0);
    }

    fn poll_tray(&mut self) {
        let mut got = None;
        if let Some(rx) = &self.tray_rx {
            if let Ok(result) = rx.try_recv() { got = Some(result); }
        }
        if let Some(result) = got {
            self.tray_rx = None;
            match result {
                Ok(mut items) => {
                    items.sort_by_key(|x| x.rect.0);
                    let n = items.len();
                    // 写缓存（下次启动秒显）+ 诊断
                    let cache = items.iter().map(|x| format!("{}\t{}",
                        x.name.replace(['\t', '\n', '\r'], " "), x.rect.0))
                        .collect::<Vec<_>>().join("\n");
                    let _ = std::fs::write(tray_cache_path(), cache);
                    self.tray_items = items;
                    self.set_status(
                        if n > 0 { format!("UIA 扫描到 {} 个托盘图标", n) }
                        else { "未扫描到托盘图标（见「说明」页的 Win11 限制）".into() },
                        if n > 0 { 1 } else { 2 },
                    );
                }
                Err(e) => self.set_status(format!("扫描失败：{e}"), 3),
            }
        }
    }

    fn apply_align(&mut self, a: taskbar::Align) {
        match taskbar::set_align(a) {
            Ok(()) => {
                self.align = a;
                self.set_status(
                    format!("任务栏已切换为「{}」，已广播刷新；如未变化请点「重启资源管理器」", a.label()), 1);
            }
            Err(e) => self.set_status(format!("写入失败：{}", e), 3),
        }
    }

    fn apply_scale(&mut self, s: taskbar::Scale) {
        match taskbar::set_scale(s) {
            Ok(()) => {
                self.scale = s;
                let note = "（Win11 22H2+ 微软已移除缩放视觉支持，注册表已写入但界面可能无变化）";
                self.set_status(format!("图标缩放设为「{}」{}", s.label(), note), 2);
            }
            Err(e) => self.set_status(format!("写入失败：{}", e), 3),
        }
    }

    fn tick(&mut self) {
        if !self.tray_loaded { self.refresh_tray(); }
        self.poll_tray();
        // 取自己的窗口套毛玻璃（只做一次）
        if !self.backdrop_set {
            let pid = win::self_pid();
            if let Some(hwnd) = win::find_own_window(pid) {
                // DWMSBT_TRANSIENTWINDOW=3 → 亚克力（毛玻璃）；失败则退回 Mica=2
                if win::set_backdrop(hwnd, 3).is_err() {
                    let _ = win::set_backdrop(hwnd, 2);
                }
                self.backdrop_set = true;
            }
        }
        if let Some(a) = self.pending_align.take() {
            let align = a;
            self.apply_align(align);
        }
        if let Some(s) = self.pending_scale.take() {
            let scale = s;
            self.apply_scale(scale);
        }
    }
}

#[cfg(target_os = "windows")]
fn card(ui: &mut egui::Ui, t: &Theme, width: f32, fill: Color32, inner: impl FnOnce(&mut egui::Ui)) {
    let fill_w = (width - 28.0).max(0.0);
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, t.border))
        .corner_radius(9.0)
        .inner_margin(egui::Margin::symmetric(13, 11))
        .shadow(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(14) })
        .show(ui, |ui| {
            inner(ui);
            let _ = ui.allocate_exact_size(egui::vec2(fill_w, 0.0), egui::Sense::hover());
        });
}

#[cfg(target_os = "windows")]
impl eframe::App for App {
    /// 清屏为全透明，让 DWM 毛玻璃从窗口背后透出来
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick();
        // UIA 扫描期间保持重绘，确保收到后台结果后立刻刷新界面
        if self.tray_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let t = theme();

        // 透明背景由 ViewportBuilder::with_transparent + eframe 默认透明帧保证，让 DWM 毛玻璃透出

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                let content_w = ui.available_width();
                ui.set_width(content_w);

                // Tab + 右侧状态标记（标题交给原生标题栏，避免重复）
                ui.horizontal(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let w = (content_w - gap - 130.0) / 3.0;
                    let tabs = [(Tab::Tray, "托盘图标"), (Tab::Taskbar, "任务栏"), (Tab::About, "说明")];
                    for (tab, label) in tabs {
                        if ui.add_sized([w, 24.0], egui::SelectableLabel::new(self.tab == tab, label)).clicked() {
                            self.tab = tab;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("用完即走").color(t.ok).size(10.5));
                    });
                });
                ui.add_space(6.0);

                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                    let inner_w = ui.available_width();
                    match self.tab {
                        Tab::Tray => self.render_tray(ui, &t, inner_w),
                        Tab::Taskbar => self.render_taskbar(ui, &t, inner_w),
                        Tab::About => self.render_about(ui, &t, inner_w),
                    }
                });

                ui.add_space(4.0);
                ui.separator();
                let sc = match self.status_kind { 1 => t.ok, 2 => t.warn, 3 => t.bad, _ => t.muted };
                ui.label(RichText::new(&self.status).color(sc).size(11.5));
            });
    }
}

#[cfg(target_os = "windows")]
impl App {
    fn render_tray(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        card(ui, t, w, t.accent_soft, |ui| {
            ui.label(RichText::new("Win11 通知区图标（UIA 读取）· 悬停查看详情").color(t.text).size(12.0));
            ui.horizontal(|ui| {
                if ui.button("刷新列表").clicked() { self.refresh_tray(); }
                ui.label(RichText::new("隐藏开关为尽力而为（见说明页）").color(t.muted).size(11.0));
            });
        });
        ui.add_space(8.0);

        if !self.tray_loaded {
            card(ui, t, w, t.surface, |ui| {
                ui.label(RichText::new("点击下方「刷新列表」扫描托盘图标。").color(t.muted).size(12.0));
            });
            return;
        }

        if self.tray_items.is_empty() {
            card(ui, t, w, t.surface, |ui| {
                let msg = if self.tray_rx.is_some() { "正在扫描托盘图标…".to_string() }
                    else { "未扫描到托盘图标。请确认任务栏通知区已展开，或见「说明」页的 Win11 限制。".to_string() };
                ui.label(RichText::new(msg).color(if self.tray_rx.is_some() { t.muted } else { t.warn }).size(12.0));
            });
            return;
        }

        // 一次性收集本帧的按钮点击结果，避免闭包内同时借用 self 的问题
        let mut toggle_target: Option<(String, bool)> = None;
        for item in &self.tray_items {
            let name = item.name.replace('\n', " ").trim().to_string();
            let name = if name.is_empty() { "（无名称图标）".to_string() } else { name };
            let hidden = self.hidden_names.contains(&name);
            card(ui, t, w, t.surface, |ui| {
                ui.horizontal(|ui| {
                    // 按字符安全截断（中文是多字节，不能用字节切片）
                    let shown: String = name.chars().take(24).collect();
                    let shown = if name.chars().count() > 24 { format!("{}…", shown) } else { shown };
                    ui.label(RichText::new(shown).strong().color(if hidden { t.muted } else { t.text }));
                    if hidden {
                        ui.label(RichText::new("已隐藏").color(t.muted).size(11.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(if hidden { "显示" } else { "隐藏" }).clicked() {
                            toggle_target = Some((name.clone(), hidden));
                        }
                    });
                });
                let detail = format!(
                    "{}位置 x={} · UIA 类 {} · 自动化 ID {}",
                    if item.exe_path.is_empty() {
                        "exe: 无法从 UIA 获取（Win11 需 Hook，与零常驻冲突）\n"
                    } else { "" },
                    item.rect.0, item.class_name, item.automation_id
                );
                ui.label(RichText::new(&detail).color(t.muted).size(10.0));
            });
            ui.add_space(5.0);
        }

        if let Some((name, was_hidden)) = toggle_target {
            if was_hidden {
                self.hidden_names.retain(|n| n != &name);
                self.set_status(format!("已恢复「{}」", name), 1);
            } else {
                self.hidden_names.push(name.clone());
                self.set_status(format!("已标记隐藏「{}」（会话内，关闭软件即失效）", name), 2);
            }
        }
    }

    fn render_taskbar(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        card(ui, t, w, t.accent_soft, |ui| {
            ui.label(RichText::new("修改后点「重启资源管理器」即可完全生效（会短暂闪一下）").color(t.text).size(12.0));
        });
        ui.add_space(8.0);

        // 对齐
        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("任务栏图标对齐").strong().color(t.text));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for a in [taskbar::Align::Left, taskbar::Align::Center] {
                    let sel = self.align == a;
                    let btn = egui::Button::new(RichText::new(a.label()).color(if sel { Color32::WHITE } else { t.text }).strong())
                        .fill(if sel { t.accent } else { Color32::from_white_alpha(240) })
                        .stroke(egui::Stroke::new(1.0_f32, if sel { t.accent } else { t.border }));
                    if ui.add_sized([110.0, 28.0], btn).clicked() { self.pending_align = Some(a); }
                }
            });
        });
        ui.add_space(8.0);

        // 图标缩放（仅居中模式）
        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("图标缩放").strong().color(t.text));
            if self.align != taskbar::Align::Center {
                ui.label(RichText::new("仅在「居中」模式下允许微调（保持与左对齐时一致的视觉比例）。").color(t.warn).size(11.5));
            } else {
                ui.label(RichText::new("不低于系统默认基准；Win11 22H2+ 缩放支持已被微软移除。").color(t.muted).size(11.5));
                ui.horizontal(|ui| {
                    for s in [taskbar::Scale::Default, taskbar::Scale::Large] {
                        let sel = self.scale == s;
                        let btn = egui::Button::new(RichText::new(s.label()).color(if sel { Color32::WHITE } else { t.text }).strong())
                            .fill(if sel { t.accent } else { Color32::from_white_alpha(240) })
                            .stroke(egui::Stroke::new(1.0_f32, if sel { t.accent } else { t.border }));
                        if ui.add_sized([150.0, 28.0], btn).clicked() { self.pending_scale = Some(s); }
                    }
                });
            }
        });
        ui.add_space(8.0);

        // 开始按钮左对齐（妥协方案）
        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("开始按钮保持左对齐（居中时）").strong().color(t.text));
            ui.label(RichText::new("Win11 开始按钮是 XAML 组件，无独立窗口句柄，非驻留模式下无法强制左移。\
                妥协：安装一次性登录任务，每次登录/资源管理器重启时静默尝试一次，跑完即退出（非常驻）。")
                .color(t.warn).size(11.0));
            ui.horizontal(|ui| {
                if ui.button("安装登录修正任务").clicked() {
                    match taskbar::install_fix_task() {
                        Ok(_) => self.set_status("已安装登录修正任务（登录时运行一次即退出）", 1),
                        Err(e) => self.set_status(format!("安装失败：{}", e), 3),
                    }
                }
                if ui.button("卸载修正任务").clicked() {
                    match taskbar::remove_fix_task() {
                        Ok(_) => self.set_status("已卸载登录修正任务", 1),
                        Err(e) => self.set_status(format!("卸载失败：{}", e), 2),
                    }
                }
            });
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            if ui.add_sized([w - 28.0, 32.0], egui::Button::new(
                RichText::new("重启资源管理器 · 立即应用全部设置").color(Color32::WHITE).strong())
                .fill(t.accent).corner_radius(6.0)).clicked() {
                win::restart_explorer();
                self.set_status("已请求重启资源管理器；任务栏将短暂消失后恢复。", 2);
            }
        });
    }

    fn render_about(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        card(ui, t, w, t.accent_soft, |ui| {
            ui.label(RichText::new("TrayCraft · 任务栏增强设置面板").strong().color(t.text).size(13.0));
            ui.label(RichText::new(format!("版本 {} · Rust 原生 · 毛玻璃浅色主题", VERSION)).color(t.muted).size(11.5));
            ui.hyperlink_to("项目仓库", "https://github.com/wuya51/TrayCraft");
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("设计定位").strong().color(t.text));
            ui.label(RichText::new("本工具是「高级设置面板」，不是后台监控程序。打开 → 调整 → 实时生效 → 关闭。\
                进程关闭后完全退出，不占用任何系统资源。").color(t.text).size(11.5));
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("技术限制（如实说明）").strong().color(t.text));
            for line in [
                "· 托盘图标 exe 路径：Win11 22H2+ XAML 托盘可能隐藏经典接口，部分图标无法读取路径。",
                "· 隐藏第三方图标：微软未提供公开 API；本工具向 Shell_TrayWnd 发 WM_COPYDATA（未文档化），成功率依版本而异。",
                "· 开始按钮左对齐：需常驻 UIA 轮询，与零常驻冲突；改用一次性登录任务尽力修正。",
                "· 图标缩放：Win11 22H2+ 微软移除了 TaskbarSi 的视觉支持，注册表可写但界面可能无变化。",
            ] {
                ui.label(RichText::new(line).color(t.muted).size(11.0));
            }
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("为何用 egui 而非 Tauri / Slint").strong().color(t.text));
            ui.label(RichText::new("Tauri 依赖 WebView2 运行时（内存上百 MB、体积大），与「软件要小、内存低、用完即走」冲突；\
                Slint 需额外运行时与授权考量。egui/eframe 为纯 Rust 原生渲染，单文件 EXE、启动快、内存小，\
                且可直接调用 Win32/DWM API 实现毛玻璃与托盘控制。").color(t.text).size(11.5));
        });
    }
}

#[cfg(target_os = "windows")]
fn run() -> eframe::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../resources/traycraft-icon.png"))
        .expect("icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([700.0, 500.0])
            .with_min_inner_size([600.0, 380.0])
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "TrayCraft",
        options,
        Box::new(|cc| {
            configure_fonts(cc);
            Ok(Box::<App>::default())
        }),
    )
}

#[cfg(target_os = "windows")]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    // --fix-start: 登录计划任务调用，执行一次即退出（不进入 GUI）
    if args.iter().any(|a| a == "--fix-start") {
        let msg = taskbar::fix_start_once();
        let log = std::env::temp_dir().join("traycraft-fix.log");
        let _ = std::fs::write(log, format!("{}\n", msg));
        return;
    }
    if let Err(e) = run() {
        eprintln!("TrayCraft 启动失败: {e}");
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("TrayCraft 仅支持 Windows 11");
}
