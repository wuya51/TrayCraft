//! TrayCraft —— Windows 11 任务栏增强设置面板（用完即走，不常驻）。
#![cfg_attr(not(target_os = "windows"), allow(unused))]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
use std::collections::HashMap;
#[cfg(target_os = "windows")]
use std::sync::mpsc::{self, Receiver};

#[cfg(target_os = "windows")]
mod notify_icons;
#[cfg(target_os = "windows")]
mod taskbar;
#[cfg(target_os = "windows")]
mod verinfo;
#[cfg(target_os = "windows")]
mod win;

#[cfg(target_os = "windows")]
use eframe::egui;
#[cfg(target_os = "windows")]
use egui::{Color32, FontFamily, RichText};

#[cfg(target_os = "windows")]
const VERSION: &str = "1.1.0";

// ── 主题（浅色 + 毛玻璃面板）─────────────────────────────────────────────
#[cfg(target_os = "windows")]
struct Theme {
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_soft: Color32,
    ok: Color32,
    ok_soft: Color32,
    warn: Color32,
    warn_soft: Color32,
    bad: Color32,
    surface: Color32,
    sunken: Color32,
    border: Color32,
    line: Color32,
}

#[cfg(target_os = "windows")]
fn theme() -> Theme {
    Theme {
        text: Color32::from_rgb(26, 34, 51),
        muted: Color32::from_rgb(108, 122, 145),
        accent: Color32::from_rgb(37, 99, 235),
        accent_soft: Color32::from_rgb(226, 238, 255),
        ok: Color32::from_rgb(18, 128, 84),
        ok_soft: Color32::from_rgb(222, 246, 235),
        warn: Color32::from_rgb(173, 107, 8),
        warn_soft: Color32::from_rgb(253, 242, 220),
        bad: Color32::from_rgb(196, 46, 46),
        surface: Color32::from_white_alpha(234),
        sunken: Color32::from_rgb(246, 248, 252),
        border: Color32::from_rgb(214, 223, 238),
        line: Color32::from_black_alpha(18),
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
                if !data.is_empty() {
                    loaded = Some(data);
                    break;
                }
            }
        }
    }
    if let Some(data) = loaded {
        fonts
            .font_data
            .insert("cjk".into(), egui::FontData::from_owned(data).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let entry = fonts.families.entry(family).or_default();
            entry.insert(0, "cjk".into());
        }
    }
    cc.egui_ctx.set_fonts(fonts);
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    /// 托盘图标 + 任务栏对齐合并为一页（功能少，分页反而显得空）
    Main,
    About,
}

/// 登记表里的一条记录（= Windows 记住的一个托盘图标）
#[cfg(target_os = "windows")]
struct Entry {
    key: String,
    exe: String,
    /// 显示名：exe 的文件描述 → 登记时的提示文字 → 文件名
    display: String,
    promoted: Option<u32>,
    img: Option<(usize, usize, Vec<u8>)>,
    tex: Option<egui::TextureHandle>,
    /// explorer 自己托管的系统图标
    system: bool,
    exists: bool,
}

#[cfg(target_os = "windows")]
impl Entry {
    fn shown(&self) -> bool {
        self.promoted == Some(1)
    }
}

/// 按 exe 归并后的一个"程序"（同一程序换过安装路径会留下多条）
#[cfg(target_os = "windows")]
struct Group {
    exe: String,
    name: String,
    idx: Vec<usize>,
    system: bool,
    running: bool,
    /// 有一条登记正处于"显示在任务栏"状态
    shown: bool,
}

#[cfg(target_os = "windows")]
struct Scan {
    entries: Vec<Entry>,
    groups: Vec<Group>,
}

#[cfg(target_os = "windows")]
#[derive(Clone)]
enum Act {
    SetGroup { g: usize, show: bool },
    DeleteEntry(usize),
    /// 把一个程序从列表里彻底移除（删掉它所有登记子键，不动程序文件）
    DeleteGroup(usize),
    Cleanup(usize),
    Expand(usize),
    /// 在指定位置弹出该程序的右键菜单
    OpenMenu { g: usize, pos: egui::Pos2 },
}

#[cfg(target_os = "windows")]
struct App {
    tab: Tab,
    entries: Vec<Entry>,
    groups: Vec<Group>,
    query: String,
    expanded: Vec<usize>,
    scanning: bool,
    scan_rx: Option<Receiver<Result<Scan, String>>>,
    align: taskbar::Align,
    status: String,
    status_kind: u8, // 0=info 1=ok 2=warn 3=bad
    backdrop_set: bool,
    pending_align: Option<taskbar::Align>,
    first_frame: bool,
    first_scroll: bool,
    /// 指针刚离开菜单的时刻（给一点点宽限，避免手抖立刻消失）
    menu_away: Option<f64>,
    /// 当前打开的菜单（程序索引 + 弹出位置）
    menu: Option<(usize, egui::Pos2)>,
    /// 菜单弹出时刻：刚弹出的一小会儿不因为指针在框外就关掉
    menu_opened_at: f64,
}

#[cfg(target_os = "windows")]
impl Default for App {
    fn default() -> Self {
        let tab = if std::env::args().any(|a| a == "--tab-about") {
            Tab::About
        } else {
            Tab::Main
        };
        Self {
            tab,
            entries: Vec::new(),
            groups: Vec::new(),
            query: String::new(),
            expanded: Vec::new(),
            scanning: false,
            scan_rx: None,
            align: taskbar::get_align(),
            status: "正在读取托盘图标登记表…".into(),
            status_kind: 0,
            backdrop_set: false,
            pending_align: None,
            first_frame: true,
            first_scroll: true,
            menu_away: None,
            menu: None,
            menu_opened_at: 0.0,
        }
    }
}

#[cfg(target_os = "windows")]
impl App {
    fn set_status(&mut self, s: impl Into<String>, kind: u8) {
        self.status = s.into();
        self.status_kind = kind;
    }

