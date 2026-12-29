//! Cửa sổ video nổi: bấm cụm nhạc trên thanh thì hiện hình sống của cửa sổ đang phát, bấm lại thì tắt.
//! Hình do Windows (DWM) vẽ thẳng lên cửa sổ này, app không chụp gì cả.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

use crate::hinh::Anh;
use crate::mau::{Bang, chu_tren};
use crate::ngoai_man;
use crate::nhac::NHAC;
use crate::thanh::Nut;
use crate::ung_dung::{self, la_trinh_duyet};
use crate::ve::{Can, Net, Ve, o};
use crate::vung_video::{VUNG, cho_cua_so};
use crate::{App, app, man_hinh, theo_doi_chuot, toi_app};

/// Đúng tên khung xem trước của taskbar Windows: thấy khung này đang hiện thì Chrome, Edge và Firefox vẫn vẽ tiếp
/// khi bị cửa sổ khác che kín. Tên khác thì hình đứng im.
pub const LOP: PCWSTR = w!("TaskListThumbnailWnd");
/// Hết nhạc bao lâu thì tự tắt.
const HET: Duration = Duration::from_secs(30);
/// Trình duyệt đổi tên cửa sổ và báo tên bài không cùng lúc.
const LECH: Duration = Duration::from_secs(3);
const VIEN: f32 = 3.0;
const NUT: f32 = 36.0;
const NHO: f32 = 240.0;
const VUA: f32 = 420.0;
/// Bốn góc rộng từng này thì kéo để đổi cỡ.
const GOC: f32 = 22.0;

/// Theo xem thẻ đang phát còn nằm ở trước trong trình duyệt không.
#[derive(Default, Debug, PartialEq)]
struct Theo {
    /// Bài gần nhất trùng với tên một cửa sổ, và cửa sổ đó.
    bai: String,
    cs: isize,
    khuat: bool,
    lech: Option<Instant>,
}

impl Theo {
    /// `khop` là cửa sổ đang mang tên bài. Có trang không bao giờ ghi tên bài lên cửa sổ, nên chỉ khi đã từng khớp
    /// mà nay hết khớp mới coi là người dùng sang thẻ khác. Đang dừng thì có trang tự đổi tên, không tính.
    fn xem(&mut self, bai: &str, khop: Option<isize>, dang: bool, nay: Instant) {
        if let Some(cs) = khop {
            *self = Theo { bai: bai.into(), cs, khuat: false, lech: None };
        } else if self.bai != bai || !dang {
            self.lech = None;
        } else if nay.duration_since(*self.lech.get_or_insert(nay)) >= LECH {
            self.khuat = true;
        }
    }
}

