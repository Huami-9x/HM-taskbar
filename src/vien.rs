//! Viên thuốc: lơ lửng ở mép trên màn hình với bố cục một thanh, ở góc dưới bên phải (chỉ khi có thông báo) với bố cục ba cụm.
//! Dáng và cách bung theo Dynamic Island của iPhone và MacBook Pro, người dùng chọn 28/12/2026: viên nang bo tròn hẳn,
//! bung ra có độ nảy, chữ hiện dần, bấm vào đâu cũng mở app.

use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

use crate::cai_dat::{BoCuc, Cach, Dang};
use crate::chup::bao_vien;
use crate::hinh::Anh;
use crate::mau::Mau;
use crate::nhac::Lenh;
use crate::thanh::{DuLieu, dong_ho, hinh_loa, phut, rong_dong_ho};
use crate::quay::{Luc, Quay};
use crate::thong_bao::{HANG, ThongBao};
use crate::ung_dung::{self, Viec};
use crate::ve::{Can, Khung, Net, O, o};
use crate::{App, man_hinh, nhac};

const DOI: Duration = Duration::from_millis(520);
/// Rê chuột lên bản nhạc bao lâu thì bung trình phát. Lướt ngang qua thì không.
const BUNG: Duration = Duration::from_millis(220);
/// Cách mép trên màn hình.
pub const HO: f32 = 5.0;
/// Kiểu treo: hai vai loe ra ngoài chừng này.
pub const VAI: f32 = 12.0;
/// Mức âm lượng còn hiện bao lâu sau lần lăn cuối.
pub const AM: Duration = Duration::from_millis(1500);
const NHIP: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kieu {
    An,
    /// Vạch mảnh sát mép trên, đưa chuột lên thì mở ra.
    Vach,
    Gio,
    Nhac,
    /// Trình phát bung ra khi rê chuột.
    To,
    Am,
    Bao,
    /// Đang quay video.
    Quay,
    /// Đang hẹn giờ tập trung.
    Hen,
    /// Đang kéo file ngang qua: mời thả vào kệ.
    Tha,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    Than,
    Dong,
    Lui,
    Phat,
    Toi,
    /// Thanh chạy của bài hát.
    Tua,
}

pub struct Vien {
    pub h: HWND,
    pub nut: Vec<(O, Nut)>,
    pub re: Option<Nut>,
    /// Rê chuột vào từ lúc nào.
    re_tu: Option<Instant>,
    pub kieu: Kieu,
    /// Cỡ trước khi đổi kiểu, và đổi từ lúc nào.
    tu: (f32, f32),
    doi: Option<Instant>,
    /// Lần lăn chuột chỉnh âm lượng gần nhất.
    pub lan: Option<Instant>,
    /// Thông báo đang hiện, và hiện từ lúc nào.
    pub bao: Option<(ThongBao, Instant)>,
    song: [f32; 5],
    /// Hết giờ tập trung lúc nào.
    pub hen: Option<Instant>,
    quay: Option<Luc>,
    /// Đang kéo file ngang qua viên thuốc hay thanh.
    pub keo: bool,
    /// Nội dung nằm lệch sang phải bao nhiêu trong cửa sổ, nhường chỗ cho vai bên trái.
    pub lech: f32,
}

/// Những gì quyết định viên thuốc hiện kiểu nào.
#[derive(Clone, Copy)]
struct Canh {
    keo: bool,
    bao: bool,
    am: bool,
    phat: bool,
    to: bool,
    re: bool,
    /// Người dùng muốn gì lúc không có gì mới, và lúc này có phải nhường cửa sổ phóng to không.
    ranh: Cach,
    thu: Cach,
    /// Đang quay, đang hẹn giờ, hay `An` là không có gì.
    viec: Kieu,
}

fn chon(b: BoCuc, c: Canh) -> Kieu {
    match b {
        _ if c.keo => Kieu::Tha,
        _ if c.bao => Kieu::Bao,
        _ if c.viec == Kieu::Quay => c.viec,
        BoCuc::BaCum => c.viec,
        _ if c.to && c.ranh != Cach::An => Kieu::To,
        _ if c.am => Kieu::Am,
        // Đã chọn ẩn lúc bình thường thì có cửa sổ phóng to cũng không hiện vạch.
        _ if c.ranh == Cach::An && c.viec == Kieu::An => Kieu::An,
        _ if c.thu == Cach::Vach && !c.re => Kieu::Vach,
        _ if c.thu == Cach::An => Kieu::An,
        _ if c.viec != Kieu::An => c.viec,
        _ if c.phat => Kieu::Nhac,
        _ if c.ranh == Cach::Vach && !c.re => Kieu::Vach,
        _ => Kieu::Gio,
    }
}

