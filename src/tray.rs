//! 托盘图标枚举与管理。
//!
//! 经典路径：Shell_TrayWnd → TrayNotifyWnd → SysPager → ToolbarWindow32，
//! 通过跨进程 VirtualAllocEx + TB_GETBUTTON 读取 TBBUTTON/NOTIFYICONDATA，
//! 拿到 hWnd → PID → exe 完整路径。
//!
//! Win11 22H2+ 的托盘改为 XAML Islands，经典 ToolbarWindow32 仍能列出"可见按钮"，
//! 但 dwData 指向的 NOTIFYICONDATA 可能失效；此时路径为空，界面标注"新版托盘无法读取路径"。
//! 更可靠的 exe 路径需要全局 Hook WM_COPYDATA（见 hook 模块，仅在运行期安装，关闭即卸载，非常驻）。
#![cfg(target_os = "windows")]

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::ptr;
use std::sync::{LazyLock, Mutex};

use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, PAGE_READWRITE,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};
use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIM_DELETE, NOTIFYICONDATAW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, SendMessageW,
};

// TB_* 常量在 Win32::UI::Controls
const TB_BUTTONCOUNT: u32 = 0x0418;
const TB_GETBUTTON: u32 = 0x0417;
const TB_GETBUTTONTEXTW: u32 = 0x044B;
const TB_HIDEBUTTON: u32 = 0x0404;
const WM_COPYDATA: u32 = 0x000A;

use crate::win::{from_wide, process_path, wide};

#[derive(Clone, Debug)]
pub struct TrayItem {
    pub index: i32,
    /// 图标工具提示文字（应用名）
    pub tip: String,
    /// 关联窗口句柄（exe 路径来源）
    pub owner_hwnd: u64,
    pub pid: u32,
    /// 可执行文件完整路径；空表示无法读取
    pub exe_path: String,
    /// 进程是否仍在运行
    pub alive: bool,
    /// exe 文件是否仍存在（用于识别卸载残留）
    pub exe_exists: bool,
    /// 按钮 idCommand，用于隐藏/显示
    pub id_command: i32,
    /// 是否处于隐藏状态（本次会话内）
    pub hidden: bool,
}

/// 会话内的隐藏集合（id_command → 原始 info row），退出即失效，不写注册表、非常驻。
static HIDDEN: LazyLock<Mutex<HashMap<i32, HideInfo>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
struct HideInfo {
    hicon: isize,
    tip: String,
}

fn tray_toolbar() -> HWND {
    let null = ptr::null_mut();
    let shell = unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null()) };
    if shell.is_null() { return null; }
    let notify = unsafe { FindWindowExW(shell, null, wide("TrayNotifyWnd").as_ptr(), ptr::null()) };
    if notify.is_null() { return null; }
    let pager = unsafe { FindWindowExW(notify, null, wide("SysPager").as_ptr(), ptr::null()) };
    let parent = if !pager.is_null() { pager } else { notify };
    unsafe { FindWindowExW(parent, null, wide("ToolbarWindow32").as_ptr(), ptr::null()) }
}

