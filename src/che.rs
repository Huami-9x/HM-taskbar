//! Thay taskbar Windows: giấu nó, giữ nó luôn giấu, giữ chỗ cho thanh, và mở tiến trình canh trước tiên.

use std::process::Command;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

use crate::khay::Khay;
use crate::taskbar;
use crate::ung_dung::pid_cua;

/// Tin Windows gửi cho thanh khi chỗ trên màn hình đổi hoặc có app mở toàn màn hình.
pub const TIN_CHO: u32 = WM_APP + 4;

/// Buông ra thì taskbar Windows trở lại.
pub struct Che {
    thanh: HWND,
    windows: HWND,
    moc: HWINEVENTHOOK,
    khay: Option<Khay>,
    cho: Option<RECT>,
    /// `iMinAnimate` trước khi app tắt animation thu nhỏ gốc, để trả lại lúc buông.
    anim_cu: Option<i32>,
}

impl Che {
    pub fn bat(thanh: HWND, bao: impl Fn() + Send + Sync + 'static) -> Result<Che, String> {
        // Tắt rồi bật lại phần che thì tiến trình canh cũ vẫn còn đó.
        if !co_canh() {
            mo_canh();
        }
        if !(0..300).any(|_| co_canh() || { std::thread::sleep(Duration::from_millis(10)); false }) {
            return Err("Không mở được thanh-rieng-canh.exe nên chưa ẩn taskbar Windows".into());
        }
        taskbar::che().map_err(|e| format!("Chưa ẩn được taskbar Windows: {e}"))?;
        let mut c = Che { thanh, windows: HWND::default(), moc: HWINEVENTHOOK::default(), khay: None, cho: None, anim_cu: tat_anim_thu_nho() };
        c.giu();
        c.khay = Khay::mo(bao);
        Ok(c)
    }

    /// Explorer đôi lúc tự hiện lại taskbar: bắt đúng lúc đó để giấu tiếp.
    fn giu(&mut self) {
        extern "system" fn vua_hien(_: HWINEVENTHOOK, _: u32, h: HWND, vat: i32, con: i32, _: u32, _: u32) {
            if vat == OBJID_WINDOW.0 && con == 0 && taskbar::cua_windows() == Some(h) {
                let _ = unsafe { ShowWindow(h, SW_HIDE) };
            }
        }
        let Some(h) = taskbar::cua_windows() else { return };
        self.windows = h;
        unsafe {
            let _ = UnhookWinEvent(self.moc);
            self.moc = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(vua_hien), pid_cua(h), 0, WINEVENT_OUTOFCONTEXT);
        }
    }

    /// Hỏi thẳng Explorer, không qua khay của app.
    fn hoi(&self, viec: u32, r: RECT) -> usize {
        let f = || unsafe { SHAppBarMessage(viec, &mut APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: self.thanh, uCallbackMessage: TIN_CHO, uEdge: ABE_BOTTOM, rc: r, ..Default::default() }) };
        match &self.khay {
            Some(k) => k.nhuong(f),
            None => f(),
        }
    }

    /// Giữ dải `r` ở mép dưới, để cửa sổ phóng to dừng phía trên thanh.
    pub fn giu_cho(&mut self, r: RECT) {
        if self.cho == Some(r) {
            return;
        }
        if self.cho.is_none() {
            self.hoi(ABM_NEW, r);
        }
        self.hoi(ABM_SETPOS, r);
        self.cho = Some(r);
        if let Some(k) = &self.khay {
            k.dat_cho(r);
        }
    }

    /// Explorer vừa khởi động lại, hay tiến trình canh bị tắt, thì dựng lại.
    pub fn moi_giay(&mut self) {
        if !co_canh() {
            mo_canh();
        }
        if taskbar::cua_windows().is_some_and(|h| h != self.windows) {
            let _ = match &self.khay {
                Some(k) => k.nhuong(taskbar::che),
                None => taskbar::che(),
            };
            self.giu();
            if let Some(r) = self.cho.take() {
                self.giu_cho(r);
            }
        }
        if let Some(k) = &self.khay {
            k.dung_truoc();
        }
    }
}

impl Drop for Che {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.moc) };
        self.khay = None;
        self.hoi(ABM_REMOVE, RECT::default());
        taskbar::tra();
        if let Some(cu) = self.anim_cu.take().filter(|c| *c != 0) {
            let mut ai = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: cu };
            let _ = unsafe { SystemParametersInfoW(SPI_SETANIMATION, size_of::<ANIMATIONINFO>() as u32, Some((&raw mut ai).cast()), SPIF_SENDCHANGE) };
        }
    }
}

/// Tắt animation thu nhỏ/phóng to gốc của Windows (app tự vẽ animation thu về icon, nên animation gốc
/// bay về góc phải tắt). Chỉ đổi lúc chạy (không `SPIF_UPDATEINIFILE`), nên logoff/khởi động lại là tự về.
/// Trả về `iMinAnimate` cũ để khôi phục; `None` nếu không đọc được.
fn tat_anim_thu_nho() -> Option<i32> {
    unsafe {
        let mut ai = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        SystemParametersInfoW(SPI_GETANIMATION, size_of::<ANIMATIONINFO>() as u32, Some((&raw mut ai).cast()), Default::default()).ok()?;
        let cu = ai.iMinAnimate;
        if cu != 0 {
            ai.iMinAnimate = 0;
            let _ = SystemParametersInfoW(SPI_SETANIMATION, size_of::<ANIMATIONINFO>() as u32, Some((&raw mut ai).cast()), SPIF_SENDCHANGE);
        }
        Some(cu)
    }
}

fn mo_canh() {
    let _ = std::env::current_exe().and_then(|e| Command::new(e.with_file_name("thanh-rieng-canh.exe")).args(["canh", &std::process::id().to_string()]).spawn());
}

fn co_canh() -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(format!("ThanhRieng.Canh.{}", std::process::id()))) } {
        Ok(k) => {
            let _ = unsafe { CloseHandle(k) };
            true
        }
        Err(_) => false,
    }
}