fn co(k: Kieu) -> (f32, f32) {
    match k {
        Kieu::An => (0.0, 0.0),
        Kieu::Vach => (120.0, 5.0),
        Kieu::Tha => (300.0, 64.0),
        Kieu::Gio => (190.0, 34.0),
        Kieu::Nhac => (260.0, 34.0),
        Kieu::Am => (240.0, 34.0),
        Kieu::To => (360.0, 178.0),
        Kieu::Bao => (400.0, 80.0),
        Kieu::Quay => (200.0, 34.0),
        Kieu::Hen => (120.0, 34.0),
    }
}

/// Lò xo: đi quá đích chừng 4% rồi về, `phan` từ 0 tới 1.
pub fn giua(tu: (f32, f32), den: (f32, f32), phan: f32) -> (f32, f32) {
    let e = if phan >= 1.0 { 1.0 } else { 1.0 - (-6.0 * phan).exp() * ((6.0 * phan).cos() + (6.0 * phan).sin()) };
    (tu.0 + (den.0 - tu.0) * e, tu.1 + (den.1 - tu.1) * e)
}

/// Còn thông báo khác đang chờ, hay chỉ là lời báo "đã chép" của app, thì hiện ngắn hơn. Lời nhắc việc thì chờ bấm.
fn hien_bao_lau(t: &ThongBao) -> Duration {
    let het = HANG.lock().unwrap().is_empty();
    Duration::from_secs(match (t.nhac.is_some(), het) {
        (true, true) => 24 * 3600,
        (true, false) => 60,
        _ if het && t.tep.as_deref() != Some("") => 6,
        _ => 3,
    })
}

/// Người dùng tắt hiệu ứng chuyển động của Windows thì ở đây cũng tắt.
pub fn chuyen_dong() -> bool {
    let mut co = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut co).cast()), Default::default()) };
    co.as_bool()
}

fn dang_keo_cua_so() -> bool {
    let mut t = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(0, &mut t) }.is_ok() && t.flags.contains(GUI_INMOVESIZE)
}

impl Vien {
    pub fn moi(h: HWND) -> Vien {
        Vien { h, nut: Vec::new(), re: None, re_tu: None, kieu: Kieu::An, tu: (0.0, 0.0), doi: None, lan: None, bao: None, song: [0.0; 5], hen: None, quay: None, keo: false, lech: 0.0 }
    }

    fn co_nay(&self) -> (f32, f32) {
        let den = co(self.kieu);
        self.doi.map_or(den, |t| giua(self.tu, den, t.elapsed().as_secs_f32() / DOI.as_secs_f32()))
    }
}

