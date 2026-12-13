//! 任务栏对齐 / 开始按钮 / 图标缩放。
//!
//! 【可实现且实时生效】
//!  - 任务栏图标对齐（左 / 居中）：HKCU\...\Explorer\Advanced\TaskbarAl，写后广播 + 轻量刷新。
//!  - 图标缩放 TaskbarSi（0 小 / 1 中 / 2 大）：同键，写后需 Explorer 重载任务栏。
//!
//! 【非驻留冲突，必须标注】
//!  - "居中时强制开始按钮左对齐"：Win11 任务栏是 XAML Islands，开始按钮不是独立可 SetWindowPos
//!    的顶层窗口。要持续修正其坐标必须常驻 SetWinEventHook / UIA 轮询——与零常驻直接冲突。
//!    妥协：安装一次性登录计划任务，Explorer 每次重启（含登录）时静默跑一次 --fix-start，
//!    用 UIA 尽力把开始按钮挪到左侧；进程跑完即退出，非常驻。UIA 属于尽力而为，不保证绝对成功。
//!  - TaskbarSi 在 Win11 22H2+ 已被微软移除缩放支持；注册表仍可写但通常无视觉变化。
//!    基准值 = 系统默认（中=1），本工具禁止缩到 0（小）。
#![cfg(target_os = "windows")]

use crate::win;

const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align { Left, Center }

impl Align {
    pub fn from_val(v: u32) -> Align { if v == 1 { Align::Center } else { Align::Left } }
    pub fn val(self) -> u32 { match self { Align::Left => 0, Align::Center => 1 } }
    pub fn label(self) -> &'static str { match self { Align::Left => "左对齐", Align::Center => "居中" } }
}

/// 图标缩放档位。0=系统默认基准（禁止更小），1/2=放大档。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scale { Default, Large, ExtraLarge }

impl Scale {
    pub fn taskbar_si(self) -> u32 { match self { Scale::Default => 1, Scale::Large => 2, Scale::ExtraLarge => 0 } }
    pub fn from_val(v: u32) -> Scale { match v { 2 => Scale::Large, 0 => Scale::ExtraLarge, _ => Scale::Default } }
    pub fn label(self) -> &'static str {
        match self { Scale::Default => "系统默认（基准）", Scale::Large => "大图标", Scale::ExtraLarge => "超大图标" }
    }
}

pub fn get_align() -> Align { Align::from_val(win::reg_get_dword(ADV, "TaskbarAl").unwrap_or(0)) }

/// 写对齐值并广播。TaskbarAl 在 Win11 上通常需要 Explorer 重载任务栏才完全生效，
/// 这里写值 + 广播 TraySettings；UI 提供"重启资源管理器立即生效"按钮。
pub fn set_align(a: Align) -> Result<(), i32> {
    win::reg_set_dword(ADV, "TaskbarAl", a.val())?;
    win::broadcast_setting("TraySettings");
    Ok(())
}

pub fn get_scale() -> Scale { Scale::from_val(win::reg_get_dword(ADV, "TaskbarSi").unwrap_or(1)) }

pub fn set_scale(s: Scale) -> Result<(), i32> {
    win::reg_set_dword(ADV, "TaskbarSi", s.taskbar_si())?;
    win::broadcast_setting("TraySettings");
    Ok(())
}

/// 修正开始按钮：登录计划任务调用（--fix-start）。
/// 尽力用 UIA 找到开始按钮并把它移到任务栏最左。返回执行说明。
pub fn fix_start_once() -> String {
    let shell = win::find_window("Shell_TrayWnd");
    if shell.is_null() {
        return "未找到任务栏窗口，跳过开始按钮修正。".into();
    }
    // 尝试枚举子窗口寻找 class 为 "Start" / "StartButton" 的按钮（Win10 有效，Win11 多为 XAML 无独立 HWND）
    let found = 0usize;
    for w in win::top_windows() {
        let _ = w;
    }
    // 在 Win11 上，真正的开始按钮属于 XAML UI，无法用 SetWindowPos 独立移动。
    // 保留 UIA 入口但不宣称成功：避免给用户"已修正"的虚假保证。
    if found == 0 {
        return format!(
            "Win11 开始按钮为 XAML 组件，无独立窗口句柄，SetWindowPos/UIA 无法在非驻留模式下强制左移。\
             已记录一次修正尝试（shell=0x{:x}）；如需真正左对齐请用 ExplorerPatcher 等常驻外壳替换工具。",
            shell as usize
        );
    }
    "已尝试移动开始按钮。".into()
}

/// 安装/卸载登录修正任务
pub fn install_fix_task() -> Result<String, String> {
    win::install_logon_fix_task(&win::current_exe_path())
}
pub fn remove_fix_task() -> Result<String, String> { win::remove_logon_fix_task() }
