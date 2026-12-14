//! Win32 通用工具：窗口查找、DWM 毛玻璃、注册表读写、消息广播、进程路径。
#![cfg(target_os = "windows")]

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::ptr;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteTreeW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_SZ,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

pub fn wide(s: &str) -> Vec<u16> {
    OsString::from(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..len]).to_string_lossy().into_owned()
}

/// 可见的顶层窗口
pub struct WinInfo {
    pub hwnd: HWND,
    pub pid: u32,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = &mut *(lparam as *mut Vec<WinInfo>);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    // 没有标题的多为隐藏的辅助窗口，跳过
    if GetWindowTextLengthW(hwnd) <= 0 {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    out.push(WinInfo { hwnd, pid });
    1
}

pub fn top_windows() -> Vec<WinInfo> {
    let mut out = Vec::new();
    unsafe { EnumWindows(Some(enum_cb), &mut out as *mut _ as LPARAM); }
    out
}

/// 查找自身进程的主窗口（用于挂毛玻璃）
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

/// 打开系统「任务栏设置」页（系统图标只能在那里开关）
pub fn open_taskbar_settings() {
    let op = wide("open");
    let uri = wide("ms-settings:taskbar");
    unsafe {
        ShellExecuteW(0 as HWND, op.as_ptr(), uri.as_ptr(), ptr::null(), ptr::null(), 1);
    }
}

// ── 注册表通用读写（HKCU 相对路径）────────────────────────────────────

/// 枚举子键名（按注册表顺序）
pub fn reg_enum_subkeys(subkey: &str) -> Vec<String> {
    let sk = wide(subkey);
    let mut hk: HKEY = ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_READ, &mut hk) } != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(
                hk,
                idx,
                name.as_mut_ptr(),
                &mut len,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if rc != 0 { break; }
        out.push(from_wide(&name[..len as usize]));
        idx += 1;
    }
    unsafe { RegCloseKey(hk); }
    out
}

/// 读取任意类型的原始值（返回 类型 + 数据）
pub fn reg_get_raw(subkey: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    let sk = wide(subkey);
    let nm = wide(name);
    let mut hk: HKEY = ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_READ, &mut hk) } != 0 {
        return None;
    }
    let mut typ = 0u32;
    let mut size = 0u32;
    let rc = unsafe {
        RegQueryValueExW(hk, nm.as_ptr(), ptr::null_mut(), &mut typ, ptr::null_mut(), &mut size)
    };
    if rc != 0 || size == 0 {
        unsafe { RegCloseKey(hk); }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let rc = unsafe {
        RegQueryValueExW(hk, nm.as_ptr(), ptr::null_mut(), &mut typ, buf.as_mut_ptr(), &mut size)
    };
    unsafe { RegCloseKey(hk); }
    if rc != 0 { return None; }
    buf.truncate(size as usize);
    Some((typ, buf))
}

/// 读取字符串值（REG_SZ / REG_EXPAND_SZ）
pub fn reg_get_string(subkey: &str, name: &str) -> Option<String> {
    let (typ, buf) = reg_get_raw(subkey, name)?;
    if typ != REG_SZ && typ != 1 { return None; }
    if buf.len() < 2 { return None; }
    let u16s: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let s = from_wide(&u16s);
    if s.is_empty() { None } else { Some(s) }
}

/// 读取二进制值
pub fn reg_get_binary(subkey: &str, name: &str) -> Option<Vec<u8>> {
    let (typ, buf) = reg_get_raw(subkey, name)?;
    if typ != REG_BINARY { return None; }
    Some(buf)
}

/// 删除整条子键（连同其下所有值）。HKCU 下属于当前用户，不需要管理员权限。
pub fn reg_delete_key(subkey: &str) -> Result<(), i32> {
    let sk = wide(subkey);
    let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, sk.as_ptr()) };
    if rc == 0 { Ok(()) } else { Err(rc as i32) }
}

/// 当前正在运行的进程 exe 路径集合（小写化便于比对）
///
/// 用来分辨「这个托盘登记项的程序此刻还开着」还是「只是历史记录」。
pub fn running_exe_paths() -> Vec<String> {
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    let mut pids = vec![0u32; 4096];
    let mut needed: u32 = 0;
    let ok = unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    let n = (needed as usize / std::mem::size_of::<u32>()).min(pids.len());
    let mut out = Vec::with_capacity(n);
    for &pid in &pids[..n] {
        if pid == 0 {
            continue;
        }
        if let Some(p) = process_path(pid) {
            out.push(p.to_lowercase());
        }
    }
    out
}

/// 供 selftest 使用
pub fn self_pid() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() }
}
