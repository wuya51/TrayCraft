//! Win32 通用工具：窗口查找、DWM 毛玻璃、注册表读写、消息广播、进程路径、计划任务。
#![cfg(target_os = "windows")]

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::ptr;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_DWORD,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, PostMessageW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

pub fn wide(s: &str) -> Vec<u16> {
    OsString::from(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..len]).to_string_lossy().into_owned()
}

/// 查找顶层窗口（按窗口类）
pub fn find_window(class: &str) -> HWND {
    unsafe { FindWindowW(wide(class).as_ptr(), ptr::null()) }
}

pub struct WinInfo {
    pub hwnd: HWND,
    pub pid: u32,
    pub title: String,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = &mut *(lparam as *mut Vec<WinInfo>);
    if IsWindowVisible(hwnd) == 0 { return 1; }
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 { return 1; }
    let mut buf = vec![0u16; len as usize + 1];
    GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    out.push(WinInfo { hwnd, pid, title: from_wide(&buf) });
    1
}

pub fn top_windows() -> Vec<WinInfo> {
    let mut out = Vec::new();
    unsafe { EnumWindows(Some(enum_cb), &mut out as *mut _ as LPARAM); }
    out
}

pub fn find_own_window(pid: u32) -> Option<HWND> {
    top_windows().into_iter().find(|w| w.pid == pid).map(|w| w.hwnd)
}

/// 设置 Win11 系统背景材质。DWMSBT_TRANSIENTWINDOW=3 (亚克力), MAINWINDOW=2 (Mica)
pub fn set_backdrop(hwnd: HWND, kind: i32) -> Result<(), i32> {
    if hwnd.is_null() { return Err(-1); }
    let mut v = kind;
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            &mut v as *mut i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        )
    };
    if hr == 0 { Ok(()) } else { Err(hr) }
}

/// 广播设置变更（HWND_BROADCAST=0xffff）
pub fn broadcast_setting(section: &str) {
    let s = wide(section);
    let mut result: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            0xffffusize as HWND,
            WM_SETTINGCHANGE,
            0,
            s.as_ptr() as LPARAM,
            SMTO_ABORTIFHUNG,
            2000,
            &mut result,
        );
    }
}

pub fn reg_get_dword(subkey: &str, name: &str) -> Option<u32> {
    let sk = wide(subkey);
    let nm = wide(name);
    let mut hk: HKEY = ptr::null_mut();
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_READ, &mut hk) };
    if rc != 0 { return None; }
    let mut val = 0u32;
    let mut typ = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegQueryValueExW(hk, nm.as_ptr(), ptr::null(), &mut typ,
            &mut val as *mut u32 as *mut u8, &mut size)
    };
    unsafe { RegCloseKey(hk); }
    if rc == 0 && typ == REG_DWORD { Some(val) } else { None }
}

pub fn reg_set_dword(subkey: &str, name: &str, val: u32) -> Result<(), i32> {
    let sk = wide(subkey);
    let nm = wide(name);
    let mut hk: HKEY = ptr::null_mut();
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_WRITE, &mut hk) };
    if rc != 0 { return Err(rc as i32); }
    let rc = unsafe {
        RegSetValueExW(hk, nm.as_ptr(), 0, REG_DWORD,
            &val as *const u32 as *const u8, std::mem::size_of::<u32>() as u32)
    };
    unsafe { RegCloseKey(hk); }
    if rc == 0 { Ok(()) } else { Err(rc as i32) }
}

/// 按 PID 取可执行文件完整路径
pub fn process_path(pid: u32) -> Option<String> {
    if pid == 0 { return None; }
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return None; }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        windows_sys::Win32::Foundation::CloseHandle(h);
        if ok == 0 { return None; }
        Some(from_wide(&buf[..len as usize]))
    }
}

/// 请求重启资源管理器（用完即走，不等待）
pub fn restart_explorer() {
    let op = wide("open");
    let file = wide("cmd.exe");
    let args = wide("/c taskkill /f /im explorer.exe & start explorer.exe");
    unsafe {
        ShellExecuteW(0 as HWND, op.as_ptr(), file.as_ptr(), args.as_ptr(), ptr::null(), 0);
    }
}

/// 安装一次性登录计划任务：登录时静默跑一次 --fix-start，跑完退出（非常驻）
pub fn install_logon_fix_task(exe_path: &str) -> Result<String, String> {
    let task_name = "TrayCraft-StartAlignFix";
    let cmd = format!(
        "schtasks /Create /TN \"{}\" /TR \"\\\"{}\\\" --fix-start\" /SC ONLOGON /RL HIGHEST /F",
        task_name, exe_path
    );
    run_capture(&cmd)
}

pub fn remove_logon_fix_task() -> Result<String, String> {
    run_capture("schtasks /Delete /TN \"TrayCraft-StartAlignFix\" /F")
}

fn run_capture(cmd: &str) -> Result<String, String> {
    use std::process::Command;
    let out = Command::new("cmd").args(["/C", cmd]).output().map_err(|e| e.to_string())?;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(s.trim().to_string()) } else { Err(s.trim().to_string()) }
}

pub fn current_exe_path() -> String {
    std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn post_close(hwnd: HWND) {
    unsafe { PostMessageW(hwnd, 0x0010, WPARAM::default(), LPARAM::default()) };
}

/// 供 selftest 使用
pub fn self_pid() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() }
}

pub fn noop(_: LRESULT) {}
