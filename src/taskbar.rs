//! 任务栏图标对齐：`HKCU\...\Explorer\Advanced\TaskbarAl`（0 = 左对齐，1 = 居中）。
//!
//! 写值后广播 `TraySettings`，Win11 上即刻生效，不需要重启资源管理器。
//!
//! 已移除的能力（保留说明，避免误导）：
//!  - 图标缩放 TaskbarSi：Win11 22H2 起微软移除了缩放支持，写注册表也无视觉变化。
//!  - 居中时强制开始按钮左对齐：开始按钮是 XAML 组件、无独立窗口句柄，非驻留状态下
//!    无法持续修正；需要 ExplorerPatcher 一类常驻外壳工具，与"用完即走"定位冲突。
#![cfg(target_os = "windows")]

use crate::win;

const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align { Left, Center }

impl Align {
    pub fn from_val(v: u32) -> Align { if v == 1 { Align::Center } else { Align::Left } }
    pub fn val(self) -> u32 { match self { Align::Left => 0, Align::Center => 1 } }
    pub fn label(self) -> &'static str { match self { Align::Left => "左对齐", Align::Center => "居中" } }
    pub fn hint(self) -> &'static str {
        match self {
            Align::Left => "图标从左侧开始排列，靠开始按钮",
            Align::Center => "图标整体居中，Win11 默认样式",
        }
    }
}

pub fn get_align() -> Align {
    Align::from_val(win::reg_get_dword(ADV, "TaskbarAl").unwrap_or(1))
}

pub fn set_align(a: Align) -> Result<(), i32> {
    win::reg_set_dword(ADV, "TaskbarAl", a.val())?;
    win::broadcast_setting("TraySettings");
    Ok(())
}