/// 诊断：返回托盘窗口树各层句柄与按钮数，用于排查枚举失败原因。
pub fn diagnose() -> String {
    let null = ptr::null_mut();
    let shell = unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null()) };
    let notify = if shell.is_null() { null } else { unsafe { FindWindowExW(shell, null, wide("TrayNotifyWnd").as_ptr(), ptr::null()) } };
    let pager = if notify.is_null() { null } else { unsafe { FindWindowExW(notify, null, wide("SysPager").as_ptr(), ptr::null()) } };
    let parent = if !pager.is_null() { pager } else { notify };
    let tb = if parent.is_null() { null } else { unsafe { FindWindowExW(parent, null, wide("ToolbarWindow32").as_ptr(), ptr::null()) } };
    let mut pid = 0u32;
    if !tb.is_null() { unsafe { GetWindowThreadProcessId(tb, &mut pid) }; }
    let count = if tb.is_null() { -1 } else { (unsafe { SendMessageW(tb, TB_BUTTONCOUNT, 0, 0) }) as i32 };
    // 枚举 Shell_TrayWnd 下所有层级的 ToolbarWindow32，找出真正有按钮的那个
    let mut scan = String::new();
    if !shell.is_null() {
        let mut cur = null;
        for _ in 0..16 {
            let h = unsafe { FindWindowExW(shell, cur, wide("ToolbarWindow32").as_ptr(), ptr::null()) };
            if h.is_null() { break; }
            let c = (unsafe { SendMessageW(h, TB_BUTTONCOUNT, 0, 0) }) as i32;
            scan.push_str(&format!(" direct_tb={:#x} cnt={};", h as usize, c));
            cur = h;
        }
        let overflow = unsafe { FindWindowW(wide("NotifyIconOverflowWindow").as_ptr(), ptr::null()) };
        if !overflow.is_null() {
            let otb = unsafe { FindWindowExW(overflow, null, wide("ToolbarWindow32").as_ptr(), ptr::null()) };
            if !otb.is_null() {
                let c = (unsafe { SendMessageW(otb, TB_BUTTONCOUNT, 0, 0) }) as i32;
                scan.push_str(&format!(" overflow_tb={:#x} cnt={};", otb as usize, c));
            }
        }
    }
    format!(
        "Shell_TrayWnd={:#x} TrayNotifyWnd={:#x} SysPager={:#x} ToolbarWindow32={:#x} pid={} TB_BUTTONCOUNT={} |{}",
        shell as usize, notify as usize, pager as usize, tb as usize, pid, count, scan
    )
}

/// TBBUTTON 在 x64 下为 32 字节。手工按偏移解析，避免依赖 commctrl 结构定义。
/// 布局: iBitmap(i32) idCommand(i32) fsState(u8) fsStyle(u8) bReserved[6] dwData(usize) iString(usize)
fn parse_tbbutton(buf: &[u8]) -> (i32, i32, usize, usize) {
    let rd_i32 = |off| i32::from_ne_bytes(buf[off..off + 4].try_into().unwrap());
    let rd_usize = |off| usize::from_ne_bytes(buf[off..off + 8].try_into().unwrap());
    (rd_i32(0), rd_i32(4), rd_usize(16), rd_usize(24))
}

pub fn enumerate() -> Vec<TrayItem> {
    let tb = tray_toolbar();
    if tb.is_null() { return Vec::new(); }

    let mut target_pid = 0u32;
    unsafe { GetWindowThreadProcessId(tb, &mut target_pid) };
    if target_pid == 0 { return Vec::new(); }

    unsafe {
        let hproc = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE, 0, target_pid);
        if hproc.is_null() { return Vec::new(); }

        let btn_size = if std::mem::size_of::<usize>() == 8 { 32usize } else { 20usize };
        let remote = VirtualAllocEx(hproc, ptr::null(), 4096, MEM_COMMIT, PAGE_READWRITE);
        if remote.is_null() {
            windows_sys::Win32::Foundation::CloseHandle(hproc);
            return Vec::new();
        }

        let count = SendMessageW(tb, TB_BUTTONCOUNT, 0, 0) as i32;
        let mut items = Vec::new();
        let mut local = vec![0u8; 4096];

        for i in 0..count.max(0) {
            SendMessageW(tb, TB_GETBUTTON, i as WPARAM, remote as LPARAM);
            if ReadProcessMemoryRaw(hproc, remote, local.as_mut_ptr(), btn_size) == 0 { continue; }
            let (_, id_command, dw_data, _i_string) = parse_tbbutton(&local[..btn_size]);

            // 提示文字：TB_GETBUTTONTEXTW 返回字符数（不含 null）
            let mut tip = String::new();
            let txt_len = SendMessageW(tb, TB_GETBUTTONTEXTW, id_command as WPARAM, 0) as i32;
            if txt_len > 0 && txt_len < 512 {
                let mut tbuf = vec![0u16; txt_len as usize + 1];
                let got = SendMessageW(tb, TB_GETBUTTONTEXTW, id_command as WPARAM, tbuf.as_mut_ptr() as LPARAM) as i32;
                if got > 0 { tip = from_wide(&tbuf); }
            }

            // NOTIFYICONDATAW 读 hWnd（偏移 8）→ PID → exe 路径
            let mut owner_hwnd = 0u64;
            let mut pid = 0u32;
            if dw_data != 0 {
                let mut nibuf = vec![0u8; 1024];
                if ReadProcessMemoryRaw(hproc, dw_data as *const c_void, nibuf.as_mut_ptr(), 1024) != 0 {
                    owner_hwnd = usize::from_ne_bytes(nibuf[8..16].try_into().unwrap()) as u64;
                    if owner_hwnd != 0 {
                        GetWindowThreadProcessId(owner_hwnd as HWND, &mut pid);
                    }
                    if tip.is_empty() {
                        let ts: Vec<u16> = nibuf[32..288].chunks_exact(2)
                            .map(|c| u16::from_ne_bytes([c[0], c[1]])).collect();
                        tip = from_wide(&ts);
                    }
                }
            }

            let exe_path = process_path(pid).unwrap_or_default();
            let alive = pid != 0 && exe_path.len() > 0;
            let exe_exists = if exe_path.is_empty() { false } else { Path::new(&exe_path).exists() };
            let hidden = HIDDEN.lock().unwrap().contains_key(&id_command);

            items.push(TrayItem {
                index: i, tip, owner_hwnd, pid, exe_path, alive, exe_exists, id_command, hidden,
            });
        }

        VirtualFreeEx(hproc, remote, 0, MEM_RELEASE);
        windows_sys::Win32::Foundation::CloseHandle(hproc);
        items
    }
}

