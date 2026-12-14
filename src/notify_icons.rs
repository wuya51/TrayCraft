//! Win11 托盘图标登记表：`HKCU\Control Panel\NotifyIconSettings`
//!
//! 每个子键代表"某个程序的某个托盘图标"的历史记录，里面存着：
//!  - `ExecutablePath`：图标所属程序（可能带已知文件夹 GUID 前缀）
//!  - `InitialTooltip`：注册时的提示文字（很多程序不填）
//!  - `IsPromoted`：1=固定显示在任务栏，0=收进「显示隐藏的图标」面板（与系统「任务栏设置」同一个开关）
//!  - `IconSnapshot`：explorer 缓存的图标 PNG（20×20 / 256×256 等）
//!
//! 有了这份表，才能：① 反查真实 exe 路径；② 真正控制图标的显示/隐藏；③ 取到干净图标。
#![cfg(target_os = "windows")]

use crate::win;

const ROOT: &str = r"Control Panel\NotifyIconSettings";

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct RegIcon {
    pub key: String,
    pub exe: String,
    pub tooltip: String,
    pub promoted: Option<u32>,
    pub snapshot: Option<Snapshot>,
    /// exe 在本机是否还存在（不存在 = 历史残留记录）
    pub exe_exists: bool,
}

impl RegIcon {
    /// 文件名（用于界面上的简短显示）
    pub fn file_name(&self) -> String {
        self.exe
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&self.exe)
            .to_string()
    }
}

/// 原始登记表（不去重），用于"失效记录清理"
pub fn raw_list() -> Vec<RegIcon> {
    let mut out = Vec::new();
    for key in win::reg_enum_subkeys(ROOT) {
        let path = format!("{ROOT}\\{key}");
        let exe = win::reg_get_string(&path, "ExecutablePath")
            .map(|s| expand_known(&s))
            .unwrap_or_default();
        let tooltip = win::reg_get_string(&path, "InitialTooltip").unwrap_or_default();
        let promoted = win::reg_get_dword(&path, "IsPromoted");
        let snapshot = win::reg_get_binary(&path, "IconSnapshot").and_then(|b| decode_png(&b));
        if exe.is_empty() && snapshot.is_none() {
            continue;
        }
        let exe_exists = !exe.is_empty() && std::path::Path::new(&exe).exists();
        out.push(RegIcon { key, exe, tooltip, promoted, snapshot, exe_exists });
    }
    out
}

/// 写入显示/隐藏状态。1 = 显示在任务栏，0 = 收进「显示隐藏的图标」面板
pub fn set_promoted(key: &str, value: u32) -> Result<(), String> {
    check_key(key)?;
    let path = format!("{ROOT}\\{key}");
    win::reg_set_dword(&path, "IsPromoted", value).map_err(|e| format!("写注册表失败（{e}）"))
}

/// 删除整条登记（HKCU 下属当前用户，不需要管理员）
pub fn delete_entry(key: &str) -> Result<(), String> {
    check_key(key)?;
    let path = format!("{ROOT}\\{key}");
    win::reg_delete_key(&path).map_err(|e| format!("删除失败（错误码 {e}）"))
}

/// 子键名只应是枚举出来的单段名字。多一层防御：含反斜杠或 `..` 一律拒绝，
/// 防止任何非法名字把写入/删除范围带到登记表以外。
fn check_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.contains('\\') || key.contains('/') || key.contains("..") {
        return Err("子键名非法".to_string());
    }
    Ok(())
}

fn decode_png(bytes: &[u8]) -> Option<Snapshot> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    let px = img.into_raw();

    // 快照四周通常带一圈透明留白，裁掉后图标在界面上更饱满、更清晰
    let (x0, y0, x1, y1) = alpha_bounds(&px, w, h);
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw == 0 || ch == 0 {
        return None;
    }
    if cw == w && ch == h {
        return Some(Snapshot { w, h, rgba: px });
    }
    let mut out = Vec::with_capacity(cw * ch * 4);
    for y in y0..y1 {
        let start = (y * w + x0) * 4;
        out.extend_from_slice(&px[start..start + cw * 4]);
    }
    Some(Snapshot {
        w: cw,
        h: ch,
        rgba: out,
    })
}

/// 不透明像素的包围盒（alpha > 16 视为可见）；全透明时退回整张图
fn alpha_bounds(px: &[u8], w: usize, h: usize) -> (usize, usize, usize, usize) {
    let mut x0 = w;
    let mut y0 = h;
    let mut x1 = 0;
    let mut y1 = 0;
    for y in 0..h {
        for x in 0..w {
            if px[(y * w + x) * 4 + 3] > 16 {
                if x < x0 {
                    x0 = x;
                }
                if y < y0 {
                    y0 = y;
                }
                if x + 1 > x1 {
                    x1 = x + 1;
                }
                if y + 1 > y1 {
                    y1 = y + 1;
                }
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        (0, 0, w, h)
    } else {
        (x0, y0, x1, y1)
    }
}

/// `{7C5A40EF-...}\Tencent\Weixin.exe` → `C:\Program Files (x86)\Tencent\Weixin.exe`
fn expand_known(p: &str) -> String {
    let p = p.trim();
    if let Some(end) = p.find('}') {
        if p.starts_with('{') && end > 1 {
            let guid = p[..=end].to_ascii_uppercase();
            let rest = &p[end + 1..];
            let base = match guid.as_str() {
                "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}" => std::env::var("ProgramFiles(x86)").ok(),
                "{6D809377-6AF0-444B-8957-A3773F02200E}" => std::env::var("ProgramFiles").ok(),
                "{F38BF404-1D43-42F2-9305-67DE0B28FC23}" => std::env::var("SystemRoot").ok(),
                "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}" => {
                    std::env::var("SystemRoot").ok().map(|s| format!(r"{s}\System32"))
                }
                "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}" => std::env::var("LOCALAPPDATA").ok(),
                "{5E6C858F-0E22-4760-9AFE-EA3317B67173}" => std::env::var("USERPROFILE").ok(),
                "{3EB685DB-65F9-4CF6-A03A-E3EF65729F3D}" => std::env::var("APPDATA").ok(),
                "{374DE290-123F-4565-9164-39C4925E467B}" => {
                    std::env::var("USERPROFILE").ok().map(|s| format!(r"{s}\Downloads"))
                }
                _ => None,
            };
            if let Some(base) = base {
                return format!("{base}{rest}");
            }
        }
    }
    p.to_string()
}
