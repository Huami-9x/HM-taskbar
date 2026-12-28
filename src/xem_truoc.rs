//! Rê chuột vào nút app trên thanh thì hiện ảnh sống của từng cửa sổ, bấm để mở, X để đóng.
//! Ảnh do Windows (DWM) vẽ thẳng lên cửa sổ này, app không chụp gì cả.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

use crate::cai_dat::BoCuc;
use crate::hinh::Anh;
use crate::ung_dung::{self, HINH};
use crate::ve::{Can, Khung, Net, O, o, tim};
use crate::{App, app, diem, theo_doi_chuot};

const HEN_DONG: usize = 1;
/// Đủ để chuột đi từ nút app lên tới ảnh.
const CHO: u32 = 300;
const THE: f32 = 208.0;
const CAO: f32 = 176.0;
const LE: f32 = 8.0;
/// Chỗ của ảnh trong một thẻ.
const ANH: (f32, f32) = (THE - 16.0, CAO - 44.0 - 2.0 * LE);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Nut {
    Mo(usize),
    Dong(usize),
}

pub struct Xem {
    pub h: HWND,
    pub mo: bool,
    khoa: String,
    /// Cửa sổ, tên, và có đang thu nhỏ không.
    ds: Vec<(isize, String, bool)>,
    anh: Vec<isize>,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
}

fn the(i: usize) -> O {
    o(LE + i as f32 * THE, LE, THE, CAO - 2.0 * LE)
}

/// Ảnh cỡ `(rong, cao)` nằm giữa `r`, giữ đúng tỉ lệ và không phóng to.
fn vua(r: O, (rong, cao): (f32, f32)) -> O {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let t = (w / rong.max(1.0)).min(h / cao.max(1.0)).min(1.0);
    o(r.left + (w - rong * t) / 2.0, r.top + (h - cao * t) / 2.0, rong * t, cao * t)
}

fn ve(k: &mut Khung<Nut>, b: BoCuc, ds: &[(isize, String, bool)], hinh: Option<&Anh>) {
    let (goc, bo) = if b == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 18.0) };
    let m = k.m;
    let nen = o(0.0, 0.0, ds.len() as f32 * THE + 2.0 * LE, CAO);
    k.v.dac(nen, goc, m.nen);
    k.v.vien(nen, goc, 1.0, m.vien);
    for (i, (_, ten, nho)) in ds.iter().enumerate() {
        let r = the(i);
        let x = o(r.right - 44.0, r.top, 44.0, 44.0);
        k.nut.push((x, Nut::Dong(i)));
        if matches!(k.re, Some(Nut::Mo(j) | Nut::Dong(j)) if i == j) {
            k.v.dac(r, bo, m.nen2);
        }
        k.nut.push((r, Nut::Mo(i)));
        if k.re == Some(Nut::Dong(i)) {
            k.v.dac(o(x.left + 6.0, x.top + 6.0, 32.0, 32.0), bo.min(16.0), m.nen2.pha(m.chu, 0.15));
        }
        k.v.hinh('\u{E711}', x, 11.0, m.chu);
        let icon = o(r.left + 10.0, r.top + 13.0, 18.0, 18.0);
        if let Some(a) = hinh {
            k.v.anh(a, icon);
        }
        k.v.chu_gon(ten, o(r.left + 36.0, r.top, THE - 36.0 - 46.0, 44.0), 13.0, Net::Thuong, false, m.chu);
        if *nho {
            let c = o(r.left, r.top + 44.0, THE, ANH.1);
            if let Some(a) = hinh {
                k.v.anh(a, o((c.left + c.right) / 2.0 - 18.0, c.top + 22.0, 36.0, 36.0));
            }
            k.v.chu("Đang thu nhỏ", o(c.left, c.top + 68.0, THE, 20.0), 13.0, Net::Thuong, Can::Giua, m.phu);
        }
    }
}