    fn refresh(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (tx, rx) = mpsc::channel();
        self.scan_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(scan_job());
        });
        self.set_status("正在读取托盘图标登记表…", 0);
    }

    fn poll_scan(&mut self) {
        let mut got = None;
        if let Some(rx) = &self.scan_rx {
            if let Ok(v) = rx.try_recv() {
                got = Some(v);
            }
        }
        let Some(result) = got else { return };
        self.scan_rx = None;
        self.scanning = false;
        match result {
            Ok(scan) => {
                let apps = scan.groups.iter().filter(|g| !g.system).count();
                let sys = scan.groups.len() - apps;
                let hidden = scan.groups.iter().filter(|g| !g.system && !g.shown).count();
                self.status = if apps == 0 && sys == 0 {
                    "登记表是空的：本机还没有任何程序在通知区出现过图标".to_string()
                } else {
                    format!(
                        "{apps} 个程序 · 其中 {hidden} 个已隐藏 · 系统图标 {sys} 个 · 共 {} 条登记",
                        scan.entries.len()
                    )
                };
                self.status_kind = if apps == 0 && sys == 0 { 2 } else { 1 };
                self.entries = scan.entries;
                self.groups = scan.groups;
            }
            Err(e) => {
                self.set_status(format!("读取失败：{e}"), 3);
            }
        }
    }

    /// 显示 / 隐藏整个程序（写组内所有登记的 IsPromoted，与系统设置同一个开关）
    fn set_group(&mut self, g: usize, show: bool) {
        let Some(group) = self.groups.get(g) else { return };
        let name = group.name.clone();
        let idx = group.idx.clone();
        let value = if show { 1 } else { 0 };
        let mut failed = None;
        for &i in &idx {
            let key = self.entries[i].key.clone();
            match notify_icons::set_promoted(&key, value) {
                Ok(()) => self.entries[i].promoted = Some(value),
                Err(e) => failed = Some((self.entries[i].display.clone(), e)),
            }
        }
        if failed.is_none() {
            if let Some(g) = self.groups.get_mut(g) {
                g.shown = show;
            }
        }
        match failed {
            None => self.set_status(
                if show {
                    format!("已把「{name}」固定到任务栏")
                } else {
                    format!("已隐藏「{name}」：图标进入任务栏的「显示隐藏的图标」面板（点 ^ 可见，随时可点「显示」还原）")
                },
                1,
            ),
            Some((who, e)) => self.set_status(format!("切换「{who}」失败：{e}"), 3),
        }
    }

    fn delete_entry(&mut self, i: usize) {
        let Some(e) = self.entries.get(i) else { return };
        let key = e.key.clone();
        let name = e.display.clone();
        match notify_icons::delete_entry(&key) {
            Ok(()) => {
                self.set_status(format!("已删除「{name}」的一条登记"), 1);
                self.expanded.clear();
                self.refresh();
            }
            Err(err) => self.set_status(format!("删除失败：{err}"), 3),
        }
    }

    /// 从列表移除一个程序：删掉它的全部登记子键（不删程序文件）。
    /// 程序下次再往通知区放图标时，Windows 会重新建一条登记，于是它可能又回来。
    fn delete_group(&mut self, g: usize) {
        let Some(group) = self.groups.get(g) else { return };
        let name = group.name.clone();
        let running = group.running;
        let idx = group.idx.clone();
        let mut removed = 0;
        let mut last_err = None;
        for &i in &idx {
            match notify_icons::delete_entry(&self.entries[i].key) {
                Ok(()) => removed += 1,
                Err(e) => last_err = Some(e),
            }
        }
        self.expanded.clear();
        if removed == 0 {
            self.set_status(
                format!(
                    "移除「{name}」失败：{}",
                    last_err.unwrap_or_else(|| "登记项删不掉".into())
                ),
                3,
            );
            return;
        }
        self.set_status(
            if running {
                format!(
                    "已从列表移除「{name}」（删除 {removed} 条登记，未动程序文件）。它正在运行，若再次往通知区放图标会重新登记；想让它一直待在「显示隐藏的图标」里，用「隐藏」。"
                )
            } else {
                format!(
                    "已从列表移除「{name}」（删除 {removed} 条登记，未动程序文件）。下次该程序显示托盘图标时会重新登记。"
                )
            },
            1,
        );
        self.refresh();
    }

    /// 清理一个程序多余的登记，只留一条（优先留正在任务栏上的那条）
    fn cleanup(&mut self, g: usize) {
        let Some(group) = self.groups.get(g) else { return };
        let name = group.name.clone();
        let idx = group.idx.clone();
        if idx.len() < 2 {
            return;
        }
        let keep = idx
            .iter()
            .copied()
            .find(|&i| self.entries[i].shown())
            .unwrap_or(idx[0]);
        let mut removed = 0;
        for &i in &idx {
            if i == keep {
                continue;
            }
            if notify_icons::delete_entry(&self.entries[i].key).is_ok() {
                removed += 1;
            }
        }
        self.set_status(format!("「{name}」清理了 {removed} 条多余登记"), 1);
        self.expanded.clear();
        self.refresh();
    }

    fn apply_align(&mut self, a: taskbar::Align) {
        match taskbar::set_align(a) {
            Ok(()) => {
                self.align = a;
                self.set_status(
                    format!("任务栏已切换为「{}」，立即生效（不需要重启资源管理器）", a.label()),
                    1,
                );
            }
            Err(e) => self.set_status(format!("写入失败：{e}"), 3),
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        if self.first_frame {
            self.first_frame = false;
            self.refresh();
        }
        self.poll_scan();
        if self.scanning {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        // 图标纹理懒创建
        for (i, e) in self.entries.iter_mut().enumerate() {
            if e.tex.is_none() {
                if let Some((w, h, px)) = &e.img {
                    let img = egui::ColorImage::from_rgba_unmultiplied([*w, *h], px);
                    e.tex = Some(ctx.load_texture(
                        format!("tray-{i}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }
        if !self.backdrop_set {
            let pid = win::self_pid();
            if let Some(hwnd) = win::find_own_window(pid) {
                if win::set_backdrop(hwnd, 3).is_err() {
                    let _ = win::set_backdrop(hwnd, 2);
                }
                self.backdrop_set = true;
            }
        }
        if let Some(a) = self.pending_align.take() {
            self.apply_align(a);
        }
    }

    /// 自绘右键菜单：指针移出即关（系统菜单那种"移开还赖着"的手感太差），
    /// 同时把每一项做成看得出来的按钮。
    fn show_menu(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some((gi, pos)) = self.menu else { return };
        let Some(g) = self.groups.get(gi) else {
            self.menu = None;
            return;
        };
        let name = g.name.clone();
        let exe = g.exe.clone();
        let system = g.system;
        let running = g.running;
        let shown = g.shown;
        let multi = g.idx.len() > 1;
        let open = self.expanded.contains(&gi);
        let tex = g
            .idx
            .first()
            .and_then(|&i| self.entries.get(i))
            .and_then(|e| e.tex.clone());

        let mut pick: Option<Act> = None;
        let area = egui::Area::new(egui::Id::new("traycraft-context-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_white_alpha(252))
                    .stroke(egui::Stroke::new(1.0_f32, t.border))
                    .corner_radius(10.0)
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 20,
                        spread: 0,
                        color: Color32::from_black_alpha(40),
                    })
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(262.0);
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 6.0);

                        // 抬头：图标 + 程序名 + 路径
                        ui.horizontal(|ui| {
                            icon_box(ui, t, tex.as_ref(), &name, !shown, 30.0);
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(short_text(&name, 16))
                                            .strong()
                                            .size(12.0)
                                            .color(t.text),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(short_path(&exe, 30))
                                            .size(9.0)
                                            .color(t.muted),
                                    )
                                    .truncate(),
                                );
                            });
                        });

                        let item_w = ui.available_width().max(210.0);
                        menu_sep(ui, t, item_w);

                        if system {
                            menu_note(
                                ui,
                                t,
                                "Windows 自己托管的系统图标，没有独立开关，也不能从这里移除。",
                            );
                            return;
                        }

                        if menu_item(
                            ui,
                            t,
                            item_w,
                            if shown {
                                "隐藏：移到「显示隐藏的图标」面板"
                            } else {
                                "显示：固定回任务栏"
                            },
                            false,
                        ) {
                            pick = Some(Act::SetGroup { g: gi, show: !shown });
                        }
                        if multi
                            && menu_item(
                                ui,
                                t,
                                item_w,
                                if open { "收起登记明细" } else { "查看登记明细" },
                                false,
                            )
                        {
                            pick = Some(Act::Expand(gi));
                        }

                        menu_sep(ui, t, item_w);
                        if menu_item(ui, t, item_w, "从列表移除（只删登记，不删程序）", true) {
                            pick = Some(Act::DeleteGroup(gi));
                        }
                        menu_note(
                            ui,
                            t,
                            if running {
                                "程序正在运行：移除后它再往通知区放图标，会重新登记。"
                            } else {
                                "程序下次显示托盘图标时会重新登记。"
                            },
                        );
                    });
            });

        let rect = area.response.rect;
        let now = ctx.input(|i| i.time);
        let pointer = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
        let inside = pointer.is_some_and(|p| rect.expand(6.0).contains(p));
        let moved_away = !inside && now - self.menu_opened_at > 0.35;
        if inside || !moved_away {
            self.menu_away = None;
        } else if self.menu_away.is_none() {
            self.menu_away = Some(now);
        }

        let away_long = self
            .menu_away
            .is_some_and(|since| now - since >= 0.16);
        let clicked_outside = !inside && ctx.input(|i| i.pointer.any_pressed());
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        if pick.is_some() || esc || clicked_outside || away_long {
            self.menu = None;
            self.menu_away = None;
        } else {
            // 菜单开着就持续重绘：指针移出后必须还有帧进来，判定才可能执行
            ctx.request_repaint();
        }

        if let Some(a) = pick {
            match a {
                Act::SetGroup { g, show } => self.set_group(g, show),
                Act::DeleteGroup(g) => self.delete_group(g),
                Act::Expand(gi) => {
                    if let Some(p) = self.expanded.iter().position(|&x| x == gi) {
                        self.expanded.remove(p);
                    } else {
                        self.expanded.push(gi);
                    }
                }
                _ => {}
            }
        }
    }
}

