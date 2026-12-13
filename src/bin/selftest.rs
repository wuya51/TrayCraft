//! 无 GUI 自测：验证托盘枚举、注册表读写、任务栏对齐读取、进程路径。
#![cfg(target_os = "windows")]

#[path = "../win.rs"]
mod win;
#[path = "../tray.rs"]
mod tray;
#[path = "../taskbar.rs"]
mod taskbar;
#[path = "../uia_tray.rs"]
mod uia_tray;

fn main() {
    println!("=== TrayCraft 自测 ===");
    println!("PID={}", win::self_pid());

    println!("-- 任务栏对齐 --");
    println!("  align={:?}", taskbar::get_align());
    println!("  scale={:?}", taskbar::get_scale());

    println!("-- 注册表读写往返 --");
    println!("  current TaskbarAl={:?}", win::reg_get_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarAl"));

    println!("-- 进程路径 --");
    let pid = win::self_pid();
    println!("  self exe={:?}", win::process_path(pid));

    println!("-- 托盘枚举 --");
    println!("  窗口树: {}", tray::diagnose());
    let items = tray::enumerate();
    println!("  count={}", items.len());

    println!("-- UIA 托盘枚举 (Win11) --");
    let shell = win::find_window("Shell_TrayWnd");
    println!("  shell={:#x}", shell as usize);
    let mut sr = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(shell, &mut sr); }
    println!("  shell rect=({},{},{},{}) threshold62={}", sr.left, sr.top, sr.right, sr.bottom,
        sr.left as f32 + (sr.right - sr.left) as f32 * 0.62);
    match uia_tray::enumerate(shell) {
        Ok(icons) => {
            println!("  UIA count={}", icons.len());
            for (i, ic) in icons.iter().enumerate().take(30) {
                println!("  UIA[{}] name={:?} pid={} exe={:?} exists={} rect=({:?})",
                    i, ic.name, ic.pid, ic.exe_path, ic.exe_exists, ic.rect);
            }
        }
        Err(e) => println!("  UIA error={}", e),
    }
    for (i, it) in items.iter().enumerate().take(20) {
        println!("  [{}] tip={:?} pid={} exe={:?} alive={} exists={}",
            i, it.tip, it.pid, it.exe_path, it.alive, it.exe_exists);
    }
    println!("=== 完成 ===");
}
