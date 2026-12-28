//! Ô gõ chữ nằm trên một bảng của app: ô chuẩn của Windows, nên bộ gõ tiếng Việt, chọn, chép và dán đều chạy như mọi nơi.
//! Bảng của app là cửa sổ trong suốt nên không chứa được ô này, nó phải là một cửa sổ riêng đứng đè lên.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_LINESCROLL, EM_SETLIMITTEXT, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::mau::{Bang, Mau};

/// Gửi cho bảng chủ, `WPARAM` là một trong các mã dưới đây.
pub const TIN_GO: u32 = WM_APP + 21;
pub const DOI: usize = 0;
/// Enter ở ô một dòng, Ctrl+Enter ở ô nhiều dòng.
pub const XONG: usize = 1;
pub const THOI: usize = 2;
/// Tab và Shift+Tab: sang nút kế, nút trước.
pub const SAU: usize = 3;
pub const TRUOC: usize = 4;
/// Người dùng sang cửa sổ khác.
pub const ROI: usize = 5;

const LOP: PCWSTR = w!("ThanhRieng.OGo");
static CU: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    /// Màu chữ, màu nền và cọ nền của ô đang mở.
    static MAU: Cell<(COLORREF, COLORREF, isize)> = const { Cell::new((COLORREF(0), COLORREF(0), 0)) };
}

pub struct OGo {
    khung: HWND,
    o: HWND,
    pub vung: RECT,
    pub nhieu: bool,
    phong: HFONT,
    co: HBRUSH,
}

fn mau(m: Mau) -> COLORREF {
    let [r, g, b] = m.rgb().map(|v| v as u32);
    COLORREF(r | g << 8 | b << 16)
}

impl OGo {
    /// `vung` là chỗ chữ nằm, theo điểm ảnh màn hình; phần nền và viền quanh nó do bảng chủ vẽ.
    pub fn mo(chu_so: HWND, vung: RECT, nhieu: bool, chu: &str, m: &Bang, ti_le: f32) -> Option<OGo> {
        unsafe {
            let may: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(tin_khung), hInstance: may, lpszClassName: LOP, ..Default::default() });
            let (rong, cao) = (vung.right - vung.left, vung.bottom - vung.top);
            let khung = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, LOP, w!("Ô gõ chữ"), WS_POPUP, vung.left, vung.top, rong, cao, Some(chu_so), None, Some(may), None).ok()?;
            let co = CreateSolidBrush(mau(m.nen2));
            MAU.set((mau(m.chu), mau(m.nen2), co.0 as isize));
            let kieu = if nhieu { ES_MULTILINE | ES_AUTOVSCROLL } else { ES_AUTOHSCROLL } as u32;
            let Ok(o) = CreateWindowExW(Default::default(), w!("EDIT"), None, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(kieu), 0, 0, rong, cao, Some(khung), None, Some(may), None) else {
                let _ = DestroyWindow(khung);
                let _ = DeleteObject(co.into());
                return None;
            };
            let phong = CreateFontW(-(14.0 * ti_le).round() as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            SendMessageW(o, WM_SETFONT, Some(WPARAM(phong.0 as usize)), Some(LPARAM(0)));
            SendMessageW(o, EM_SETLIMITTEXT, Some(WPARAM(1_000_000)), Some(LPARAM(0)));
            CU.store(SetWindowLongPtrW(o, GWLP_WNDPROC, tin_o as *const () as isize), Relaxed);
            let g = OGo { khung, o, vung, nhieu, phong, co };
            g.dat(chu);
            Some(g)
        }
    }

    /// Hiện ra và nhận bàn phím.
    pub fn vao(&self) {
        unsafe {
            let _ = ShowWindow(self.khung, SW_SHOW);
            let _ = SetForegroundWindow(self.khung);
            let _ = SetFocus(Some(self.o));
        }
    }

    pub fn dat(&self, chu: &str) {
        let _ = unsafe { SetWindowTextW(self.o, &HSTRING::from(chu.replace('\n', "\r\n"))) };
        let cuoi = chu.encode_utf16().count() + chu.matches('\n').count();
        unsafe { SendMessageW(self.o, EM_SETSEL, Some(WPARAM(cuoi)), Some(LPARAM(cuoi as isize))) };
    }

    pub fn chu(&self) -> String {
        unsafe {
            let mut b = vec![0u16; GetWindowTextLengthW(self.o) as usize + 1];
            let n = GetWindowTextW(self.o, &mut b) as usize;
            String::from_utf16_lossy(&b[..n]).replace("\r\n", "\n")
        }
    }
}

