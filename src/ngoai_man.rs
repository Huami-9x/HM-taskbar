//! Cửa sổ thu nhỏ thì app của nó ngừng vẽ, video nổi không còn hình. Nên mở nó lại ở ngoài màn hình, người dùng không
//! thấy nhưng hình vẫn chạy. Chỗ cũ ghi ngay trên cửa sổ đó, để app này tắt ngang thì tiến trình canh vẫn trả lại được.

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint, MonitorFromRect};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

const DAU: PCWSTR = w!("ThanhRieng.ChoCu");
/// Dưới mọi màn hình. Giữ nguyên chiều ngang để cửa sổ vẫn thuộc màn hình cũ, không bị đổi tỉ lệ.
const DUOI: i32 = 30_000;

fn goi(x: i32, y: i32) -> isize {
    1 << 32 | (x as i16 as u16 as isize) << 16 | y as i16 as u16 as isize
}

fn mo_goi(v: isize) -> Option<(i32, i32)> {
    (v >> 32 == 1).then_some(((v >> 16) as i16 as i32, v as i16 as i32))
}

fn cho_cu(h: HWND) -> Option<(i32, i32)> {
    mo_goi(unsafe { GetPropW(h, DAU) }.0 as isize)
}

fn hieu_ung(h: HWND, tat: bool) {
    let tat = BOOL::from(tat);
    let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const tat).cast(), 4) };
}

/// Mở cửa sổ đang thu nhỏ ra ngoài màn hình, không giành bàn phím. Trả về false nếu không được.
pub fn dua_ra(h: HWND) -> bool {
    unsafe {
        let cu = cho_cu(h);
        // Cửa sổ chạy quyền admin thì Windows không cho ghi.
        if IsHungAppWindow(h).as_bool() || cu.is_none() && SetPropW(h, DAU, Some(HANDLE(1 as _))).is_err() {
            return false;
        }
        hieu_ung(h, true);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let mut r = RECT::default();
        if IsIconic(h).as_bool() || GetWindowRect(h, &mut r).is_err() {
            hieu_ung(h, false);
            let _ = RemovePropW(h, DAU);
            return false;
        }
        if cu.is_none() {
            let _ = SetPropW(h, DAU, Some(HANDLE(goi(r.left, r.top) as _)));
        }
        SetWindowPos(h, Some(HWND_BOTTOM), r.left, DUOI, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE).is_ok()
    }
}

/// Trả cửa sổ về chỗ cũ, `nho` là trả về lúc đang thu nhỏ. Cửa sổ không bị đưa ra ngoài thì không làm gì.
pub fn tra(h: HWND, nho: bool) {
    let Some((mut x, mut y)) = cho_cu(h) else { return };
    unsafe {
        let _ = RemovePropW(h, DAU);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = GetWindowPlacement(h, &mut p);
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let (iconic, zoom) = (IsIconic(h).as_bool(), IsZoomed(h).as_bool());
        // Bị thu nhỏ thêm lần nữa lúc đang ở ngoài: cỡ thật nằm trong chỗ Windows nhớ.
        let (rong, cao) = if iconic { (p.rcNormalPosition.right - p.rcNormalPosition.left, p.rcNormalPosition.bottom - p.rcNormalPosition.top) } else { (r.right - r.left, r.bottom - r.top) };
        // Màn hình cũ vừa bị rút ra.
        if MonitorFromRect(&RECT { left: x, top: y, right: x + rong, bottom: y + cao }, MONITOR_DEFAULTTONULL).is_invalid() {
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut m);
            (x, y) = (m.rcWork.left, m.rcWork.top);
        }
        if nho || iconic {
            let to = zoom || iconic && p.flags.contains(WPF_RESTORETOMAXIMIZED);
            if !to {
                p.rcNormalPosition = RECT { left: x, top: y, right: x + rong, bottom: y + cao };
            }
            p.flags = WPF_ASYNCWINDOWPLACEMENT | if to { WPF_RESTORETOMAXIMIZED } else { Default::default() };
            p.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
            let _ = SetWindowPlacement(h, &p);
        } else {
            let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        hieu_ung(h, false);
    }
}

/// Trả mọi cửa sổ còn sót: lúc app mở, tắt, hoặc vừa tắt ngang.
pub fn tra_het() {
    extern "system" fn moi(h: HWND, _: LPARAM) -> BOOL {
        tra(h, true);
        BOOL(1)
    }
    let _ = unsafe { EnumWindows(Some(moi), LPARAM(0)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goi_giu_du_so_am() {
        for p in [(0, 0), (-8, -8), (-2560, 1400), (5120, -1080)] {
            assert_eq!(mo_goi(goi(p.0, p.1)), Some(p));
        }
        assert_eq!((mo_goi(0), mo_goi(1)), (None, None));
    }

    fn cho(h: HWND) -> RECT {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r) }.unwrap();
        r
    }

    /// Các lệnh trả về là lệnh chờ, chạy khi cửa sổ xử lý tin.
    fn chay_tin() {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
    }

    #[test]
    fn ra_ngoai_roi_ve_dung_cho() {
        unsafe {
            for to in [false, true] {
                let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("STATIC"), w!("thu"), WS_OVERLAPPEDWINDOW, 120, 90, 300, 200, None, None, None, None).unwrap();
                let _ = ShowWindow(h, if to { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE });
                let r = cho(h);
                tra(h, true);
                assert!(!IsIconic(h).as_bool(), "chua dua ra thi khong dung toi");

                let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
                assert!(dua_ra(h) && !IsIconic(h).as_bool() && IsZoomed(h).as_bool() == to);
                assert_eq!((cho(h).left, cho(h).top), (r.left, DUOI));
                tra(h, false);
                chay_tin();
                assert_eq!(cho(h), r, "mo lai, to = {to}");

                // Lần này bị thu nhỏ thêm một lần lúc đang ở ngoài.
                for lan in 1..=2 {
                    let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
                    assert!(dua_ra(h));
                    if lan == 2 {
                        let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
                        assert!(dua_ra(h));
                        let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
                    }
                    tra(h, true);
                    chay_tin();
                    assert!(IsIconic(h).as_bool());
                    let _ = ShowWindow(h, SW_RESTORE);
                    assert_eq!((cho(h), IsZoomed(h).as_bool()), (r, to), "thu nho roi mo, lan {lan}");
                }
                let _ = DestroyWindow(h);
            }
        }
    }
}