impl Xem {
    pub fn moi(h: HWND) -> Xem {
        Xem { h, mo: false, khoa: String::new(), ds: Vec::new(), anh: Vec::new(), nut: Vec::new(), re: None }
    }

    fn bo_anh(&mut self) {
        for a in self.anh.drain(..) {
            let _ = unsafe { DwmUnregisterThumbnail(a) };
        }
    }

    fn hen_dong(&self, co: bool) {
        unsafe {
            if co { _ = SetTimer(Some(self.h), HEN_DONG, CHO, None) } else { _ = KillTimer(Some(self.h), HEN_DONG) }
        }
    }
}

impl App {
    /// Hiện ảnh các cửa sổ của nút app thứ `i`. Trả về `false` khi không có gì để xem, hay nhiều quá không đủ chỗ.
    pub fn mo_xem(&mut self, i: usize) -> bool {
        let so = self.nhom.get(i).map_or(0, |n| n.cua_so.len());
        if so == 0 || (so as f32 * THE + 2.0 * LE + 16.0) * self.ti_le > (self.vung.right - self.vung.left) as f32 {
            self.dong_xem();
            return false;
        }
        let khoa = self.nhom[i].khoa.clone();
        if !self.xem.mo || self.xem.khoa != khoa {
            (self.xem.khoa, self.xem.re, self.xem.ds) = (khoa, None, Vec::new());
        }
        self.xem.mo = true;
        self.xem.hen_dong(false);
        self.ve_xem();
        true
    }

    pub fn dong_xem(&mut self) {
        if std::mem::take(&mut self.xem.mo) {
            self.xem.hen_dong(false);
            let _ = unsafe { ShowWindow(self.xem.h, SW_HIDE) };
            self.xem.bo_anh();
        }
    }

    /// Chuột vừa sang chỗ khác trên thanh: tới nút app khác thì đổi ảnh ngay, rời hẳn thì chờ một chút rồi đóng.
    pub fn chuyen_xem(&mut self, app_khac: bool) {
        if self.xem.mo {
            if app_khac { self.hien_goi_y() } else { self.xem.hen_dong(true) }
        }
    }

    /// Gọi khi vừa mở, và mỗi giây trong lúc đang mở: cửa sổ có thể vừa đóng, vừa mở hay đổi tên.
    pub fn ve_xem(&mut self) {
        if !self.xem.mo {
            return;
        }
        let Some((i, n)) = self.nhom.iter().enumerate().find(|n| n.1.khoa == self.xem.khoa).filter(|n| !n.1.cua_so.is_empty()) else { return self.dong_xem() };
        let Some(nut) = self.cho_nut(crate::thanh::Nut::App(i as _)) else { return self.dong_xem() };
        let ds: Vec<_> = n.cua_so.iter().map(|h| (*h, self.ten_cua_so(*h).filter(|t| !t.is_empty()).unwrap_or(n.ten.clone()), unsafe { IsIconic(HWND(*h as *mut _)) }.as_bool())).collect();
        if ds != self.xem.ds {
            self.xem.ds = ds;
            self.xem.bo_anh();
            let r = self.ve_khung_xem((nut.left + nut.right) / 2);
            for (i, (h, _, nho)) in self.xem.ds.iter().enumerate() {
                let Ok(a) = (if *nho { continue } else { unsafe { DwmRegisterThumbnail(self.xem.h, HWND(*h as *mut _)) } }) else { continue };
                let co = unsafe { DwmQueryThumbnailSourceSize(a) }.unwrap_or_default();
                let c = the(i);
                let c = vua(o(c.left + 8.0, c.top + 44.0, ANH.0, ANH.1), (co.cx as f32 / self.ti_le, co.cy as f32 / self.ti_le));
                let px = |v: f32| (v * self.ti_le).round() as i32;
                let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY, rcDestination: RECT { left: px(c.left), top: px(c.top), right: px(c.right), bottom: px(c.bottom) }, opacity: 255, fVisible: BOOL(1), ..Default::default() };
                let _ = unsafe { DwmUpdateThumbnailProperties(a, &p) };
                self.xem.anh.push(a);
            }
            if r && !unsafe { IsWindowVisible(self.xem.h) }.as_bool() {
                let _ = unsafe { SetWindowPos(self.xem.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            }
        }
    }

    fn ve_khung_xem(&mut self, tam: i32) -> bool {
        let x = &self.xem;
        let r = self.tren_thanh(tam, x.ds.len() as f32 * THE + 2.0 * LE, CAO);
        let hinh = HINH.lock().unwrap().get(&x.khoa).cloned();
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(x.h, r, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), x.re, None);
            ve(&mut k, self.c.bo_cuc, &x.ds, hinh.as_deref());
            nut = k.nut;
        });
        self.xem.nut = nut;
        let duoc = xong.is_ok();
        self.bo_ve_hong(xong);
        duoc
    }
}

