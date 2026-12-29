#![windows_subsystem = "windows"]
//! Tiến trình canh: app chính tắt ngang thì trả lại taskbar Windows và cửa sổ đang để ngoài màn hình.
//! Tự mở file này bằng tay cũng trả lại taskbar (và tắt app nếu app còn chạy).

#[allow(dead_code)] // app dùng phần che, tiến trình canh chỉ dùng phần trả
mod taskbar;
#[allow(dead_code)]
mod ngoai_man;

use std::process::Command;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::{CreateMutexW, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetSystemMetrics, PostMessageW, SM_SHUTTINGDOWN, WM_CLOSE};
use windows::core::{HSTRING, w};

fn main() {
    let doi: Vec<String> = std::env::args().skip(1).collect();
    match doi.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        // Mở qua một bước trung gian rồi thoát, để tiến trình canh không nằm trong cây tiến trình của app
        // và không chết theo khi người dùng chọn tắt cả cây.
        ["canh", pid] => _ = std::env::current_exe().and_then(|e| Command::new(e).args(["that", pid]).spawn()),
        ["that", pid] => canh(pid),
        _ => match unsafe { FindWindowW(w!("ThanhRieng.Thanh"), None) } {
            Ok(h) => _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) },
            Err(_) => taskbar::tra(),
        },
    }
}

fn canh(pid: &str) {
    unsafe {
        // App thấy khoá này là biết có tiến trình canh.
        let _khoa = CreateMutexW(None, false, &HSTRING::from(format!("ThanhRieng.Canh.{pid}")));
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid.parse().unwrap_or(0)) {
            WaitForSingleObject(p, INFINITE);
        }
        ngoai_man::tra_het();
        if taskbar::dang_che() && GetSystemMetrics(SM_SHUTTINGDOWN) == 0 {
            taskbar::tra();
        }
    }
}