struct Keo {
    tu: POINT,
    r: RECT,
    /// Đang nắm góc nào: bên phải không, bên dưới không. Trống là dời cả cửa sổ.
    goc: Option<(bool, bool)>,
    dang: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Hien {
    r: RECT,
    cs: isize,
    co: (i32, i32),
    cat: Option<RECT>,
    loi: Option<[&'static str; 2]>,
    bia: Option<Arc<Anh>>,
}

pub struct VideoNoi {
    h: HWND,
    nut: HWND,
    mo: bool,
    het: Option<Instant>,
    theo: Theo,
    hien: Option<Hien>,
    anh: isize,
    /// Ngang chia dọc của hình gần nhất.
    ti_so: f32,
    re: bool,
    re_nut: bool,
    keo: Option<Keo>,
    vung: Sender<isize>,
    /// Cửa sổ và bài đã nhờ dò vùng video.
    dang_do: (isize, String),
    /// Cửa sổ đang để ngoài màn hình cho hình chạy tiếp, và nó đã thôi là cửa sổ đang dùng chưa.
    ngoai: Option<(isize, bool)>,
}

fn co(r: RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}

/// Chỗ của cửa sổ nổi từ tâm và cạnh dài, luôn nằm trọn trong `v`.
fn khung([x, y, canh]: [i32; 3], ti_so: f32, v: RECT, nho: f32) -> RECT {
    let (rv, cv) = co(v);
    let canh = (canh as f32).max(nho);
    let (rong, cao) = if ti_so >= 1.0 { (canh, canh / ti_so) } else { (canh * ti_so, canh) };
    let t = (rv as f32 / rong).min(cv as f32 / cao).min(1.0);
    let (rong, cao) = ((rong * t).round() as i32, (cao * t).round() as i32);
    let x = (x - rong / 2).min(v.right - rong).max(v.left);
    let y = (y - cao / 2).min(v.bottom - cao).max(v.top);
    RECT { left: x, top: y, right: x + rong, bottom: y + cao }
}

/// Kéo một góc đi `(dx, dy)`: góc đối diện đứng yên, giữ tỉ lệ, không ra khỏi `v`.
fn doi_co(r: RECT, (phai, duoi): (bool, bool), (dx, dy): (i32, i32), v: RECT, nho: f32) -> RECT {
    let (rong, cao) = co(r);
    let t = rong as f32 / cao.max(1) as f32;
    let muon = ((rong + if phai { dx } else { -dx }) as f32).max((cao + if duoi { dy } else { -dy }) as f32 * t);
    let cho = (if phai { v.right - r.left } else { r.right - v.left }) as f32;
    let cho = cho.min((if duoi { v.bottom - r.top } else { r.bottom - v.top }) as f32 * t);
    let rong = muon.max(if t >= 1.0 { nho } else { nho * t }).min(cho);
    let (rong, cao) = (rong.round() as i32, (rong / t).round() as i32);
    let (left, top) = (if phai { r.left } else { r.right - rong }, if duoi { r.top } else { r.bottom - cao });
    RECT { left, top, right: left + rong, bottom: top + cao }
}

/// Hình cỡ `hinh` nằm giữa `r`, giữ tỉ lệ.
fn vua(r: RECT, hinh: (i32, i32)) -> RECT {
    let (rong, cao) = co(r);
    let t = (rong as f32 / hinh.0.max(1) as f32).min(cao as f32 / hinh.1.max(1) as f32);
    let (a, b) = ((hinh.0 as f32 * t).round() as i32, (hinh.1 as f32 * t).round() as i32);
    // Lệch chừng này là do trừ viền: lấp kín, mắt không thấy méo.
    if a * 100 >= rong * 96 && b * 100 >= cao * 96 {
        return r;
    }
    let (x, y) = (r.left + (rong - a) / 2, r.top + (cao - b) / 2);
    RECT { left: x, top: y, right: x + a, bottom: y + b }
}

fn ve(v: &Ve, m: &Bang, (rong, cao): (f32, f32), loi: Option<[&str; 2]>, bia: Option<&Anh>) {
    let nen = o(0.0, 0.0, rong, cao);
    v.dac(nen, 10.0, m.nen);
    v.vien(nen, 10.0, 1.0, m.vien);
    let Some([dau, duoi]) = loi else { return };
    let canh = (cao - 84.0).clamp(36.0, 72.0);
    let y = ((cao - canh - 56.0) / 2.0).max(4.0);
    let r = o((rong - canh) / 2.0, y, canh, canh);
    match bia {
        Some(a) => v.anh(a, r),
        None => {
            v.dac(r, 10.0, m.dam);
            v.hinh('\u{EC4F}', r, canh / 2.0, chu_tren(m.dam));
        }
    }
    v.chu(dau, o(0.0, y + canh + 8.0, rong, 22.0), 14.0, Net::Dam, Can::Giua, m.chu);
    v.chu(duoi, o(0.0, y + canh + 30.0, rong, 20.0), 14.0, Net::Thuong, Can::Giua, m.phu);
}

impl VideoNoi {
    pub fn moi(h: HWND, nut: HWND, vung: Sender<isize>) -> VideoNoi {
        VideoNoi { h, nut, mo: false, het: None, theo: Theo::default(), hien: None, anh: 0, ti_so: 16.0 / 9.0, re: false, re_nut: false, keo: None, vung, dang_do: Default::default(), ngoai: None }
    }

    /// Màu, tỉ lệ màn hình vừa đổi: lần sau vẽ lại hết.
    pub fn quen(&mut self) {
        self.hien = None;
    }

    fn bo_anh(&mut self) {
        if self.anh != 0 {
            let _ = unsafe { DwmUnregisterThumbnail(std::mem::take(&mut self.anh)) };
        }
    }

    fn nho_do(&mut self, cs: isize, bai: &str) {
        if (self.dang_do.0, &*self.dang_do.1) != (cs, bai) {
            self.dang_do = (cs, bai.into());
            let _ = self.vung.send(cs);
        }
    }

    fn giau(&mut self) {
        for h in [self.nut, self.h] {
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
        }
        (self.hien, self.re, self.re_nut, self.keo) = (None, false, false, None);
        self.bo_anh();
        self.nho_do(0, "");
        self.tra_ngoai(true);
    }

    fn tra_ngoai(&mut self, nho: bool) {
        if let Some((h, _)) = self.ngoai.take() {
            ngoai_man::tra(HWND(h as *mut _), nho);
        }
    }

    /// Trình duyệt vừa bị thu nhỏ thì đưa ra ngoài màn hình cho hình chạy tiếp; người dùng gọi lại thì trả về chỗ cũ.
    fn xem_ngoai(&mut self, phat: Option<isize>) {
        let truoc = unsafe { GetForegroundWindow() }.0 as isize;
        if let Some((h, roi)) = &mut self.ngoai {
            if *h != truoc {
                *roi = true;
            } else if *roi {
                self.tra_ngoai(false);
            }
        }
        if self.ngoai.is_some_and(|n| Some(n.0) != phat) {
            self.tra_ngoai(true);
        }
        if let Some(h) = phat.filter(|h| !self.theo.khuat && unsafe { IsIconic(HWND(*h as *mut _)) }.as_bool()) {
            self.ngoai = ngoai_man::dua_ra(HWND(h as *mut _)).then_some((h, truoc != h));
        }
    }
}

impl App {
    /// Bấm cụm nhạc.
    pub fn bam_video(&mut self) {
        self.hen_goi_y(false);
        if self.video.mo {
            return self.tat_video();
        }
        (self.video.mo, self.video.het) = (true, None);
        self.xem_video();
    }

    fn tat_video(&mut self) {
        self.video.mo = false;
        self.video.giau();
    }

    /// Phần màn hình được đặt cửa sổ nổi, ở màn hình gần `p` nhất.
    fn vung_noi(&self, p: POINT) -> RECT {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m) };
        let mut r = m.rcWork;
        if m.rcMonitor == man_hinh(self.thanh) {
            r.bottom = r.bottom.min(self.vung.top);
        }
        r
    }

