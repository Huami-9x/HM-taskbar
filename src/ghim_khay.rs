//! Kéo icon trong khay ra thanh, xếp lại thứ tự trên thanh, hay kéo về khay, như taskbar Windows.

use std::sync::Arc;

use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::cai_dat::Phan;
use crate::hinh::Anh;
use crate::khay::{self, Icon};
use crate::thanh::{self, Nut};
use crate::ve::{Khung, tim};
use crate::{App, app, diem};

/// Icon hay nút app đang được nắm; `dang` là chuột đã đi đủ xa để coi là kéo chứ không phải bấm.
pub struct Keo {
    /// Icon khay đang kéo; `None` là đang kéo một nút app đã ghim (đổi chỗ trong `ghim_thanh`).
    icon: Option<Icon>,
    hinh: Option<Arc<Anh>>,
    khoa: String,
    tu: POINT,
    dang: bool,
}

/// Đưa `khoa` tới ngay trước `truoc`; không có `truoc` thì nằm cuối.
fn xep(ds: &mut Vec<String>, khoa: &str, truoc: Option<&str>) {
    ds.retain(|k| k != khoa);
    let i = truoc.and_then(|t| ds.iter().position(|k| k == t)).unwrap_or(ds.len());
    ds.insert(i, khoa.into());
}

impl App {
    /// Hình của những icon đã kéo ra thanh, theo thứ tự người dùng xếp. App chưa chạy thì không có icon.
    pub fn hinh_ngoai(&mut self) -> Vec<Option<Arc<Anh>>> {
        self.ngoai.clear();
        if !self.c.khay_ngoai.is_empty() && self.c.hien(Phan::Khay) {
            let ds: Vec<_> = khay::hien().into_iter().map(|k| (k.khoa(), k)).collect();
            self.ngoai = self.c.khay_ngoai.iter().flat_map(|t| ds.iter().filter(move |k| k.0 == *t).cloned()).collect();
        }
        self.ngoai.iter().map(|k| k.1.hinh.clone()).collect()
    }

    /// Icon nằm dưới chuột, trên thanh hay trong khay.
    pub fn icon_o(&self, h: HWND, lp: LPARAM) -> Option<Icon> {
        let (x, y) = diem(lp, self.ti_le);
        if h == self.thanh {
            let Nut::Icon(i) = tim(&self.nut, x, y)? else { return None };
            Some(self.ngoai.get(i as usize)?.1.clone())
        } else {
            self.icon.get(tim(&self.nut_khay, x, y)?).cloned()
        }
    }

    /// Nút app đã ghim nằm dưới chuột trên thanh: `(muc, hình)` để kéo đổi chỗ.
    pub fn app_ghim_o(&self, h: HWND, lp: LPARAM) -> Option<(String, Option<Arc<Anh>>)> {
        if h != self.thanh {
            return None;
        }
        let (x, y) = diem(lp, self.ti_le);
        let Nut::App(i) = tim(&self.nut, x, y)? else { return None };
        let n = self.nhom.get(i as usize).filter(|n| n.ghim)?;
        Some((n.muc.clone(), self.d.app.get(i as usize).and_then(|a| a.hinh.clone())))
    }

    /// Những icon thật sự có chỗ trên thanh.
    pub fn icon_tren_thanh(&self) -> &[(String, Icon)] {
        &self.ngoai[..self.nut.iter().filter(|n| matches!(n.1, Nut::Icon(_))).count().min(self.ngoai.len())]
    }

    /// Thả ở đây thì icon nằm trước icon nào trên thanh; `None` là không ở trên thanh, hay ở ngay nút mở khay.
    fn cho_tha(&self, p: POINT, khoa: &str) -> Option<Option<String>> {
        let v = self.vung;
        let (x, y) = ((p.x - v.left) as f32 / self.ti_le, (p.y - v.top) as f32 / self.ti_le);
        if !(v.left..v.right).contains(&p.x) || !(v.top..v.bottom).contains(&p.y) || tim(&self.nut, x, y) == Some(Nut::Khay) {
            return None;
        }
        let sau = self.nut.iter().filter_map(|(r, n)| match n {
            Nut::Icon(i) if x < (r.left + r.right) / 2.0 => self.ngoai.get(*i as usize).map(|k| (i, &k.0)),
            _ => None,
        });
        Some(sau.filter(|k| k.1 != khoa).min().map(|k| k.1.clone()))
    }

    /// Thả nút app đã ghim ở đây thì nằm trước app ghim nào; `None` là cuối danh sách ghim.
    fn cho_tha_app(&self, p: POINT, khoa: &str) -> Option<String> {
        let x = (p.x - self.vung.left) as f32 / self.ti_le;
        self.nut.iter().find_map(|(r, n)| match n {
            Nut::App(i) if x < (r.left + r.right) / 2.0 => {
                let g = self.nhom.get(*i as usize)?;
                (g.ghim && g.muc != khoa).then(|| g.muc.clone())
            }
            _ => None,
        })
    }