impl Drop for OGo {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.khung);
            let _ = DeleteObject(self.phong.into());
            let _ = DeleteObject(self.co.into());
        }
    }
}

fn bao(khung: HWND, ma: usize) {
    if let Ok(chu) = unsafe { GetWindow(khung, GW_OWNER) } {
        let _ = unsafe { PostMessageW(Some(chu), TIN_GO, WPARAM(ma), LPARAM(0)) };
    }
}

extern "system" fn tin_khung(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match tin {
        WM_CTLCOLOREDIT => {
            let (chu, nen, co) = MAU.get();
            let dc = HDC(wp.0 as *mut _);
            unsafe {
                SetTextColor(dc, chu);
                SetBkColor(dc, nen);
            }
            return LRESULT(co);
        }
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => bao(h, DOI),
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE && Some(HWND(lp.0 as *mut _)) != unsafe { GetWindow(h, GW_OWNER) }.ok() => bao(h, ROI),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn tin_o(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xuong = |v: VIRTUAL_KEY| unsafe { GetKeyState(v.0 as i32) } < 0;
    let nhieu = unsafe { GetWindowLongW(h, GWL_STYLE) } & ES_MULTILINE != 0;
    let khung = || unsafe { GetParent(h) }.unwrap_or_default();
    match tin {
        WM_KEYDOWN => {
            let ma = match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => THOI,
                VK_RETURN if !nhieu || xuong(VK_CONTROL) => XONG,
                VK_TAB => if xuong(VK_SHIFT) { TRUOC } else { SAU },
                _ => return chuyen(h, tin, wp, lp),
            };
            // Giữ phím lâu cũng chỉ tính một lần.
            if ma > THOI || lp.0 >> 30 & 1 == 0 {
                bao(khung(), ma);
            }
        }
        // Các phím vừa xử lý ở trên: ô chuẩn sẽ kêu bíp hay chèn thêm dấu cách.
        WM_CHAR if matches!(wp.0, 9 | 10 | 27) || wp.0 == 13 && !nhieu => {}
        // Ctrl+A.
        WM_CHAR if wp.0 == 1 => _ = unsafe { SendMessageW(h, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) },
        WM_MOUSEWHEEL if nhieu => _ = unsafe { SendMessageW(h, EM_LINESCROLL, Some(WPARAM(0)), Some(LPARAM(if (wp.0 >> 16) as i16 > 0 { -3 } else { 3 }))) },
        _ => return chuyen(h, tin, wp, lp),
    }
    LRESULT(0)
}

fn chuyen(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cu: WNDPROC = unsafe { std::mem::transmute(CU.load(Relaxed)) };
    unsafe { CallWindowProcW(cu, h, tin, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;

    #[test]
    fn chu_vao_ra_nguyen_ven() {
        let m = CaiDat::default().bang();
        for (nhieu, chu) in [(false, "6 giờ chiều gọi mẹ"), (true, "Đi chợ:\n- cá lóc\n\n- rau 🍅")] {
            let g = OGo::mo(HWND::default(), RECT { left: -900, top: -900, right: -600, bottom: -800 }, nhieu, chu, &m, 1.0).unwrap();
            assert_eq!(g.chu(), chu);
            unsafe {
                SendMessageW(g.o, WM_CHAR, Some(WPARAM('đ' as usize)), Some(LPARAM(1)));
                assert_eq!(g.chu(), format!("{chu}đ"), "con tro o cuoi chu");
                SendMessageW(g.o, WM_CHAR, Some(WPARAM(1)), Some(LPARAM(1)));
                SendMessageW(g.o, WM_CHAR, Some(WPARAM('x' as usize)), Some(LPARAM(1)));
            }
            assert_eq!(g.chu(), "x", "Ctrl+A chon het");
        }
    }
}