    /// Gọi khi vừa mở và mỗi giây: bài, cửa sổ hay vùng video có thể vừa đổi.
    pub fn xem_video(&mut self) {
        let nhac = NHAC.lock().unwrap().clone();
        let phat = nhac.as_ref().and_then(|n| ung_dung::cua_so_phat(&self.mo.ds, &n.ma, &n.ten, self.video.theo.cs)).map(|(c, khop)| (c.h, khop, la_trinh_duyet(c)));
        match (&nhac, phat) {
            // Tắt cửa sổ nổi thì vẫn theo, để lúc bấm vào đã biết video ở cửa sổ nào.
            (Some(n), Some((h, khop, true))) => self.video.theo.xem(&n.ten, khop.then_some(h), n.dang, Instant::now()),
            (Some(_), _) => self.video.theo = Theo::default(),
            _ => {}
        }
        if !self.video.mo {
            return;
        }
        if self.an {
            return self.video.giau();
        }
        // Giữa hai bài thì chưa vội trả.
        let cho = if nhac.is_some() { phat.map(|p| p.0) } else { self.video.ngoai.map(|n| n.0) };
        self.video.xem_ngoai(cho);
        // Cửa sổ vừa đóng thì danh sách còn giữ nó thêm một nhịp, mà cỡ đã là 0.
        let phat = phat.filter(|p| co(cho_cua_so(HWND(p.0 as *mut _))).1 > 0);
        let v = &mut self.video;
        let (cs, loi) = match (&nhac, phat) {
            (None, _) => {
                let lau = v.het.get_or_insert_with(Instant::now).elapsed();
                if lau >= HET {
                    return self.tat_video();
                }
                // Giữa hai bài app nhạc hay im một nhịp.
                if lau < Duration::from_secs(2) && v.hien.as_ref().is_some_and(|h| unsafe { IsWindow(Some(HWND(h.cs as *mut _))) }.as_bool()) {
                    return;
                }
                (0, Some(["Hết nhạc rồi", "Phát bài khác thì hình hiện lại"]))
            }
            (_, None) => (0, Some(["Không thấy cửa sổ đang phát", "Bấm để mở app"])),
            (_, Some((h, ..))) if unsafe { IsIconic(HWND(h as *mut _)) }.as_bool() => (h, Some(["Cửa sổ đang thu nhỏ", "Bấm để mở lại"])),
            (_, Some(_)) if v.theo.khuat => (v.theo.cs, Some(["Video đang ở thẻ khác", "Bấm để mở trình duyệt"])),
            (_, Some((h, ..))) => (h, None),
        };
        if nhac.is_some() {
            v.het = None;
        }
        let duyet = loi.is_none() && phat.is_some_and(|p| p.2);
        v.nho_do(if duyet { cs } else { 0 }, nhac.as_ref().filter(|_| duyet).map_or("", |n| &n.ten));
        let (mut rong, mut cat) = ((0, 0), None);
        if loi.is_none() {
            rong = co(cho_cua_so(HWND(cs as *mut _)));
            cat = VUNG.lock().unwrap().filter(|c| c.0 == cs && c.1.right <= rong.0 && c.1.bottom <= rong.1).map(|c| c.1);
            let (a, b) = cat.map_or(rong, co);
            v.ti_so = (a as f32 / b.max(1) as f32).clamp(0.4, 3.0);
        }
        // Đang kéo thì giữ khung như người dùng đang nắm.
        let r = match (&v.keo, &v.hien) {
            (Some(k), Some(h)) if k.dang => h.r,
            _ => self.cho_video(),
        };
        let bia = nhac.filter(|_| loi.is_some()).and_then(|n| n.bia);
        self.dat_video(Hien { r, cs, co: rong, cat, loi, bia });
        // Báo lại mỗi giây: xem trước của Windows hay Alt+Tab vừa đóng thì trình duyệt tưởng khung này cũng đã đóng.
        unsafe { NotifyWinEvent(EVENT_OBJECT_SHOW, self.video.h, OBJID_WINDOW.0, 0) };
        if self.video.re {
            self.re_video();
        }
    }