pub extern "system" fn tin_xem(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cho = |a: &App| {
        let (x, y) = diem(lp, a.ti_le);
        tim(&a.xem.nut, x, y)
    };
    let re = |a: &mut App, n| {
        if a.xem.re != n {
            a.xem.re = n;
            let mut r = RECT::default();
            let _ = unsafe { GetWindowRect(h, &mut r) };
            a.ve_khung_xem((r.left + r.right) / 2);
        }
    };
    match tin {
        WM_TIMER => _ = app(App::dong_xem),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                a.xem.hen_dong(false);
                let n = cho(a);
                re(a, n);
            });
        }
        WM_MOUSELEAVE => {
            app(|a| {
                re(a, None);
                a.xem.hen_dong(true);
            });
        }
        WM_LBUTTONUP => {
            let viec = app(|a| {
                let n = cho(a)?;
                let (Nut::Mo(i) | Nut::Dong(i)) = n;
                let c = a.xem.ds.get(i)?.0;
                if n == Nut::Mo(i) {
                    a.dong_xem();
                }
                Some((n == Nut::Mo(i), c))
            });
            match viec.flatten() {
                Some((true, c)) => ung_dung::dua_len(c),
                // Đóng xong thì Windows báo, thanh cập nhật và ảnh tự bớt đi.
                Some((false, c)) => ung_dung::dong(c),
                None => {}
            }
        }
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::ve::Ve;

    #[test]
    fn nut_va_anh_nam_dung_cho() {
        let v = Ve::mo().unwrap();
        let ds: Vec<_> = (0..3).map(|i| (i, "Tên cửa sổ rất dài dòng không vừa một hàng".to_string(), i == 1)).collect();
        let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
        ve(&mut k, BoCuc::BaCum, &ds, None);
        assert_eq!(k.nut.len(), 6);
        for (i, (r, n)) in k.nut.iter().enumerate() {
            assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && r.left >= 0.0 && r.right <= 3.0 * THE + 2.0 * LE && r.bottom <= CAO, "{n:?}");
            let khac = |q: &O| r.right <= q.left || q.right <= r.left;
            assert!(k.nut[i + 1..].iter().all(|(q, b)| khac(q) || matches!((n, b), (Nut::Dong(x), Nut::Mo(y)) if x == y)), "{n:?} de len nut khac");
        }
        let r = o(10.0, 20.0, 192.0, 116.0);
        for co in [(1920.0, 1080.0), (400.0, 1200.0), (100.0, 50.0), (0.0, 0.0)] {
            let a = vua(r, co);
            assert!(a.left >= r.left - 0.01 && a.right <= r.right + 0.01 && a.top >= r.top - 0.01 && a.bottom <= r.bottom + 0.01, "{co:?}");
            assert!(co.1 == 0.0 || ((a.right - a.left) / (a.bottom - a.top) - co.0 / co.1).abs() < 0.01, "{co:?} meo hinh");
        }
    }
}
