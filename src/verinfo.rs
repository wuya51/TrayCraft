//! 读取 exe 的版本信息（FileDescription / ProductName）
//!
//! 托盘登记表里很多条目的 `InitialTooltip` 是空的，但 exe 自身几乎都带版本信息，
//! 中文名（如「微信」「QQ」）就从这里取，比猜图标可靠得多。
#![cfg(target_os = "windows")]

use crate::win;
use std::ffi::c_void;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

unsafe fn query(buf: &[u8], sub: &[u16]) -> Option<(*mut c_void, u32)> {
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    let ok = VerQueryValueW(
        buf.as_ptr() as *const c_void,
        sub.as_ptr(),
        &mut ptr,
        &mut len,
    );
    if ok == 0 || ptr.is_null() || len == 0 {
        None
    } else {
        Some((ptr, len))
    }
}

/// 取 exe 的显示名：优先 FileDescription，退回 ProductName
pub fn description(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let w = win::wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, buf.as_mut_ptr() as *mut c_void) == 0 {
            return None;
        }
        let (tp, _) = query(&buf, &win::wide(r"\VarFileInfo\Translation"))?;
        let p = tp as *const u16;
        let lang = *p;
        let cp = *p.add(1);
        for key in ["FileDescription", "ProductName"] {
            let sub = format!(r"\StringFileInfo\{:04x}{:04x}\{}", lang, cp, key);
            if let Some((ptr, len)) = query(&buf, &win::wide(&sub)) {
                let s = win::from_wide(std::slice::from_raw_parts(ptr as *const u16, len as usize));
                let s = s.trim_matches('\0').trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}