/// 读登记表 + 补程序名 + 判断是否在运行，然后按 exe 归并
#[cfg(target_os = "windows")]
fn scan_job() -> Result<Scan, String> {
    let raw = notify_icons::raw_list();
    if raw.is_empty() {
        return Ok(Scan {
            entries: Vec::new(),
            groups: Vec::new(),
        });
    }

    let running = win::running_exe_paths();
    let mut desc_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut entries: Vec<Entry> = Vec::with_capacity(raw.len());

    for r in raw {
        let lower = r.exe.to_ascii_lowercase();
        let desc = desc_cache
            .entry(lower.clone())
            .or_insert_with(|| verinfo::description(&r.exe));
        let file_name = r.file_name();
        let display = desc
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let t = r.tooltip.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            })
            .unwrap_or(file_name);

        entries.push(Entry {
            key: r.key,
            exe: r.exe,
            display,
            promoted: r.promoted,
            img: r.snapshot.map(|s| (s.w, s.h, s.rgba)),
            tex: None,
            system: is_system_exe(&lower),
            exists: r.exe_exists,
        });
    }

    // 按 exe 归并：同一程序的多条登记合成一组，界面上只出现一次
    let mut order: Vec<String> = Vec::new();
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        let key = e.exe.to_ascii_lowercase();
        if !buckets.contains_key(&key) {
            order.push(key.clone());
        }
        buckets.entry(key).or_default().push(i);
    }

    let mut groups: Vec<Group> = Vec::with_capacity(order.len());
    for key in order {
        let idx = buckets.remove(&key).unwrap_or_default();
        if idx.is_empty() {
            continue;
        }
        let first = &entries[idx[0]];
        // 名字优先取"能读出版本信息或提示"的那条
        let name = idx
            .iter()
            .map(|&i| entries[i].display.clone())
            .find(|d| !d.trim().is_empty())
            .unwrap_or_else(|| first.display.clone());
        let running_now = running.iter().any(|p| p.eq_ignore_ascii_case(&key));
        let shown_now = idx.iter().any(|&i| entries[i].shown());
        groups.push(Group {
            exe: first.exe.clone(),
            name,
            idx,
            system: first.system,
            running: running_now,
            shown: shown_now,
        });
    }

    // 同名但装在不同位置（例如 D:\TG\Telegram1 .. 8）：补一个能区分的后缀，否则界面上分不清
    let mut name_count: HashMap<String, usize> = HashMap::new();
    for g in &groups {
        *name_count.entry(g.name.to_lowercase()).or_default() += 1;
    }
    for g in &mut groups {
        if name_count.get(&g.name.to_lowercase()).copied().unwrap_or(0) > 1 {
            let dir = std::path::Path::new(&g.exe)
                .parent()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            // 父目录名和程序名一样时（D:\Program Files\Clash Verge\），退回用 exe 文件名区分
            let tag = if dir.is_empty() || dir.eq_ignore_ascii_case(&g.name) {
                std::path::Path::new(&g.exe)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                dir
            };
            g.name = format!("{}（{}）", g.name, tag);
        }
    }

    // 排序：正在任务栏上显示的排最上面 → 其次正在运行的 → 最后按名称
    groups.sort_by(|a, b| {
        b.shown
            .cmp(&a.shown)
            .then(b.running.cmp(&a.running))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(Scan { entries, groups })
}

#[cfg(target_os = "windows")]
fn is_system_exe(lower: &str) -> bool {
    lower.ends_with("\\explorer.exe") || lower.ends_with("\\shellexperiencehost.exe")
}

// ── 通用小部件 ─────────────────────────────────────────────────────────

#[cfg(target_os = "windows")]
fn card(ui: &mut egui::Ui, t: &Theme, width: f32, fill: Color32, inner: impl FnOnce(&mut egui::Ui)) {
    let fill_w = (width - 28.0).max(0.0);
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, t.border))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(14, 11))
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(14),
        })
        .show(ui, |ui| {
            inner(ui);
            let _ = ui.allocate_exact_size(egui::vec2(fill_w, 0.0), egui::Sense::hover());
        });
}