    /// Chỗ người dùng đã đặt; chưa đặt thì nằm ngay trên cụm nhạc.
    fn cho_video(&self) -> RECT {
        let (t, nho) = (self.video.ti_so, NHO * self.ti_le);
        if let Some(c) = self.c.video_noi {
            return khung(c, t, self.vung_noi(POINT { x: c[0], y: c[1] }), nho);
        }
        let trai = self.cho_nut(Nut::Nhac).map_or(self.vung.left, |r| r.left);
        let ho = (8.0 * self.ti_le) as i32;
        let v = self.vung_noi(POINT { x: trai, y: self.vung.top });
        let v = RECT { left: v.left + ho, top: v.top + ho, right: v.right - ho, bottom: v.bottom - ho };
        let canh = (VUA * self.ti_le) as i32;
        khung([trai + (if t >= 1.0 { canh as f32 } else { canh as f32 * t }) as i32 / 2, v.bottom, canh], t, v, nho)
    }

    fn dat_video(&mut self, moi: Hien) {
        if self.video.hien.as_ref() == Some(&moi) {
            return;
        }
        let cu = self.video.hien.take();
        if cu.as_ref().is_none_or(|c| (c.cs, c.loi) != (moi.cs, moi.loi)) {
            self.video.bo_anh();
            if moi.loi.is_none() {
                self.video.anh = unsafe { DwmRegisterThumbnail(self.video.h, HWND(moi.cs as *mut _)) }.unwrap_or(0);
            }
        }
        let loi = moi.loi.or((self.video.anh == 0).then_some(["Không xem được cửa sổ này", "Bấm để mở app"]));
        let (rong, cao) = co(moi.r);
        let xong = self.v.len_cua_so(self.video.h, moi.r, self.ti_le, |v| ve(v, &self.c.bang(), (rong as f32 / self.ti_le, cao as f32 / self.ti_le), loi, moi.bia.as_deref()));
        self.bo_ve_hong(xong);
        if self.video.anh != 0 {
            let le = (VIEN * self.ti_le).round() as i32;
            let dich = vua(RECT { left: le, top: le, right: rong - le, bottom: cao - le }, moi.cat.map_or(moi.co, co));
            let mut p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY, rcDestination: dich, opacity: 255, fVisible: BOOL(1), ..Default::default() };
            p.rcSource = moi.cat.unwrap_or(RECT { left: 0, top: 0, right: moi.co.0, bottom: moi.co.1 });
            let _ = unsafe { DwmUpdateThumbnailProperties(self.video.anh, &p) };
        }
        let vua_mo = cu.is_none();
        self.video.hien = Some(moi);
        if vua_mo {
            let _ = unsafe { SetWindowPos(self.video.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        }
        if self.video.re {
            self.ve_nut_video();
        }
    }

    /// Hình của DWM nằm trên mọi thứ cửa sổ này tự vẽ, nên nút tắt phải là một cửa sổ riêng.
    fn ve_nut_video(&mut self) {
        let Some(r) = self.video.hien.as_ref().map(|h| h.r) else { return };
        let (canh, le) = ((NUT * self.ti_le).round() as i32, (8.0 * self.ti_le).round() as i32);
        let r = RECT { left: r.right - le - canh, top: r.top + le, right: r.right - le, bottom: r.top + le + canh };
        let re = self.video.re_nut;
        let xong = self.v.len_cua_so(self.video.nut, r, self.ti_le, |v| {
            let (m, q) = (self.c.bang(), o(0.0, 0.0, NUT, NUT));
            v.dac(q, NUT / 2.0, if re { m.nen2 } else { m.nen });
            v.vien(q, NUT / 2.0, 1.0, if re { m.chu } else { m.vien });
            v.hinh('\u{E711}', q, 12.0, m.chu);
        });
        self.bo_ve_hong(xong);
        let _ = unsafe { SetWindowPos(self.video.nut, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    /// Chuột vừa vào hay ra khỏi cửa sổ nổi, tính cả nút tắt nằm trên nó.
    fn re_video(&mut self) {
        let duoi = unsafe { WindowFromPoint(con_tro()) };
        let v = &mut self.video;
        let nut = duoi == v.nut;
        let re = v.hien.is_some() && (nut || duoi == v.h);
        if (re, nut) != (v.re, v.re_nut) {
            (v.re, v.re_nut) = (re, nut);
            if re {
                self.ve_nut_video();
            } else {
                let _ = unsafe { ShowWindow(v.nut, SW_HIDE) };
            }
        }
    }

    /// Góc của cửa sổ nổi đang nằm dưới điểm `p`.
    fn goc_video(&self, p: POINT) -> Option<(bool, bool)> {
        let (r, g) = (self.video.hien.as_ref()?.r, (GOC * self.ti_le) as i32);
        let (trai, phai, tren, duoi) = (p.x < r.left + g, p.x >= r.right - g, p.y < r.top + g, p.y >= r.bottom - g);
        ((trai || phai) && (tren || duoi)).then_some((phai, duoi))
    }

    fn keo_video(&mut self, p: POINT) {
        let xa = (6.0 * self.ti_le) as i32;
        let (Some(k), Some(h)) = (&mut self.video.keo, &self.video.hien) else { return };
        let (dx, dy) = (p.x - k.tu.x, p.y - k.tu.y);
        if !k.dang && dx.abs() < xa && dy.abs() < xa {
            return;
        }
        k.dang = true;
        let (r, goc, mut moi) = (k.r, k.goc, h.clone());
        moi.r = match goc {
            Some(g) => doi_co(r, g, (dx, dy), self.vung_noi(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }), NHO * self.ti_le),
            None => {
                let (rong, cao) = co(r);
                let (x, y) = (r.left + dx, r.top + dy);
                let v = self.vung_noi(p);
                let (x, y) = (x.min(v.right - rong).max(v.left), y.min(v.bottom - cao).max(v.top));
                RECT { left: x, top: y, right: x + rong, bottom: y + cao }
            }
        };
        let r = moi.r;
        self.dat_video(moi);
        self.c.video_noi = Some([(r.left + r.right) / 2, (r.top + r.bottom) / 2, co(r).0.max(co(r).1)]);
    }

    /// Thả chuột. Trả về true nếu vừa kéo, chứ không phải bấm. Chỉ lúc này mới ghi file.
    fn tha_video(&mut self) -> Option<bool> {
        let k = self.video.keo.take()?;
        if k.dang {
            let _ = self.c.ghi();
        }
        Some(k.dang)
    }
}

fn con_tro() -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

pub extern "system" fn tin_video(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match tin {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let hinh = match app(|a| a.goc_video(con_tro())).flatten() {
                Some((phai, duoi)) if phai == duoi => IDC_SIZENWSE,
                Some(_) => IDC_SIZENESW,
                None => IDC_ARROW,
            };
            unsafe { SetCursor(LoadCursorW(None, hinh).ok()) };
            return LRESULT(1);
        }
        WM_LBUTTONDOWN => {
            let nam = app(|a| {
                let tu = con_tro();
                let goc = a.goc_video(tu);
                a.video.keo = a.video.hien.as_ref().map(|h| Keo { tu, r: h.r, goc, dang: false });
            });
            if nam.is_some() {
                unsafe { SetCapture(h) };
            }
        }
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| if a.video.keo.is_some() { a.keo_video(con_tro()) } else { a.re_video() });
        }
        WM_MOUSELEAVE => _ = app(App::re_video),
        WM_LBUTTONUP => {
            let keo = app(App::tha_video).flatten();
            let _ = unsafe { ReleaseCapture() };
            if keo == Some(false) {
                mo_cua_so();
            }
        }
        WM_CAPTURECHANGED => _ = app(App::tha_video),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

/// Bấm vào hình: tới đúng cửa sổ đang phát, không thấy thì mở app.
fn mo_cua_so() {
    let cs = app(|a| a.video.hien.as_ref().map(|h| h.cs)).flatten().filter(|h| unsafe { IsWindow(Some(HWND(*h as *mut _))) }.as_bool());
    let ma = NHAC.lock().unwrap().as_ref().map(|n| n.ma.clone());
    match (cs, ma) {
        (Some(h), _) => ung_dung::dua_len(h),
        (None, Some(ma)) => toi_app(&ma),
        _ => {}
    }
}

pub extern "system" fn tin_nut_video(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match tin {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(App::re_video);
        }
        WM_MOUSELEAVE => _ = app(App::re_video),
        WM_LBUTTONUP => _ = app(App::tat_video),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: RECT = RECT { left: 0, top: 0, right: 2560, bottom: 1390 };

    fn trong(r: RECT) -> bool {
        r.left >= V.left && r.top >= V.top && r.right <= V.right && r.bottom <= V.bottom && r.right > r.left && r.bottom > r.top
    }

    #[test]
    fn khung_luon_nam_trong_man_hinh() {
        for x in [-9000, 0, 1200, 2559, 99_999] {
            for y in [-9000, 0, 700, 1390, 99_999] {
                for canh in [0, 420, 1500, 90_000] {
                    for t in [0.4, 9.0 / 16.0, 1.0, 16.0 / 9.0, 3.0] {
                        let r = khung([x, y, canh], t, V, 240.0);
                        assert!(trong(r), "{x} {y} {canh} {t}: {r:?}");
                        assert!((co(r).0 as f32 / co(r).1 as f32 / t - 1.0).abs() < 0.02, "{r:?} sai ti le {t}");
                    }
                }
            }
        }
        assert_eq!(khung([1000, 700, 480], 16.0 / 9.0, V, 240.0), RECT { left: 760, top: 565, right: 1240, bottom: 835 }, "du cho thi dung tam da dat");
    }

    #[test]
    fn doi_co_giu_ti_le_va_goc_doi_dien() {
        let r = RECT { left: 1000, top: 600, right: 1480, bottom: 870 };
        for phai in [false, true] {
            for duoi in [false, true] {
                for d in [(0, 0), (90, 10), (-90, -10), (9000, 9000), (-9000, -9000)] {
                    let m = doi_co(r, (phai, duoi), d, V, 240.0);
                    assert!(trong(m), "{m:?}");
                    assert_eq!((if phai { m.left } else { m.right }, if duoi { m.top } else { m.bottom }), (if phai { r.left } else { r.right }, if duoi { r.top } else { r.bottom }));
                    assert!((co(m).0 as f32 / co(m).1 as f32 * 9.0 / 16.0 - 1.0).abs() < 0.02 && co(m).0 >= 239, "{m:?}");
                }
            }
        }
        assert_eq!(co(doi_co(r, (true, true), (160, 0), V, 240.0)), (640, 360));
        let q = RECT { left: 3, top: 3, right: 417, bottom: 233 };
        assert_eq!((vua(q, (1600, 900)), vua(q, (1000, 1000))), (q, RECT { left: 95, top: 3, right: 325, bottom: 233 }));
    }

    #[test]
    fn biet_khi_sang_the_khac() {
        let t = Instant::now();
        let sau = |s| t + Duration::from_secs(s);
        let mut a = Theo::default();
        a.xem("Bài 1", None, true, sau(0));
        a.xem("Bài 1", None, true, sau(9));
        assert!(!a.khuat, "trang khong ghi ten bai len cua so thi van hien");
        a.xem("Bài 1", Some(7), true, sau(10));
        a.xem("Bài 1", None, true, sau(11));
        assert!(!a.khuat, "vua lech ten thi cho");
        a.xem("Bài 1", None, true, sau(15));
        assert!(a.khuat && a.cs == 7);
        a.xem("Bài 2", None, true, sau(16));
        assert!(a.khuat, "tu sang bai khac trong the khuat thi van khuat");
        a.xem("Bài 2", Some(7), true, sau(17));
        assert!(!a.khuat);
        a.xem("Bài 2", None, false, sau(20));
        a.xem("Bài 2", None, false, sau(30));
        assert!(!a.khuat, "dang dung thi khong tinh");
    }

    #[test]
    fn ve_duoc_moi_loi_nhan() {
        let v = Ve::mo().unwrap();
        for cao in [100.0, 135.0, 236.0, 700.0] {
            ve(&v, &crate::cai_dat::CaiDat::default().bang(), (240.0, cao), Some(["Không thấy cửa sổ đang phát", "Bấm để mở app"]), None);
        }
        assert!(v.rong("Phát bài khác thì hình hiện lại", 14.0, Net::Thuong) < NHO && v.rong("Không thấy cửa sổ đang phát", 14.0, Net::Dam) < NHO);
    }
}