unsafe fn ReadProcessMemoryRaw(h: HANDLE, base: *const c_void, buf: *mut u8, len: usize) -> usize {
    let mut read = 0usize;
    let ok = ReadProcessMemory(h, base, buf as *mut c_void, len, &mut read);
    if ok == 0 { 0 } else { read }
}

/// 隐藏/显示单个托盘图标。
///
/// 采用两层策略：
/// 1) 向 Shell_TrayWnd 发送 WM_COPYDATA（用户要求的协议；该协议未文档化，
///    在部分 Win11 版本上被 XAML 托盘忽略，属"尽力而为"）。
/// 2) 会话内维护隐藏集合，界面立即反映；不写注册表、不常驻。
/// 真正的系统级持久隐藏需要全局 Hook + Explorer 重启，与"零常驻"直接冲突，见 README。
pub fn set_visible(item: &TrayItem, show: bool) -> Result<(), String> {
    let shell = unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null()) };
    let result = Ok(());
    if !shell.is_null() {
        // COPYDATASTRUCT: dwData=0x314 是社区常用的托盘控制 magic（非官方）
        #[repr(C)]
        struct CopyData { dw_data: usize, cb_data: u32, lp_data: *mut c_void }
        let mut payload = [0u8; 8];
        payload[..4].copy_from_slice(&item.id_command.to_ne_bytes());
        payload[4] = if show { 1 } else { 0 };
        let mut cd = CopyData { dw_data: 0x314, cb_data: payload.len() as u32, lp_data: payload.as_mut_ptr() as *mut c_void };
        unsafe {
            SendMessageW(shell, 0x000A /*WM_COPYDATA*/, 0, &mut cd as *mut _ as LPARAM);
        }
    }
    {
        let mut h = HIDDEN.lock().unwrap();
        if show { h.remove(&item.id_command); } else {
            h.insert(item.id_command, HideInfo { hicon: 0, tip: item.tip.clone() });
        }
    }
    result
}

/// 一键"排除"残留图标：会话内隐藏 + 若拿到 owner hWnd 则尝试 NIM_DELETE 通知其删除。
/// 注意：NIM_DELETE 只能删除"自己创建"的图标，跨进程调用通常失败——此处尽力而为并记录结果。
pub fn purge_residue(item: &TrayItem) -> Result<(), String> {
    if item.owner_hwnd == 0 { return Err("无法定位图标所属窗口".into()); }
    let mut nic: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nic.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nic.hWnd = item.owner_hwnd as HWND;
    nic.uID = item.id_command as u32;
    let ok = unsafe { Shell_NotifyIconW(NIM_DELETE, &nic) };
    set_visible(item, false)?;
    if ok == 0 { Err("已在本会话隐藏；跨进程删除需图标所属程序配合".into()) } else { Ok(()) }
}