/// 小圆角标签
#[cfg(target_os = "windows")]
fn badge(ui: &mut egui::Ui, text: &str, fill: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.0).color(fg));
        });
}

/// 药丸按钮（主按钮 = 蓝底白字，次按钮 = 白底描边）
#[cfg(target_os = "windows")]
fn pill(ui: &mut egui::Ui, t: &Theme, label: &str, primary: bool, enabled: bool) -> egui::Response {
    let (fill, fg, stroke) = if !enabled {
        (Color32::from_white_alpha(200), t.muted, t.border)
    } else if primary {
        (t.accent, Color32::WHITE, t.accent)
    } else {
        (Color32::from_white_alpha(245), t.text, t.border)
    };
    let btn = egui::Button::new(RichText::new(label).size(11.5).color(fg))
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, stroke))
        .corner_radius(6.0)
        .min_size(egui::vec2(54.0, 24.0));
    ui.add_enabled(enabled, btn)
}

/// 图标方块：有快照就画快照，没有就用首字占位
#[cfg(target_os = "windows")]
fn icon_box(
    ui: &mut egui::Ui,
    t: &Theme,
    tex: Option<&egui::TextureHandle>,
    name: &str,
    dim: bool,
    size: f32,
) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 7.0, t.sunken);
    if let Some(tex) = tex {
        let pad = (size * 0.09).round();
        let inner = rect.shrink(pad);
        let tint = if dim {
            Color32::from_white_alpha(140)
        } else {
            Color32::WHITE
        };
        p.image(
            tex.id(),
            inner,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
    } else {
        let letter: String = name.chars().take(1).collect();
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            letter,
            egui::FontId::proportional(size * 0.42),
            t.accent,
        );
    }
    p.rect_stroke(
        rect,
        7.0,
        egui::Stroke::new(1.0_f32, t.line),
        egui::StrokeKind::Inside,
    );
    rect
}

#[cfg(target_os = "windows")]
fn divider(ui: &mut egui::Ui, t: &Theme) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 1.0), egui::Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.0_f32, t.line));
}

/// 长路径中段省略，保留盘符与文件名
#[cfg(target_os = "windows")]
fn short_path(path: &str, max: usize) -> String {
    let n = path.chars().count();
    if n <= max {
        return path.to_string();
    }
    let head: String = path.chars().take(14).collect();
    let tail: String = path
        .chars()
        .skip(n.saturating_sub(max.saturating_sub(15)))
        .collect();
    format!("{head}…{tail}")
}

#[cfg(target_os = "windows")]
impl eframe::App for App {
    /// 清屏为全透明，让 DWM 毛玻璃从窗口背后透出来
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        let t = theme();

