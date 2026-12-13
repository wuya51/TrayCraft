//! Win11 XAML 托盘的 UI Automation 枚举（进程外，无需注入 Hook，兼容零常驻）。
//!
//! 通过 UIA 找到通知区域内的按钮元素，读名称 + PID，再用 PID 反查 exe 完整路径。
//! 这是 Win11 22H2+ 上唯一不依赖全局 Hook、又能拿到 exe 路径的方案。
//! 能力边界：折叠区（overflow）未展开时 UIA 不表示其元素（微软官方说明），
//! 故只能列出当前可见的托盘按钮。
#![cfg(target_os = "windows")]

use uiautomation::UIAutomation;
use uiautomation::types::TreeScope;
use uiautomation::controls::ControlType;
use uiautomation::UIElement;
use windows_sys::Win32::Foundation::HWND;

use crate::win;

#[derive(Clone, Debug)]
pub struct UiaIcon {
    pub name: String,
    pub automation_id: String,
    pub class_name: String,
    pub pid: u32,
    pub exe_path: String,
    pub exe_exists: bool,
    pub rect: (i32, i32, i32, i32),
}

/// 查询任务栏里的按钮元素（含托盘图标按钮与任务栏程序按钮），
/// 用 PID/矩形/类名过滤出通知区域图标。
pub fn enumerate(shell_hwnd: HWND) -> Result<Vec<UiaIcon>, String> {
    // 取任务栏窗口矩形，用 x 阈值区分"任务栏程序按钮"(左)与"通知区托盘图标"(右)
    let mut shell_rect = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(shell_hwnd, &mut shell_rect); }
    let tray_x_start = shell_rect.left as f32 + (shell_rect.right - shell_rect.left) as f32 * 0.62;

    let mut out = enumerate_all(shell_hwnd)?;
    // 只保留右下角通知区（排除任务栏左侧的程序按钮）
    out.retain(|ic| {
        (ic.rect.0 as f32) >= tray_x_start && (ic.rect.2 - ic.rect.0) >= 20
    });
    Ok(out)
}

/// 枚举任务栏内所有按钮元素（不过滤区域），供诊断与主过滤使用
pub fn enumerate_all(shell_hwnd: HWND) -> Result<Vec<UiaIcon>, String> {
    // 本函数应在独立线程调用：COM 初始化为 MTA，避免与 eframe 主线程的 STA 冲突。
    // 注意：不要在此改线程 DPI 上下文 —— 实测 SYSTEM_AWARE 会让 UIA FindAll 卡死。
    unsafe {
        windows_sys::Win32::System::Com::CoInitializeEx(
            std::ptr::null(),
            windows_sys::Win32::System::Com::COINIT_MULTITHREADED as u32,
        );
    }
    let automation = UIAutomation::new().map_err(|e| format!("UIAutomation::new 失败: {e}"))?;
    let root: UIElement = automation
        .element_from_handle(windows_sys_to_handle(shell_hwnd))
        .map_err(|e| format!("element_from_handle 失败: {e}"))?;

    let cond = automation
        .create_property_condition(
            uiautomation::types::UIProperty::ControlType,
            uiautomation::variants::Variant::from(ControlType::Button as i32),
            None,
        )
        .map_err(|e| format!("create_property_condition 失败: {e}"))?;

    let all = root
        .find_all(TreeScope::Descendants, &cond)
        .map_err(|e| format!("find_all 失败: {e}"))?;

    let mut out = Vec::new();
    for el in all {
        let name = el.get_name().unwrap_or_default();
        let pid = el.get_process_id().unwrap_or(0) as u32;
        let automation_id = el.get_automation_id().unwrap_or_default();
        let class_name = el.get_classname().unwrap_or_default();
        let r = el.get_bounding_rectangle().ok();
        let rect = r.as_ref().map(|x| (x.get_left(), x.get_top(), x.get_right(), x.get_bottom()))
            .unwrap_or((0, 0, 0, 0));
        if rect.2 <= rect.0 || rect.3 <= rect.1 { continue; }
        // Win11 托盘按钮的 UIA 元素归属 explorer.exe，拿不到图标程序的真实路径。
        // 若是 explorer，则明确置空，UI 显示"需 Hook"而非误导性的 explorer.exe。
        let mut exe_path = win::process_path(pid).unwrap_or_default();
        if exe_path.to_lowercase().ends_with("explorer.exe") { exe_path.clear(); }
        let exe_exists = !exe_path.is_empty() && std::path::Path::new(&exe_path).exists();
        out.push(UiaIcon { name, automation_id, class_name, pid, exe_path, exe_exists, rect });
    }
    Ok(out)
}

fn windows_sys_to_handle(h: HWND) -> uiautomation::types::Handle {
    // windows-sys 的 HWND 是指针；转成 isize 再让 uiautomation 构造 Handle
    uiautomation::types::Handle::from(h as isize)
}
