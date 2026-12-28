//! Bắt PrtSc bấm một mình, Win+Shift+S và Ctrl+Shift+Esc. Đăng ký phím tắt kiểu thường không ăn: Windows giữ các phím này.
//! Mọi phím khác, kể cả PrtSc đi kèm Ctrl, Alt, Shift hay Win, đi qua nguyên vẹn. Theo SkyfSnap (MIT, Copyright (c) 2027 @skyf.vn).

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::channel;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static DICH: AtomicIsize = AtomicIsize::new(0);
/// Tin gửi khi bấm PrtSc hay Win+Shift+S, và khi bấm Ctrl+Shift+Esc; 0 là để phím đó cho Windows.
static TIN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// Phím S hay Esc đang được giữ: Windows gửi lại tin liên tục, chỉ tính lần đầu.
static DANG_GIU: AtomicBool = AtomicBool::new(false);

/// Phím nào của app, tính theo các phím đang giữ.
fn la_phim(vk: VIRTUAL_KEY, giu: impl Fn(VIRTUAL_KEY) -> bool) -> Option<usize> {
    let win = giu(VK_LWIN) || giu(VK_RWIN);
    let win_alt = win || giu(VK_MENU);
    match vk {
        VK_S if win && giu(VK_SHIFT) && !giu(VK_CONTROL) && !giu(VK_MENU) => Some(0),
        VK_SNAPSHOT if !win_alt && !giu(VK_CONTROL) && !giu(VK_SHIFT) => Some(0),
        VK_ESCAPE if !win_alt && giu(VK_CONTROL) && giu(VK_SHIFT) => Some(1),
        _ => None,
    }
}

extern "system" fn nghe(ma: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if ma >= 0 {
            let (vk, xuong) = (VIRTUAL_KEY((*(lp.0 as *const KBDLLHOOKSTRUCT)).vkCode as u16), wp.0 as u32 == WM_KEYDOWN);
            let phim = la_phim(vk, |v| GetAsyncKeyState(v.0 as i32) < 0).map(|i| (i, TIN[i].load(Relaxed))).filter(|p| p.1 != 0);
            let lap = matches!(vk, VK_S | VK_ESCAPE) && DANG_GIU.swap(xuong && phim.is_some(), Relaxed);
            if let Some((_, tin)) = phim {
                if xuong && !lap {
                    if vk == VK_S {
                        // Windows không thấy phím S nên tưởng chỉ bấm phím Windows, nhả ra là mở Start. Chèn một phím không có nghĩa gì để nó thôi.
                        let mot = |co| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: co, ..Default::default() } } };
                        SendInput(&[mot(Default::default()), mot(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
                    }
                    let _ = PostMessageW(Some(HWND(DICH.load(Relaxed) as *mut _)), tin, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, ma, wp, lp)
    }
}

/// Còn giữ thì còn bắt phím; bỏ đi thì phím trở lại như cũ.
pub struct Moc(u32);

/// Bấm PrtSc hay Win+Shift+S thì gửi `tin[0]` cho `h`, bấm Ctrl+Shift+Esc thì gửi `tin[1]`; 0 là không bắt phím đó.
pub fn dat(moc: &mut Option<Moc>, h: HWND, tin: [u32; 2]) {
    DICH.store(h.0 as isize, Relaxed);
    for (o, t) in TIN.iter().zip(tin) {
        o.store(t, Relaxed);
    }
    if tin == [0, 0] {
        *moc = None;
    } else if moc.is_none() {
        *moc = Moc::bat();
    }
}

impl Moc {
    /// Chạy ở luồng riêng, để app có bận thì gõ phím cũng không bị chậm.
    fn bat() -> Option<Moc> {
        let (gui, nhan) = channel();
        std::thread::spawn(move || unsafe {
            // Trả lời chậm quá thì Windows bỏ móc mà không báo, nên không để game nặng chen trước.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let Ok(moc) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(nghe), None, 0) else { return };
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // tạo hàng đợi tin trước khi cho ai gửi WM_QUIT
            let _ = gui.send(GetCurrentThreadId());
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(moc);
        });
        nhan.recv().ok().map(Moc)
    }
}

impl Drop for Moc {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chi_giu_phim_cua_app() {
        let moi = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
        for bo in 0..32u32 {
            let giu = |v| moi.iter().position(|m| *m == v).is_some_and(|i| bo >> i & 1 == 1);
            for v in (1..=254).map(VIRTUAL_KEY) {
                let dung = match (v, bo) {
                    (VK_SNAPSHOT, 0) => Some(0),
                    (VK_ESCAPE, 0b11) => Some(1),
                    (VK_S, 0b01010 | 0b10010 | 0b11010) => Some(0),
                    _ => None, // Win+S, Ctrl+S, Alt+Tab, Win+V, Win+E, Ctrl+Esc, Alt+Esc… đi qua
                };
                assert_eq!(la_phim(v, giu), dung, "{v:?} giu {bo:05b}");
            }
        }
    }

    /// Chưa bật thì cả PrtSc cũng để cho Windows.
    #[test]
    fn chua_bat_thi_khong_giu_phim_nao() {
        let k = KBDLLHOOKSTRUCT { vkCode: VK_SNAPSHOT.0 as u32, ..Default::default() };
        assert_eq!(nghe(0, WPARAM(WM_KEYUP as usize), LPARAM(&raw const k as isize)).0, 0);
    }
}