        // 状态栏钉在底部：放进中央面板会被长列表挤出窗口
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(15, 3)),
            )
            .show(ctx, |ui| {
                ui.separator();
                let sc = match self.status_kind {
                    1 => t.ok,
                    2 => t.warn,
                    3 => t.bad,
                    _ => t.muted,
                };
                ui.add(
                    egui::Label::new(RichText::new(&self.status).color(sc).size(11.5)).truncate(),
                );
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(2.0);
                    // 只有两页，标签用固定宽度靠左排，不再拉伸铺满（铺满会显得空旷）
                    let tabs = [(Tab::Main, "托盘图标 · 任务栏", 140.0), (Tab::About, "说明", 78.0)];
                    for (tab, label, w) in tabs {
                        if ui
                            .add_sized([w, 26.0], egui::SelectableLabel::new(self.tab == tab, label))
                            .clicked()
                            && self.tab != tab
                        {
                            self.tab = tab;
                            self.first_scroll = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new("用完即走").color(t.ok).size(10.5));
                    });
                });
                ui.add_space(8.0);

                // 顶部（对齐条 + 概览 + 搜索）固定不滚动，只有列表滚动：
                // 否则一旦列表被滚过，用户会以为界面缺了顶部内容
                let inner_w = (ui.available_width() - 12.0).max(320.0);
                ui.set_max_width(inner_w);

                match self.tab {
                    Tab::Main => {
                        self.render_main_header(ui, &t, inner_w);
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let lw = (ui.available_width() - 12.0).max(320.0);
                                ui.set_max_width(lw);
                                self.render_main_list(ui, &t, lw);
                            });
                    }
                    Tab::About => {
                        let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
                        if self.first_scroll {
                            sa = sa.vertical_scroll_offset(0.0);
                        }
                        sa.show(ui, |ui| self.render_about(ui, &t, inner_w));
                        self.first_scroll = false;
                    }
                }
            });

        // 右键菜单画在所有内容之上
        self.show_menu(ctx, &t);
    }
}

/// 渲染用的只读快照：避免在遍历 groups 时和 entries 抢借用
#[cfg(target_os = "windows")]
struct ViewGroup {
    gi: usize,
    exe: String,
    name: String,
    system: bool,
    running: bool,
    shown: bool,
    /// (entry 索引, 路径, 是否在任务栏, 文件是否存在)
    items: Vec<(usize, String, bool, bool)>,
    tex: Option<egui::TextureHandle>,
}