    /// Chuột đang nắm một icon và vừa tới `p`.
    fn re_keo(&mut self, p: POINT) -> bool {
        let Some(k) = &mut self.keo else { return false };
        let xa = (8.0 * self.ti_le) as i32;
        if !k.dang && (p.x - k.tu.x).abs() < xa && (p.y - k.tu.y).abs() < xa {
            return true;
        }
        let vua = !std::mem::replace(&mut k.dang, true);
        let (hinh, khoa, la_app) = (k.hinh.clone(), k.khoa.clone(), k.icon.is_none());
        if vua {
            self.hen_goi_y(false);
        }
        if la_app {
            // Nút app đã ghim: cho chính icon bay theo con trỏ bằng cách vẽ lại thanh.
            let i = self.nhom.iter().position(|n| n.muc == khoa);
            let x = (p.x - self.vung.left) as f32 / self.ti_le;
            self.keo_ve = i.map(|i| (i, x));
            self.ve_thanh();
            return true;
        }
        let da = self.c.khay_ngoai.contains(&khoa);
        let t = match self.cho_tha(p, &khoa) {
            Some(_) if da => "Thả vào đây",
            Some(_) => "Thả để đưa ra thanh",
            None if da => "Thả để cất vào khay",
            None => "Kéo xuống thanh",
        };
        self.ve_nhan_keo(p, &hinh, t);
        true
    }

    /// Hình và lời nhắc đi theo chuột lúc đang kéo.
    pub fn ve_nhan_keo(&mut self, p: POINT, hinh: &Option<Arc<Anh>>, t: &str) {
        let rong = thanh::rong_keo(&self.v, t);
        let co = |v: f32| (v * self.ti_le).ceil() as i32;
        let x = (p.x + co(8.0)).min(self.vung.right - co(rong));
        let r = RECT { left: x, top: p.y - co(52.0), right: x + co(rong), bottom: p.y - co(52.0) + co(44.0) };
        let _ = self.v.len_cua_so(self.goi_y, r, self.ti_le, |v| thanh::ve_keo(&Khung::moi(v, self.c.bang(), None, None), hinh, t, rong));
        let _ = unsafe { SetWindowPos(self.goi_y, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    pub fn thoi_keo(&mut self) {
        if self.keo.take().is_some_and(|k| k.dang) {
            let _ = unsafe { ShowWindow(self.goi_y, SW_HIDE) };
            if self.keo_ve.take().is_some() {
                self.ve_thanh();
            }
        }
    }

    fn tha(&mut self, k: Keo, p: POINT) {
        let _ = unsafe { ShowWindow(self.goi_y, SW_HIDE) };
        // Lúc kéo thì cửa sổ không được báo chuột đã rời nút, mà các nút sắp đổi chỗ.
        (self.re, self.re_khay) = (None, None);
        if k.icon.is_none() {
            // Nút app đã ghim: đổi thứ tự trong danh sách ghim; thôi bay theo, vẽ lại thanh.
            self.keo_ve = None;
            let truoc = self.cho_tha_app(p, &k.khoa);
            self.sua_ghim(|ds| xep(ds, &k.khoa, truoc.as_deref()));
            self.ve_thanh();
            return;
        }
        let cho = self.cho_tha(p, &k.khoa);
        self.doi(|c| match cho {
            Some(truoc) => xep(&mut c.khay_ngoai, &k.khoa, truoc.as_deref()),
            None => c.khay_ngoai.retain(|x| *x != k.khoa),
        });
        if unsafe { IsWindowVisible(self.khay) }.as_bool() {
            self.ve_khay();
        }
    }
}

/// Tin chuột trái của thanh và của khay. Trả về true là đã lo xong, nơi gọi không làm gì nữa.
pub fn chuot(h: HWND, tin: u32, lp: LPARAM) -> bool {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    match tin {
        WM_LBUTTONDOWN => app(|a| {
            let keo = if let Some(icon) = a.icon_o(h, lp) {
                Keo { hinh: icon.hinh.clone(), khoa: icon.khoa(), icon: Some(icon), tu: p, dang: false }
            } else if let Some((muc, hinh)) = a.app_ghim_o(h, lp) {
                Keo { icon: None, hinh, khoa: muc, tu: p, dang: false }
            } else {
                return false;
            };
            a.keo = Some(keo);
            unsafe { SetCapture(h) };
            true
        }) == Some(true),
        WM_MOUSEMOVE => app(|a| a.re_keo(p)) == Some(true),
        WM_LBUTTONUP => {
            let Some(k) = app(|a| a.keo.take()).flatten() else { return false };
            let _ = unsafe { ReleaseCapture() };
            if k.dang {
                app(|a| a.tha(k, p));
                true
            } else if let Some(icon) = k.icon {
                app(|a| a.hen_goi_y(false));
                // Tới giờ mới chắc là bấm chứ không phải kéo, nên giờ mới báo cho app của icon.
                for t in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    khay::bam(icon.ma, t, p.x, p.y);
                }
                true
            } else {
                // Nút app chỉ bấm chứ không kéo: để thanh xử lý bấm (mở/chuyển cửa sổ) như thường.
                false
            }
        }
        // Cửa sổ khác giành mất chuột: coi như không kéo nữa.
        WM_CAPTURECHANGED => {
            app(App::thoi_keo);
            false
        }
        _ => false,
    }
}

#[test]
fn xep_thu_tu() {
    let mut ds = vec!["a".to_string(), "b".into(), "tat|1".into(), "c".into()];
    xep(&mut ds, "moi", Some("b"));
    assert_eq!(ds, ["a", "moi", "b", "tat|1", "c"]);
    xep(&mut ds, "a", Some("c"));
    assert_eq!(ds, ["moi", "b", "tat|1", "a", "c"], "icon cua app chua chay van giu cho");
    xep(&mut ds, "moi", None);
    xep(&mut ds, "la", Some("khong co"));
    assert_eq!(ds, ["b", "tat|1", "a", "c", "moi", "la"]);
}
