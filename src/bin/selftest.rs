//! 命令行自检：验证「登记表 → 程序名 → 分组」这条链路是否正常
//!
//! 不打开界面就能看出数据对不对，方便排查「某个图标名字不对 / 分组异常」。
#![cfg(target_os = "windows")]

#[path = "../notify_icons.rs"]
#[allow(dead_code)]
mod notify_icons;
#[path = "../taskbar.rs"]
#[allow(dead_code)]
mod taskbar;
#[path = "../verinfo.rs"]
#[allow(dead_code)]
mod verinfo;
#[path = "../win.rs"]
#[allow(dead_code)]
mod win;

use std::collections::HashMap;

fn main() {
    println!("=== TrayCraft 自检 ===");
    println!("任务栏对齐：{:?}", taskbar::get_align());

    let raw = notify_icons::raw_list();
    println!("登记表条目：{}", raw.len());
    if raw.is_empty() {
        println!("（本机没有通知区登记）");
        return;
    }

    let running = win::running_exe_paths();
    println!("运行中的进程：{}", running.len());

    let mut desc_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut buckets: Vec<(String, Vec<usize>)> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut exes: Vec<String> = Vec::new();
    let mut from_desc = 0;
    let mut from_tip = 0;
    let mut from_file = 0;
    let mut dead = 0;

    for r in &raw {
        let lower = r.exe.to_ascii_lowercase();
        let desc = desc_cache
            .entry(lower.clone())
            .or_insert_with(|| verinfo::description(&r.exe))
            .clone();
        let (name, src) = match desc.filter(|s| !s.trim().is_empty()) {
            Some(d) => (d, 0),
            None => {
                let t = r.tooltip.trim();
                if t.is_empty() {
                    (r.file_name(), 2)
                } else {
                    (t.to_string(), 1)
                }
            }
        };
        match src {
            0 => from_desc += 1,
            1 => from_tip += 1,
            _ => from_file += 1,
        }
        if !r.exe_exists {
            dead += 1;
        }
        match buckets.iter_mut().find(|(k, _)| k == &lower) {
            Some((_, v)) => v.push(names.len()),
            None => buckets.push((lower, vec![names.len()])),
        }
        names.push(name);
        exes.push(r.exe.clone());
    }

    println!("命名来源：版本信息 {from_desc} · 提示文字 {from_tip} · 文件名 {from_file}");
    println!("文件已失效：{dead} 条");
    println!("归并后程序数：{}", buckets.len());
    println!();

    let mut rows: Vec<(String, usize, bool, String)> = buckets
        .iter()
        .map(|(key, idx)| {
            let first = idx[0];
            let running_now = running.iter().any(|p| p.eq_ignore_ascii_case(key));
            (
                names[first].clone(),
                idx.len(),
                running_now,
                exes[first].clone(),
            )
        })
        .collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    for (name, n, running_now, exe) in rows {
        let flag = if running_now { "●" } else { "○" };
        let dup = if n > 1 {
            format!("×{n}")
        } else {
            String::new()
        };
        println!(
            "{flag} {:<26} {:<4} {}",
            clip(&name, 26),
            dup,
            short(&exe, 68)
        );
    }
    println!();
    println!("●=正在运行  ○=未运行  ×n=同一程序的多条登记");
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

fn short(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(16).collect();
    let tail: String = s.chars().skip(n.saturating_sub(max - 17)).collect();
    format!("{head}…{tail}")
}