#[cfg(target_os = "windows")]
impl App {
    fn render_main_header(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        let apps = self.groups.iter().filter(|g| !g.system).count();

        // ── 任务栏对齐：一行紧凑设置条（不再单开一页，避免页面空旷）──
        self.align_bar(ui, t, w);
        ui.add_space(8.0);

        // ── 概览 + 搜索 ──
        let mut do_refresh = false;
        card(ui, t, w, t.accent_soft, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("系统托盘图标").strong().color(t.text).size(13.5));
                badge(
                    ui,
                    &format!("{apps} 个程序"),
                    Color32::from_white_alpha(215),
                    t.accent,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if self.scanning { "读取中…" } else { "刷新" };
                    if pill(ui, t, label, false, !self.scanning).clicked() {
                        do_refresh = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "数据来自 Windows 自己的托盘图标登记表，与「设置 → 个性化 → 任务栏」同源，所以这里的开关就是系统那个开关。",
                )
                .color(t.muted)
                .size(10.5),
            );
            ui.add_space(8.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("搜索程序名或路径")
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(9, 6)),
            );
        });
        if do_refresh {
            self.refresh();
        }
    }

    fn render_main_list(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        if self.entries.is_empty() {
            card(ui, t, w, t.surface, |ui| {
                ui.label(
                    RichText::new(if self.scanning {
                        "正在读取…"
                    } else {
                        "没有读到任何托盘图标登记。先让程序在通知区出现过一次，再回来「刷新」。"
                    })
                    .color(t.muted)
                    .size(12.0),
                );
            });
            return;
        }

        let q = self.query.trim().to_lowercase();
        let views: Vec<ViewGroup> = self
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                q.is_empty()
                    || g.name.to_lowercase().contains(&q)
                    || g.exe.to_lowercase().contains(&q)
            })
            .map(|(gi, g)| ViewGroup {
                gi,
                exe: g.exe.clone(),
                name: g.name.clone(),
                system: g.system,
                running: g.running,
                shown: g.shown,
                items: g
                    .idx
                    .iter()
                    .map(|&i| {
                        (
                            i,
                            self.entries[i].exe.clone(),
                            self.entries[i].shown(),
                            self.entries[i].exists,
                        )
                    })
                    .collect(),
                tex: self.entries[g.idx[0]].tex.clone(),
            })
            .collect();

        if views.is_empty() {
            card(ui, t, w, t.surface, |ui| {
                ui.label(
                    RichText::new(format!("没有匹配「{}」的程序", self.query))
                        .color(t.muted)
                        .size(12.0),
                );
            });
            return;
        }

        let mut acts: Vec<Act> = Vec::new();
        let app_views: Vec<&ViewGroup> = views.iter().filter(|v| !v.system).collect();
        let sys_views: Vec<&ViewGroup> = views.iter().filter(|v| v.system).collect();

        // ── 程序托盘图标 ──
        if !app_views.is_empty() {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("程序图标").strong().color(t.text).size(12.5));
                        badge(ui, &format!("{}", app_views.len()), t.accent_soft, t.accent);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new("隐藏 = 收进「显示隐藏的图标」面板，与系统设置同一开关")
                                        .color(t.muted)
                                        .size(10.0),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
            ui.add_space(4.0);
            list_frame(ui, t, t.surface, |ui| {
                for (n, v) in app_views.iter().enumerate() {
                    if n > 0 {
                        divider(ui, t);
                    }
                    group_row(ui, t, v, w, &self.expanded, &mut acts);
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("右键任意一行可「从列表移除」（只删系统登记，不删程序）。")
                    .color(t.muted)
                    .size(10.0),
            );
            ui.add_space(8.0);
        }

        // ── Windows 托管的系统图标 ──
        if !sys_views.is_empty() {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Windows 托管的系统图标")
                                .strong()
                                .color(t.text)
                                .size(12.5),
                        );
                        badge(
                            ui,
                            &format!("{}", sys_views.len()),
                            Color32::from_white_alpha(200),
                            t.muted,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pill(ui, t, "系统任务栏设置", false, true)
                                .on_hover_text("音量 / 网络 / 时钟 / 通知 都归 Windows 自己管，只有系统设置里那一个开关")
                                .clicked()
                            {
                                win::open_taskbar_settings();
                            }
                        });
                    });
                });
            ui.add_space(4.0);
            list_frame(ui, t, Color32::from_white_alpha(150), |ui| {
                for (n, v) in sys_views.iter().enumerate() {
                    if n > 0 {
                        divider(ui, t);
                    }
                    group_row(ui, t, v, w, &self.expanded, &mut acts);
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("这些是资源管理器自己画的（触摸键盘、笔菜单、输入指示器等），没有独立开关，改不了。")
                    .color(t.muted)
                    .size(10.0),
            );
        }

        for act in acts {
            match act {
                Act::SetGroup { g, show } => self.set_group(g, show),
                Act::DeleteEntry(i) => self.delete_entry(i),
                Act::DeleteGroup(g) => self.delete_group(g),
                Act::Cleanup(g) => self.cleanup(g),
                Act::Expand(gi) => {
                    if let Some(pos) = self.expanded.iter().position(|&x| x == gi) {
                        self.expanded.remove(pos);
                    } else {
                        self.expanded.push(gi);
                    }
                }
                Act::OpenMenu { g, pos } => {
                    self.menu = Some((g, pos));
                    self.menu_away = None;
                    self.menu_opened_at = ui.ctx().input(|i| i.time);
                }
            }
        }
    }

    /// 任务栏图标对齐：一行紧凑设置条（左边示意图，右边两个状态按钮）
    fn align_bar(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        let mut pick: Option<taskbar::Align> = None;
        card(ui, t, w, t.surface, |ui| {
            ui.horizontal(|ui| {
                let btn_w = 92.0;
                let right_w = btn_w * 2.0 + 8.0;
                let left_w = (w - 28.0 - right_w - 16.0).max(150.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, 34.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_max_width(left_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("任务栏图标对齐")
                                    .strong()
                                    .size(12.5)
                                    .color(t.text),
                            );
                            badge(ui, self.align.label(), t.accent_soft, t.accent);
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{} · 改完立即生效", self.align.hint()))
                                    .size(10.0)
                                    .color(t.muted),
                            )
                            .truncate(),
                        );
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // 右到左布局：先加的靠最右，所以顺序反过来才能显示成「居中｜左对齐」
                    for a in [taskbar::Align::Left, taskbar::Align::Center] {
                        let sel = self.align == a;
                        let btn = egui::Button::new(
                            RichText::new(a.label())
                                .color(if sel { Color32::WHITE } else { t.text })
                                .strong()
                                .size(11.5),
                        )
                        .fill(if sel {
                            t.accent
                        } else {
                            Color32::from_white_alpha(240)
                        })
                        .stroke(egui::Stroke::new(1.0_f32, if sel { t.accent } else { t.border }))
                        .corner_radius(7.0)
                        .min_size(egui::vec2(btn_w, 28.0));
                        if ui.add(btn).clicked() && !sel {
                            pick = Some(a);
                        }
                    }
                });
            });
        });
        if let Some(a) = pick {
            self.pending_align = Some(a);
        }
    }

    fn render_about(&mut self, ui: &mut egui::Ui, t: &Theme, w: f32) {
        const REPO: &str = "https://github.com/wuya51/TrayCraft";
        card(ui, t, w, t.accent_soft, |ui| {
            ui.label(RichText::new("TrayCraft · 任务栏增强设置面板").strong().color(t.text).size(13.5));
            ui.label(
                RichText::new(format!("版本 {VERSION} · Rust 原生 · 毛玻璃浅色主题 · 单文件约 4.7 MB"))
                    .color(t.muted)
                    .size(10.5),
            );
            ui.add_space(7.0);
            // 一行三件套：标签、可点链接、复制按钮。统一字号 + 垂直居中，
            // 按钮做成小尺寸、细描边，视觉重量不超过链接本身。
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let link_font = 11.5;
                ui.label(RichText::new("项目仓库").size(link_font).color(t.muted));
                ui.hyperlink_to(
                    RichText::new("github.com/wuya51/TrayCraft")
                        .size(link_font)
                        .color(t.accent),
                    REPO,
                )
                .on_hover_text(format!("{REPO}\n点击用默认浏览器打开"));

                let copy = egui::Button::new(RichText::new("复制链接").size(10.0).color(t.muted))
                    .fill(Color32::from_white_alpha(200))
                    .stroke(egui::Stroke::new(1.0_f32, t.line))
                    .corner_radius(4.0)
                    .min_size(egui::vec2(52.0, 18.0));
                if ui.add(copy).on_hover_text("复制仓库地址").clicked() {
                    ui.ctx().copy_text(REPO.to_string());
                }
            });
        });
        ui.add_space(8.0);

        card(ui, t, w, t.warn_soft, |ui| {
            ui.label(RichText::new("适用范围（请先看这里）").strong().color(t.text).size(12.5));
            ui.label(
                RichText::new("目前是自用小工具，仅在 Windows 11 专业工作站版 上测试可用；其它 Windows 版本暂未测试，不保证行为一致。")
                    .color(t.text)
                    .size(11.0),
            );
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("它到底改了什么").strong().color(t.text).size(12.5));
            for line in [
                "· 数据源：HKCU\\Control Panel\\NotifyIconSettings，就是系统「设置 → 个性化 → 任务栏」读取的那张登记表。里面每条记录 = Windows 记住的一个托盘图标（所属 exe、缓存图标、当前是否固定在任务栏）。",
                "· 程序名：读 exe 自身的版本信息（文件描述），所以「微信」「QQ」「钉钉」这类中文名能直接显示，不用猜图标；读不到时依次退回登记时的提示文字、文件名。",
                "· 隐藏 / 显示：写登记的 IsPromoted（1 = 固定到任务栏，0 = 收进「显示隐藏的图标」面板），立即生效，与系统设置完全等价、可随时还原。",
                "· 从列表移除：右键任意一行 →「从列表移除」，删掉该程序的登记子键，让 Windows 彻底忘掉它，不删任何程序文件。程序下次再显示托盘图标时会重新登记，所以想长期不占任务栏请用「隐藏」。",
                "· 搜索：程序多时按名称或路径过滤，只影响显示，不动任何设置。",
                "· 清理：同一程序留下多条登记（换过安装路径、升级过）时，展开明细可一键只留一条。",
            ] {
                ui.label(RichText::new(line).color(t.text).size(10.5));
            }
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("为什么音量 / 网络 / 时钟 不在可开关列表里").strong().color(t.text).size(12.5));
            for line in [
                "· Win11 把音量、Wi-Fi、电池合并成了一个「快速设置」按钮，由 explorer.exe 用 XAML 直接绘制，微软没有给它们任何注册表开关或公开 API。",
                "· 目前市面上能单独关掉它们的工具（如 Windhawk 的 Taskbar tray system icon tweaks）都是往 explorer.exe 注入 DLL、Hook 图标控件、按字形码点识别再改 Visibility。这必然要求常驻进程。",
                "· 另一条路是 ExplorerPatcher / StartAllBack 那样把任务栏整个换回 Win10 样式。本工具不做这两件事，所以如实只列不控，需要时点上方的「系统任务栏设置」。",
            ] {
                ui.label(RichText::new(line).color(t.muted).size(10.5));
            }
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("本版没有做、以及为什么").strong().color(t.text).size(12.5));
            for line in [
                "· 任务栏图标缩放：Win11 22H2 起微软移除了这项视觉支持，写 TaskbarSi 也不会有任何变化，因此本工具不再提供（旧版有，是无效开关）。",
                "· 居中时把开始按钮强制左对齐：开始按钮是 XAML 组件、没有独立窗口句柄，非驻留状态无法持续修正，需要 ExplorerPatcher 一类常驻外壳工具。",
                "· 因此只剩「图标对齐」一个开关，它与托盘图标管理合并到同一页，改完即时生效、不需要重启资源管理器。",
            ] {
                ui.label(RichText::new(line).color(t.muted).size(10.5));
            }
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("能力边界（如实说明）").strong().color(t.text).size(12.5));
            for line in [
                "· 只列出登记表里有记录的程序；从未在通知区出现过图标的程序不会凭空出现。",
                "· 程序卸载后留下的登记记录会显示为「已失效」，可右键「从列表移除」清掉。",
                "· 若某程序正开着，删掉登记后它可能自行重新登记，这是 Windows 的正常行为。",
                "· 改动都在当前用户下（HKCU），不需要管理员权限，也不会影响其它账户。",
            ] {
                ui.label(RichText::new(line).color(t.muted).size(10.5));
            }
        });
        ui.add_space(8.0);

        card(ui, t, w, t.surface, |ui| {
            ui.label(RichText::new("为什么是 egui 而不是 Tauri / Slint").strong().color(t.text).size(12.5));
            ui.label(
                RichText::new("Tauri 依赖 WebView2，内存上百 MB、体积大；Slint 需要额外运行时与授权考量。egui/eframe 是纯 Rust 原生渲染，单文件、启动快、内存小，还能直接调 Win32/DWM 做毛玻璃与注册表操作。")
                    .color(t.text)
                    .size(10.5),
            );
        });
    }
}

