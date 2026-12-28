//! Giấu và trả taskbar Windows. Dùng chung cho app và tiến trình canh. Không file nào của Windows bị sửa.
//! Trước khi giấu thì ghi trạng thái cũ ra `dang-che.txt`, để ai trả cũng trả đúng. Cách làm theo PixelPerch (MIT, Copyright Rover1218).

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Taskbar chính của Explorer. App này và vài app khác cũng có cửa sổ cùng tên, nên phải đúng tiến trình Explorer.
/// shortcut: chỉ lo màn hình chính; màn hình phụ vẫn dùng taskbar Windows, làm thêm khi có màn hình thứ hai.
pub fn cua_windows() -> Option<HWND> {
    let pid = |h| {
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
        p
    };
    let explorer = pid(unsafe { GetShellWindow() });
    let mut sau = None;
    while let Ok(h) = unsafe { FindWindowExW(None, sau, w!("Shell_TrayWnd"), None) } {
        if explorer != 0 && pid(h) == explorer {
            return Some(h);
        }
        sau = Some(h);
    }
    None
}

fn dau() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("dang-che.txt")
}

pub fn dang_che() -> bool {
    dau().exists()
}

fn hoi(viec: u32, h: HWND, gia_tri: u32) -> usize {
    unsafe { SHAppBarMessage(viec, &mut APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, lParam: LPARAM(gia_tri as isize), ..Default::default() }) }
}

/// Đặt taskbar Windows sang tự ẩn, để nó nhả chỗ, rồi giấu hẳn.
pub fn che() -> std::io::Result<()> {
    let h = cua_windows().ok_or(std::io::ErrorKind::NotFound)?;
    // Còn dấu từ lần trước nghĩa là lần đó chưa kịp trả: giữ trạng thái cũ hơn.
    if !dang_che() {
        let tam = dau().with_extension("tam");
        std::fs::write(&tam, if hoi(ABM_GETSTATE, h, 0) as u32 & ABS_AUTOHIDE != 0 { "tu_an=1" } else { "tu_an=0" })?;
        std::fs::rename(tam, dau())?;
    }
    hoi(ABM_SETSTATE, h, ABS_AUTOHIDE);
    let _ = unsafe { ShowWindow(h, SW_HIDE) };
    Ok(())
}

/// Hiện lại taskbar Windows đúng như trước khi che. Gọi thừa cũng không sao.
pub fn tra() {
    let Some(h) = cua_windows() else { return };
    let _ = unsafe { ShowWindow(h, SW_SHOWNA) };
    if let Ok(cu) = std::fs::read_to_string(dau()) {
        hoi(ABM_SETSTATE, h, if cu.trim() == "tu_an=1" { ABS_AUTOHIDE } else { 0 });
        let _ = std::fs::remove_file(dau());
    }
}