impl App {
    /// Chọn kiểu, vẽ, rồi hẹn lần xem sau. Không có gì chuyển động hay sắp hết giờ thì không hẹn.
    pub fn xem_vien(&mut self) {
        let (b, nay, v) = (self.c.bo_cuc, Instant::now(), &mut self.vien);
        v.lan = v.lan.filter(|t| t.elapsed() < AM);
        if v.hen.is_some_and(|t| t <= nay) {
            v.hen = None;
            bao_vien("Hết giờ tập trung", "Nghỉ mắt vài phút nhé", "");
            let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
        }
        v.quay = self.quay.as_ref().map(Quay::luc);
        let viec = if v.quay.is_some() { Kieu::Quay } else if v.hen.is_some() { Kieu::Hen } else { Kieu::An };
        // Lớp phủ lúc chụp che kín màn hình, và thanh chụp đứng vào chỗ của viên thuốc.
        // Đang quay thì luôn hiện, vì đó là chỗ bấm dừng.
        let an = (self.an && self.c.toan_man == Cach::An && viec != Kieu::Quay) || self.chup.is_some() || self.cuon;
        let thu = if self.phong && !self.an { self.c.phong_to } else { Cach::Hien };
        if let Some((t, tu)) = &mut v.bao {
            if v.re.is_some() {
                // Đang rê chuột thì giữ, rời ra thì còn hai giây nữa.
                if t.nhac.is_none() {
                    *tu = nay.checked_sub(hien_bao_lau(t).saturating_sub(Duration::from_secs(2))).unwrap_or(nay);
                }
            } else if tu.elapsed() >= hien_bao_lau(t) {
                v.bao = None;
            }
        }
        // Đang kéo cửa sổ thì chờ, kẻo thông báo bung ra ngay dưới con trỏ.
        if v.bao.is_none() && !an && !dang_keo_cua_so() {
            let t = HANG.lock().unwrap().pop_front();
            v.bao = t.map(|t| {
                if let Some(muc) = ung_dung::muc_cua_ma(&t.ma) {
                    let _ = self.viec.send(Viec::Hinh { khoa: khoa_hinh(&t.ma), muc, ghim: true, cua_so: None, canh: (36.0 * self.ti_le).round() as i32 });
                }
                (t, nay)
            });
        }
        v.re_tu = v.re.and(v.re_tu.or(Some(nay)));
        // Đang bung mà bấm tạm dừng thì vẫn giữ, để bấm phát lại được.
        let to = match v.kieu {
            Kieu::To => v.re.is_some() && self.d.nhac.is_some(),
            _ => v.kieu == Kieu::Nhac && v.re_tu.is_some_and(|t| t.elapsed() >= BUNG),
        };
        let canh = Canh { keo: v.keo, bao: v.bao.is_some(), am: v.lan.is_some(), phat: self.d.nhac.as_ref().is_some_and(|n| n.dang), to, re: v.re.is_some(), ranh: self.c.ranh, thu, viec };
        let kieu = if an { Kieu::An } else { chon(b, canh) };
        let dong = chuyen_dong();
        if kieu != v.kieu {
            (v.tu, v.kieu) = (v.co_nay(), kieu);
            v.doi = (dong && !an).then_some(nay);
        }
        v.doi = v.doi.filter(|t| t.elapsed() < DOI);
        let song = matches!(kieu, Kieu::Nhac | Kieu::To) && dong && self.d.nhac.as_ref().is_some_and(|n| n.dang);
        nhac::CAN_SONG.store(song, Relaxed);
        if song {
            let (to, t) = (nhac::dinh().clamp(0.0, 1.0).sqrt(), self.mo_luc.elapsed().as_secs_f32());
            for (i, s) in v.song.iter_mut().enumerate() {
                *s += (to * (0.65 + 0.35 * (t * 7.0 + i as f32 * 1.9).sin()) - *s) * 0.45;
            }
        } else {
            v.song = [0.5, 0.9, 0.6, 1.0, 0.4];
        }

        let (rong, cao) = v.co_nay();
        let tl = self.ti_le;
        let (w, h) = ((rong * tl).round() as i32, (cao * tl).round() as i32);
        if w < 2 || h < 2 {
            v.nut.clear();
            // Cửa sổ ẩn đi thì Windows không báo chuột đã rời.
            v.re = None;
            let _ = unsafe { ShowWindow(v.h, SW_HIDE) };
        } else {
            let treo = b == BoCuc::MotThanh && self.c.dang == Dang::Treo;
            let vai = if treo { (VAI * tl).round() as i32 } else { 0 };
            v.lech = vai as f32 / tl;
            let (x, y) = if b == BoCuc::MotThanh {
                let m = man_hinh(self.thanh);
                // Mở ra từ vạch mảnh thì phải sát mép, kẻo chuột đang ở mép lọt ra ngoài viên thuốc và nó đóng lại.
                let sat = treo || kieu == Kieu::Vach || thu == Cach::Vach || self.c.ranh == Cach::Vach;
                ((m.left + m.right - w) / 2, m.top + if sat { 0 } else { (HO * tl).round() as i32 })
            } else {
                (self.vung.right - (16.0 * tl) as i32 - w, self.vung.top - (14.0 * tl) as i32 - h)
            };
            let hinh = v.bao.as_ref().and_then(|t| ung_dung::HINH.lock().unwrap().get(&khoa_hinh(&t.0.ma)).cloned());
            let mut nut = Vec::new();
            let xong = self.v.len_cua_so(v.h, RECT { left: x - vai, top: y, right: x + w + vai, bottom: y + h }, tl, |ve_| {
                let mut k = Khung::moi(ve_, self.c.bang(), v.re, None);
                ve_.lech(v.lech, || ve(&mut k, b, v, (rong, cao), &self.d, hinh.as_deref()));
                nut = k.nut;
            });
            v.nut = nut;
            if !unsafe { IsWindowVisible(v.h) }.as_bool() {
                let _ = unsafe { SetWindowPos(v.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            }
            self.bo_ve_hong(xong);
        }
        let v = &self.vien;
        let con = |tu: Instant, dai: Duration| dai.saturating_sub(tu.elapsed()) + Duration::from_millis(10);
        let cho = match () {
            // Windows bấm giờ mỗi 15,6 ms: hẹn 15 thì thỉnh thoảng lỡ một nhịp, hẹn 10 thì trúng mọi nhịp.
            _ if v.doi.is_some() => Some(Duration::from_millis(10)),
            _ if song => Some(Duration::from_millis(50)),
            _ => [v.re_tu.filter(|_| v.kieu == Kieu::Nhac).map(|t| con(t, BUNG)), v.lan.map(|t| con(t, AM)), v.bao.as_ref().filter(|_| v.re.is_none()).map(|t| con(t.1, hien_bao_lau(&t.0)))].into_iter().flatten().min(),
        };
        unsafe {
            match cho {
                Some(t) => _ = SetTimer(Some(v.h), NHIP, t.as_millis() as u32, None),
                None => _ = KillTimer(Some(v.h), NHIP),
            }
        }
    }
}

pub fn khoa_hinh(ma: &str) -> String {
    format!("tb:{ma}")
}

/// `rong`, `cao` là cỡ lúc này. Nội dung đặt theo cỡ cuối, nên lúc đang bung ra thì phần thừa bị cắt chứ không co giãn.
fn ve(k: &mut Khung<Nut>, b: BoCuc, v: &Vien, (rong, cao): (f32, f32), d: &DuLieu, hinh: Option<&Anh>) {
    let (nen, bo) = (o(0.0, 0.0, rong, cao), (cao / 2.0).min(30.0));
    k.nut.push((nen, Nut::Than));
    if v.kieu == Kieu::Vach && v.doi.is_none() {
        return k.v.dac(O { top: -cao, ..nen }, bo, k.m.nhan);
    }
    let (treo, vien) = (v.lech > 0.0, if k.re.is_some() { k.m.phu } else { k.m.vien });
    if treo {
        k.v.khoi_treo(nen, v.lech, bo, k.m.nen, vien);
    } else {
        k.v.dac(nen, bo, k.m.nen);
    }
    let (dr, dc) = co(v.kieu);
    let goc = if b == BoCuc::MotThanh { ((rong - dr) / 2.0, 0.0) } else { (rong - dr, cao - dc) };
    // Viên thuốc bung được một đoạn thì chữ mới hiện dần.
    let ro = v.doi.map_or(1.0, |t| ((t.elapsed().as_secs_f32() - 0.07) / 0.16).clamp(0.0, 1.0));
    let ve = k.v;
    ve.trong_khung_bo(O { top: if treo { -bo } else { 0.0 }, ..nen }, bo, ro, || noi_dung(k, v, goc, (dr, dc), d, hinh));
    if !treo {
        k.v.vien(nen, bo, 1.0, vien);
    }
    // Thân nằm dưới mọi nút nên đứng cuối danh sách chỗ bấm.
    k.nut.rotate_left(1);
}

fn noi_dung(k: &mut Khung<Nut>, v: &Vien, (x, y): (f32, f32), (dr, dc): (f32, f32), d: &DuLieu, hinh: Option<&Anh>) {
    let m = k.m;
    let bia = |k: &Khung<Nut>, a: Option<&Anh>, r: O, bo: f32| match a {
        Some(a) => k.v.trong_khung_bo(r, bo, 1.0, || k.v.anh(a, r)),
        None => k.v.hinh('\u{EC4F}', r, (r.right - r.left) * 0.7, m.nhan),
    };
    let song = |k: &Khung<Nut>, trai: f32, tam: f32| {
        for (i, s) in v.song.iter().enumerate() {
            let c = 4.0 + 14.0 * s;
            k.v.dac(o(trai + i as f32 * 5.0, tam - c / 2.0, 3.0, c), 1.5, m.nhan);
        }
    };
    let am = v.lan.and(d.ht.loa).map(|(v, _)| format!("Âm lượng {v}%"));
    match v.kieu {
        Kieu::An | Kieu::Vach => {}
        Kieu::Tha => {
            k.v.hinh('\u{E8B7}', o(x + 24.0, y, 32.0, dc), 24.0, m.nhan);
            k.v.chu("Thả vào đây để cất tạm", o(x + 70.0, y, dr - 80.0, dc), 15.0, Net::Dam, Can::Trai, m.chu);
        }
        Kieu::Gio => {
            let ngay = format!("{} {}", d.thu, d.ngay.get(..5).unwrap_or_default());
            let (a, c) = (rong_dong_ho(k.v, &d.gio, 14.0), k.v.rong(&ngay, 13.0, Net::Thuong));
            let p = x + (dr - a - 8.0 - c) / 2.0;
            dong_ho(k.v, &d.gio, p, 0.0, dc, 14.0, m.chu);
            k.v.chu(&ngay, o(p + a + 8.0, 0.0, c + 4.0, dc), 13.0, Net::Thuong, Can::Trai, m.phu);
        }
        Kieu::Nhac => {
            if let Some(n) = &d.nhac {
                bia(k, n.bia.as_deref(), o(x + 7.0, 6.0, 22.0, 22.0), 7.0);
                k.v.chu_gon(&n.ten, o(x + 38.0, 0.0, dr - 38.0 - 50.0, dc), 13.0, Net::Dam, false, m.chu);
            }
            song(k, x + dr - 38.0, dc / 2.0);
        }
        Kieu::To => {
            let Some(n) = &d.nhac else { return };
            bia(k, n.bia.as_deref(), o(x + 20.0, y + 18.0, 56.0, 56.0), 14.0);
            k.v.chu_gon(&n.ten, o(x + 90.0, y + 24.0, dr - 90.0 - 62.0, 22.0), 15.0, Net::Dam, false, m.chu);
            k.v.chu_gon(am.as_ref().unwrap_or(&n.nghe_si), o(x + 90.0, y + 47.0, dr - 90.0 - 62.0, 20.0), 13.0, Net::Thuong, false, m.phu);
            song(k, x + dr - 45.0, y + 46.0);
            if let Some((nay, dai)) = n.cho {
                let day = o(x + 66.0, y + 96.0, dr - 132.0, 4.0);
                k.v.chu(&phut(nay), o(x + 14.0, y + 88.0, 46.0, 20.0), 12.0, Net::Thuong, Can::Phai, m.phu);
                k.v.chu(&format!("-{}", phut(dai.saturating_sub(nay))), o(day.right + 6.0, y + 88.0, 46.0, 20.0), 12.0, Net::Thuong, Can::Trai, m.phu);
                k.v.dac(day, 2.0, m.vien);
                let toi = day.left + (day.right - day.left) * (nay as f32 / dai.max(1) as f32).min(1.0);
                k.v.dac(O { right: toi, ..day }, 2.0, m.nhan);
                if n.tua {
                    k.nut.push((o(day.left, y + 76.0, day.right - day.left, 44.0), Nut::Tua));
                    k.v.tron((toi, y + 98.0), if k.re == Some(Nut::Tua) { 7.0 } else { 5.0 }, m.nhan, m.nhan);
                }
            }
            for (i, (nut, ma)) in [(Nut::Lui, '\u{E892}'), (Nut::Phat, if n.dang { '\u{E769}' } else { '\u{E768}' }), (Nut::Toi, '\u{E893}')].into_iter().enumerate() {
                let r = o(x + dr / 2.0 - 82.0 + i as f32 * 60.0, y + 122.0, 44.0, 44.0);
                k.bam(nut, r, 22.0);
                k.v.hinh(ma, r, if nut == Nut::Phat { 22.0 } else { 17.0 }, m.chu);
            }
        }
        Kieu::Am => {
            let (muc, tat) = d.ht.loa.unwrap_or((0, true));
            k.v.hinh(hinh_loa(d.ht.loa), o(x + 12.0, 0.0, 24.0, dc), 16.0, m.chu);
            let dai = dr - 46.0 - 66.0;
            k.v.dac(o(x + 46.0, 14.0, dai, 6.0), 3.0, m.vien);
            k.v.dac(o(x + 46.0, 14.0, (dai * muc as f32 / 100.0).max(6.0), 6.0), 3.0, if tat { m.phu } else { m.nhan });
            k.v.chu(&format!("{muc}%"), o(x + dr - 62.0, 0.0, 46.0, dc), 13.0, Net::Dam, Can::Phai, m.chu);
        }
        Kieu::Quay => {
            let t = match v.quay {
                Some(Luc::Dang(g)) => format!("{} · Bấm để dừng", phut(g)),
                Some(Luc::Mo) => "Chuẩn bị quay…".into(),
                _ => "Đang lưu video…".into(),
            };
            k.v.tron((x + 20.0, dc / 2.0 + y), 5.0, Mau(0xE81123), Mau(0xE81123));
            k.v.chu(&t, o(x + 34.0, y, dr - 44.0, dc), 13.0, Net::Dam, Can::Trai, m.chu);
        }
        Kieu::Hen => {
            let con = v.hen.map_or(0, |t| t.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32);
            k.v.hinh('\u{E916}', o(x + 14.0, y, 20.0, dc), 16.0, m.nhan);
            k.v.chu(&phut(con), o(x + 42.0, y, dr - 56.0, dc), 14.0, Net::Dam, Can::Trai, m.chu);
        }
        Kieu::Bao => {
            let Some((t, _)) = &v.bao else { return };
            let tam = y + dc / 2.0;
            let anh = o(x + 18.0, tam - 21.0, 42.0, 42.0);
            match hinh {
                Some(h) => k.v.trong_khung_bo(anh, 11.0, 1.0, || k.v.anh(h, anh)),
                None if t.nhac.is_some() => k.v.hinh('\u{E823}', anh, 26.0, m.nhan),
                None => k.v.hinh(match t.tep.as_deref() { None => '\u{EA8F}', Some("") => '\u{E946}', _ => '\u{E722}' }, anh, 26.0, m.nhan),
            }
            // Rê chuột vào thì tên app nhường chỗ cho nút đóng.
            let dong = o(x + dr - 52.0, tam - 22.0, 44.0, 44.0);
            let mut phai = x + dr - 20.0;
            if k.re.is_some() {
                k.bam(Nut::Dong, dong, 22.0);
                k.v.hinh('\u{E711}', dong, 13.0, m.chu);
                phai = dong.left - 4.0;
            }
            // Lăn chuột ngay trên thông báo thì mức âm lượng hiện tạm ở dòng dưới.
            let (dau, noi) = (if t.tieu_de.is_empty() { &t.app } else { &t.tieu_de }, am.as_ref().unwrap_or(&t.noi_dung));
            let tx = x + 74.0;
            let rt = phai - tx;
            let app = if k.re.is_some() || t.tieu_de.is_empty() { 0.0 } else { (k.v.rong(&t.app, 12.0, Net::Thuong) + 2.0).min(110.0) };
            let dong = if noi.is_empty() { 0.0 } else if k.v.rong(noi, 13.0, Net::Thuong) <= rt { 1.0 } else { 2.0 };
            let ty = tam - (20.0 + dong * 18.0) / 2.0;
            k.v.chu_gon(dau, o(tx, ty, rt - if app > 0.0 { app + 10.0 } else { 0.0 }, 20.0), 14.0, Net::Dam, false, m.chu);
            if app > 0.0 {
                k.v.chu_gon(&t.app, o(phai - app, ty + 1.0, app, 19.0), 12.0, Net::Thuong, false, m.phu);
            }
            k.v.chu_gon(noi, o(tx, ty + 20.0, rt, dong * 18.0), 13.0, Net::Thuong, true, m.phu);
        }
    }
}

/// Bấm vào viên thuốc thì làm gì.
pub enum Bam {
    /// Mở app có mã này.
    App(String),
    /// Mở file này.
    Tep(String),
    /// Mở bảng thông báo và lịch của app.
    Lich,
    Thoi,
}

impl App {
    /// `x` là chỗ bấm, tính từ mép trái của viên thuốc.
    pub fn bam_vien(&mut self, n: Nut, x: f32) -> Bam {
        match self.vien.kieu {
            Kieu::Bao => {
                let t = self.vien.bao.take();
                // Vừa bấm xong: chuột còn ở đó nhưng thông báo kế tiếp không phải thứ người dùng đang xem.
                self.vien.re = None;
                self.xem_vien();
                match t.filter(|_| n != Nut::Dong) {
                    Some((ThongBao { tep: Some(tep), .. }, _)) => if tep.is_empty() { Bam::Thoi } else { Bam::Tep(tep) },
                    Some((t, _)) => {
                        let _ = self.doc_tb.send(crate::thong_bao::Viec::Xoa(t.id));
                        Bam::App(t.ma)
                    }
                    None => Bam::Thoi,
                }
            }
            Kieu::Quay => {
                if let Some(q) = &self.quay {
                    q.dung();
                }
                self.xem_vien();
                Bam::Thoi
            }
            // Trong bảng có nút dừng hẹn giờ.
            Kieu::Hen => Bam::Lich,
            Kieu::To if n == Nut::Tua => {
                if let (Some(r), Some(bai)) = (self.vien.nut.iter().find(|v| v.1 == n), nhac::NHAC.lock().unwrap().as_mut()) {
                    let ms = (((x - r.0.left) / (r.0.right - r.0.left)).clamp(0.0, 1.0) * bai.dai as f32) as u64;
                    bai.nhay(ms);
                    let _ = self.nhac.send(Lenh::Tua(ms));
                }
                self.lam_moi();
                self.xem_vien();
                Bam::Thoi
            }
            Kieu::To if n != Nut::Than => {
                let _ = self.nhac.send(match n { Nut::Lui => Lenh::Lui, Nut::Toi => Lenh::Toi, _ => Lenh::Phat });
                Bam::Thoi
            }
            Kieu::Nhac | Kieu::To => nhac::NHAC.lock().unwrap().as_ref().map_or(Bam::Thoi, |n| Bam::App(n.ma.clone())),
            _ => Bam::Lich,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::thanh::NhacHien;
    use crate::ve::Ve;

    #[test]
    fn chon_dung_kieu() {
        use BoCuc::*;
        let c = Canh { keo: false, bao: false, am: false, phat: false, to: false, re: false, ranh: Cach::Hien, thu: Cach::Hien, viec: Kieu::An };
        let hoi = |c| chon(MotThanh, c);
        assert_eq!((hoi(c), hoi(Canh { phat: true, ..c })), (Kieu::Gio, Kieu::Nhac));
        assert_eq!(hoi(Canh { am: true, phat: true, ..c }), Kieu::Am);
        assert_eq!(hoi(Canh { am: true, to: true, ..c }), Kieu::To, "lan chuot hay tam dung thi trinh phat van mo");
        let het = Canh { bao: true, am: true, phat: true, to: true, ..c };
        assert_eq!([MotThanh, BaCum].map(|b| (chon(b, het), chon(b, Canh { keo: true, ..het }))), [(Kieu::Bao, Kieu::Tha); 2]);
        assert_eq!(chon(BaCum, Canh { bao: false, ..het }), Kieu::An, "ba cum: chi hien khi co thong bao");
        let an = Canh { ranh: Cach::An, phat: true, to: true, ..c };
        assert_eq!([Canh { bao: true, ..an }, Canh { am: true, ..an }, an].map(hoi), [Kieu::Bao, Kieu::Am, Kieu::An], "tat luc ranh");
        // Đang quay thì lúc nào cũng thấy chỗ bấm dừng, trừ khi có thông báo; hẹn giờ thì nhường mức âm lượng.
        for b in [MotThanh, BaCum] {
            assert_eq!([true, false].map(|bao| chon(b, Canh { bao, thu: Cach::An, viec: Kieu::Quay, ..het })), [Kieu::Bao, Kieu::Quay]);
            assert_eq!(chon(b, Canh { phat: true, ranh: Cach::An, viec: Kieu::Hen, ..c }), Kieu::Hen);
        }
        assert_eq!(hoi(Canh { am: true, phat: true, viec: Kieu::Hen, ..c }), Kieu::Am);
        // Vạch mảnh: rê chuột lên thì mở ra, có thông báo hay đổi âm lượng thì vẫn hiện.
        for vach in [Canh { ranh: Cach::Vach, ..c }, Canh { thu: Cach::Vach, ..c }] {
            assert_eq!([vach, Canh { re: true, ..vach }, Canh { bao: true, ..vach }, Canh { am: true, ..vach }].map(hoi), [Kieu::Vach, Kieu::Gio, Kieu::Bao, Kieu::Am]);
        }
        assert_eq!((hoi(Canh { ranh: Cach::Vach, phat: true, ..c }), hoi(Canh { thu: Cach::Vach, phat: true, viec: Kieu::Hen, ..c })), (Kieu::Nhac, Kieu::Vach), "ranh thi van thay nhac, co cua so phong to thi khong");
        assert_eq!([false, true].map(|bao| hoi(Canh { bao, thu: Cach::An, phat: true, viec: Kieu::Hen, ..c })), [Kieu::An, Kieu::Bao]);
    }

    #[test]
    fn loi_nhac_o_lai_cho_toi_khi_bam() {
        assert!(hien_bao_lau(&ThongBao { nhac: Some(1), ..Default::default() }).as_secs() >= 60);
        assert!(hien_bao_lau(&ThongBao::default()).as_secs() <= 6);
    }

    #[test]
    fn bung_ra_co_do_nay() {
        let (a, b) = ((190.0, 34.0), (400.0, 80.0));
        assert_eq!((giua(a, b, 0.0), giua(a, b, 1.0), giua(a, b, 9.0)), (a, b, b));
        let rong: Vec<f32> = (0..=100).map(|i| giua(a, b, i as f32 / 100.0).0).collect();
        let dinh = rong.iter().cloned().fold(0.0, f32::max);
        assert!(dinh > 404.0 && dinh < 412.0, "nay nhe thoi: {dinh}");
        assert!((rong[99] - 400.0).abs() < 1.0, "het gio thi da dung yen, khong giat: {}", rong[99]);
        assert!((0..=100).all(|i| giua(b, a, i as f32 / 100.0).1 > 30.0), "thu lai khong bep");
    }

    #[test]
    fn nut_du_lon_va_nam_gon() {
        let v = Ve::mo().unwrap();
        let ve_thu = |kieu: Kieu, bao: Option<ThongBao>, re: Option<Nut>, d: &DuLieu| {
            let vien = Vien { kieu, bao: bao.map(|t| (t, Instant::now())), ..Vien::moi(HWND::default()) };
            let mut k = Khung::moi(&v, CaiDat::default().bang(), re, None);
            ve(&mut k, BoCuc::MotThanh, &vien, co(kieu), d, None);
            k.nut
        };
        let gon = |nut: &[(O, Nut)], (rong, cao): (f32, f32)| {
            for (i, (r, n)) in nut.iter().enumerate().filter(|n| n.1.1 != Nut::Than) {
                assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && r.left >= 0.0 && r.right <= rong && r.top >= 0.0 && r.bottom <= cao, "{n:?}");
                assert!(nut[i + 1..].iter().all(|(q, b)| *b == Nut::Than || r.right <= q.left || q.right <= r.left || r.bottom <= q.top), "{n:?} de len nut khac");
            }
        };
        for app in ["Zalo", "", "Một cái tên app dài lê thê không vừa chỗ"] {
            let t = ThongBao { app: app.into(), tieu_de: "a ".repeat(200), noi_dung: "b ".repeat(400), ..Default::default() };
            assert_eq!(ve_thu(Kieu::Bao, Some(t.clone()), None, &DuLieu::default()).len(), 1, "bam dau cung mo app");
            let nut = ve_thu(Kieu::Bao, Some(t), Some(Nut::Than), &DuLieu::default());
            assert_eq!(nut.iter().map(|n| n.1).collect::<Vec<_>>(), [Nut::Dong, Nut::Than]);
            gon(&nut, co(Kieu::Bao));
        }
        let d = DuLieu { nhac: Some(NhacHien { ten: "a ".repeat(200), cho: Some((36_000, 3)), tua: true, ..Default::default() }), ..Default::default() };
        let nut = ve_thu(Kieu::To, None, Some(Nut::Than), &d);
        assert_eq!(nut.iter().map(|n| n.1).collect::<Vec<_>>(), [Nut::Tua, Nut::Lui, Nut::Phat, Nut::Toi, Nut::Than]);
        gon(&nut, co(Kieu::To));
    }

    /// Vẽ mọi kiểu ra điểm ảnh BGRA để soi bằng mắt: `ANH=đường-dẫn cargo test ve_ra_anh -- --ignored`.
    #[test]
    #[ignore = "ghi file ảnh, chỉ chạy khi cần xem"]
    fn ve_ra_anh() {
        let (v, mut t) = (Ve::mo().unwrap(), crate::anh_chup::Tam::moi(440, 1560).unwrap());
        for p in t.diem().chunks_exact_mut(4) {
            p.copy_from_slice(&[0x8C, 0x6B, 0x5B, 255]);
        }
        let bao = ThongBao { app: "Zalo".into(), tieu_de: "Mẹ".into(), noi_dung: "Tối nay về ăn cơm nhé con, mẹ nấu canh chua cá lóc với thịt kho, nhớ mua thêm nước mắm".into(), ..Default::default() };
        let d = DuLieu { gio: "08:34:12".into(), ngay: "28/12/2026".into(), thu: "T2", ht: crate::he_thong::HeThong { loa: Some((28, false)), ..Default::default() }, nhac: Some(NhacHien { ten: "Nơi này có anh".into(), nghe_si: "Sơn Tùng M-TP".into(), dang: true, cho: Some((83, 260)), tua: true, ..Default::default() }), ..Default::default() };
        let mut y = 5;
        for (vai, (kieu, re, tuoi)) in [0.0, VAI].into_iter().flat_map(|vai| [(Kieu::Gio, None, 999), (Kieu::Nhac, None, 999), (Kieu::Am, None, 999), (Kieu::Bao, None, 60), (Kieu::Bao, None, 130), (Kieu::Bao, None, 270), (Kieu::Bao, None, 999), (Kieu::Bao, Some(Nut::Dong), 999), (Kieu::To, Some(Nut::Phat), 999), (Kieu::Quay, None, 999), (Kieu::Hen, None, 999), (Kieu::Tha, None, 999), (Kieu::Vach, None, 999)].map(|k| (vai, k))) {
            let vien = Vien { kieu, tu: co(Kieu::Gio), doi: (tuoi < 999).then(|| Instant::now() - Duration::from_millis(tuoi)), bao: Some((bao.clone(), Instant::now())), song: [0.5, 0.9, 0.6, 1.0, 0.4], quay: Some(Luc::Dang(72)), hen: Some(Instant::now() + Duration::from_secs(1500)), lech: vai, ..Vien::moi(HWND::default()) };
            let (rong, cao) = vien.co_nay();
            let x = (440.0 - rong - 2.0 * vai) as i32 / 2;
            let (w, h) = ((rong + 2.0 * vai).ceil() as i32, cao.ceil() as i32);
            let (nho, r) = (crate::anh_chup::Tam::moi(w, h).unwrap(), RECT { left: 0, top: 0, right: w, bottom: h });
            nho.chep(0, 0, t.dc, &RECT { left: x, top: y, right: x + w, bottom: y + h }).unwrap();
            let mut k = Khung::moi(&v, CaiDat::default().bang(), re, None);
            v.len_anh(nho.dc, r, |v| v.lech(vai, || ve(&mut k, BoCuc::MotThanh, &vien, (rong, cao), &d, None))).unwrap();
            t.chep(x, y, nho.dc, &r).unwrap();
            y += cao as i32 + 12;
        }
        std::fs::write(std::env::var("ANH").unwrap(), t.diem()).unwrap();
    }
}