/// 列表容器（统一圆角、描边、阴影、行间距）
#[cfg(target_os = "windows")]
fn list_frame(ui: &mut egui::Ui, t: &Theme, fill: Color32, inner: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, t.border))
        .corner_radius(10.0)
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(14),
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            inner(ui);
        });
}

/// 一个程序一行：图标 + 名称 + 路径 + 状态 + 开关；多条登记时可展开清理
#[cfg(target_os = "windows")]
fn group_row(
    ui: &mut egui::Ui,
    t: &Theme,
    v: &ViewGroup,
    w: f32,
    expanded: &[usize],
    acts: &mut Vec<Act>,
) {
    let multi = v.items.len() > 1;
    let open = expanded.contains(&v.gi);
    let any_missing = v.items.iter().any(|(_, _, _, exists)| !exists);
    let inner = (w - 24.0).max(240.0);

    let mut left_rect: Option<egui::Rect> = None;

    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_max_width(inner);
            ui.horizontal(|ui| {
                let ic = icon_box(ui, t, v.tex.as_ref(), &v.name, !v.shown, 34.0);
                ui.add_space(10.0);

                // 名称 + 路径占中间，右侧按钮区固定宽，避免整行溢出到窗口外
                let right_w = if v.system { 96.0 } else { 186.0 };
                let mid_w = (inner - 34.0 - 10.0 - right_w - 4.0).max(120.0);
                let mid = ui.allocate_ui_with_layout(
                    egui::vec2(mid_w, 36.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_max_width(mid_w);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            let name_w = (mid_w * 0.52).max(88.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(name_w, 16.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&v.name)
                                                .strong()
                                                .size(12.5)
                                                .color(if v.shown { t.text } else { t.muted }),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                            if v.system {
                                badge(ui, "系统", t.accent_soft, t.accent);
                            }
                            if v.running {
                                badge(ui, "运行中", t.ok_soft, t.ok);
                            }
                            if multi {
                                badge(ui, &format!("×{}", v.items.len()), t.warn_soft, t.warn);
                            }
                            if any_missing {
                                badge(ui, "已失效", t.warn_soft, t.warn);
                            }
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&v.exe).size(10.0).color(t.muted))
                                .truncate(),
                        );
                    },
                );
                left_rect = Some(ic.union(mid.response.rect));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if v.system {
                        badge(ui, "由系统托管", Color32::from_white_alpha(200), t.muted);
                    } else {
                        let label = if v.shown { "隐藏" } else { "显示" };
                        if pill(ui, t, label, v.shown, true)
                            .on_hover_text(if v.shown {
                                "隐藏：收进「显示隐藏的图标」面板（点任务栏 ^ 可见）"
                            } else {
                                "固定到任务栏"
                            })
                            .clicked()
                        {
                            acts.push(Act::SetGroup {
                                g: v.gi,
                                show: !v.shown,
                            });
                        }
                        ui.add_space(6.0);
                        if v.shown {
                            badge(ui, "在任务栏", t.ok_soft, t.ok);
                        } else {
                            badge(ui, "已隐藏", t.warn_soft, t.warn);
                        }
                        if multi {
                            ui.add_space(6.0);
                            if pill(ui, t, if open { "收起" } else { "明细" }, false, true).clicked() {
                                acts.push(Act::Expand(v.gi));
                            }
                        }
                    }
                });
            });

            if open && multi {
                ui.add_space(7.0);
                egui::Frame::new()
                    .fill(t.sunken)
                    .corner_radius(7.0)
                    .inner_margin(egui::Margin::symmetric(9, 7))
                    .show(ui, |ui| {
                        ui.set_max_width((inner - 18.0).max(0.0));
                        ui.horizontal(|ui| {
                            let btn_w = 66.0;
                            let text_w = (ui.available_width() - btn_w - 8.0).max(120.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(text_w, 18.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "同一程序留下 {} 条登记，多为换过安装位置或升级",
                                                v.items.len()
                                            ))
                                            .size(10.0)
                                            .color(t.muted),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                            if pill(ui, t, "只留一条", false, true)
                                .on_hover_text("删除其余登记，不影响程序本身")
                                .clicked()
                            {
                                acts.push(Act::Cleanup(v.gi));
                            }
                        });
                        ui.add_space(5.0);
                        for (i, path, on_bar, exists) in &v.items {
                            ui.horizontal(|ui| {
                                let btn_w = 54.0;
                                let text_w = (ui.available_width() - btn_w - 8.0).max(120.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(text_w, 18.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(path)
                                                    .size(9.5)
                                                    .color(if *exists { t.text } else { t.warn }),
                                            )
                                            .truncate(),
                                        );
                                        if *on_bar {
                                            badge(ui, "在任务栏", t.ok_soft, t.ok);
                                        }
                                    },
                                );
                                if pill(ui, t, "删除", false, true)
                                    .on_hover_text("只删这条登记记录，不删程序文件")
                                    .clicked()
                                {
                                    acts.push(Act::DeleteEntry(*i));
                                }
                            });
                            ui.add_space(2.0);
                        }
                    });
            }
        });

    // 右键菜单只挂在左侧「图标 + 名称 + 路径」区域，避免和右侧按钮抢点击。
    // 菜单本身由 App::show_menu 统一绘制（这样可以做到"指针移出即关"）。
    if let Some(r) = left_rect {
        let hit = ui
            .interact(r, ui.id().with(("tray-row", v.gi)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::ContextMenu);
        if hit.secondary_clicked() {
            if let Some(p) = hit.interact_pointer_pos() {
                acts.push(Act::OpenMenu { g: v.gi, pos: p });
            }
        }
    }
}

/// 按字符数截断，避免多字节字符被切坏
#[cfg(target_os = "windows")]
fn short_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

/// 菜单项：整行做成明显的按钮（底色 + 描边 + 悬停高亮），危险项用红色
#[cfg(target_os = "windows")]
fn menu_item(ui: &mut egui::Ui, t: &Theme, w: f32, text: &str, danger: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 31.0), egui::Sense::click());
    let hot = resp.hovered();
    let (fill, stroke, fg) = if danger {
        (
            if hot {
                Color32::from_rgb(252, 231, 231)
            } else {
                Color32::from_white_alpha(255)
            },
            if hot {
                t.bad
            } else {
                Color32::from_rgb(238, 201, 201)
            },
            t.bad,
        )
    } else {
        (
            if hot {
                t.accent_soft
            } else {
                Color32::from_white_alpha(255)
            },
            if hot { t.accent } else { t.border },
            if hot { t.accent } else { t.text },
        )
    };

    let p = ui.painter();
    p.rect_filled(rect, 7.0, fill);
    p.rect_stroke(
        rect,
        7.0,
        egui::Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    p.text(
        egui::pos2(rect.left() + 11.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(11.5),
        fg,
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// 菜单里的灰色小字说明
#[cfg(target_os = "windows")]
fn menu_note(ui: &mut egui::Ui, t: &Theme, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).size(9.5).color(t.muted)).wrap(),
    );
}

/// 菜单分隔线（egui 自带 separator 在浅色毛玻璃上太淡，这里画实一点）
#[cfg(target_os = "windows")]
fn menu_sep(ui: &mut egui::Ui, t: &Theme, w: f32) {
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 1.0), egui::Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.0_f32, t.line));
    ui.add_space(3.0);
}

#[cfg(target_os = "windows")]
fn run() -> eframe::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../resources/traycraft-icon.png"))
        .expect("icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([820.0, 600.0])
            .with_min_inner_size([680.0, 460.0])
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
    // 图形界面没有控制台，panic 信息必须落盘，否则用户只会看到"程序一闪就没"
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}");
        let _ = std::fs::write(std::env::temp_dir().join("traycraft-panic.txt"), msg);
    }));
    if let Err(e) = run() {
        eprintln!("TrayCraft 启动失败: {e}");
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("TrayCraft 仅支持 Windows 11");
}
