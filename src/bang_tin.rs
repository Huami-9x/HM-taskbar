//! Bảng mở ra khi bấm viên thuốc, đồng hồ hay nút chuông: thông báo, nhắc việc, ghi chú, kệ file, lịch có ngày âm và mấy nút nhanh.
//! Ý tưởng theo hòn đảo của PixelPerch (MIT, Copyright Rover1218), phần này viết mới.

use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::am_lich::{am_lich, jd};
use crate::cai_dat::{BoCuc, Dang};
use crate::dieu_khien::{self, Lenh, MAY, May, TIN_DK};
use crate::mau::chu_tren;
use crate::nhac_viec::{Hieu, hieu, ke, ra_giay, tu_giay};
use crate::o_go::{self, OGo, TIN_GO};
use crate::so_tay::{Ghi, Nhac, So};
use crate::thanh::{Nut as NutThanh, hinh_loa};
use crate::thong_bao::{self, DUOC, HANG, TAT, ThongBao};
use crate::ung_dung::{self, HINH};
use crate::ve::{Can, Huong, Khung, Net, O, di, o, tim};
use crate::vien::{HO, chuyen_dong, giua, khoa_hinh};
use crate::{App, HEN_CHUP, app, diem, doi_mic, gio_ngay, gio_viet_nam, he_thong, keo_tha, man_hinh, theo_doi_chuot, toi_app};

/// Đọc xong danh sách thông báo.
pub const TIN_MOI: u32 = WM_APP + 20;
const NHIP: usize = 1;
const BUNG: Duration = Duration::from_millis(400);
const RONG: f32 = 760.0;
const CAO: f32 = 564.0;
const DAU: f32 = 62.0;
/// Danh sách bên trái cao tới đây, dưới nó là hàng nút của trang.
const DAY: f32 = 330.0;
/// Bên trái là các trang, bên phải là lịch.
const CHIA: f32 = 428.0;
const LICH: f32 = 440.0;
/// Kiểu treo: vai loe ra ngoài chừng này.
const VAI: f32 = 16.0;
const O_NHAC: O = O { left: 14.0, top: DAY, right: CHIA - 98.0, bottom: DAY + 44.0 };
const O_GHI: O = O { left: 14.0, top: DAU + 2.0, right: CHIA - 14.0, bottom: DAY - 10.0 };

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Trang {
    #[default]
    ThongBao,
    Nhac,
    Ghi,
    Ke,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    Trang(Trang),
    /// Dòng thứ mấy của trang đang mở, và nút xoá của dòng đó.
    Muc(usize),
    Xoa(usize),
    /// Nút chính ở dưới danh sách: xoá hết thông báo, thêm việc, ghi chú mới, dọn kệ.
    Chinh,
    KeoHet,
    XongGhi,
    XoaGhi,
    /// Ô gõ chữ.
    Go,
    Lui,
    Toi,
    HomNay,
    Sang,
    Loa,
    CaiDat,
    Wifi,
    Bluetooth,
    Dem,
    Phien,
    Mic,
    Thuc,
    Hen,
    Chup,
}

pub struct Tin {
    pub h: HWND,
    mo: bool,
    dong_luc: Instant,
    tu_vien: bool,
    /// Nội dung nằm lệch sang phải bao nhiêu trong cửa sổ, nhường chỗ cho vai của kiểu treo.
    lech: f32,
    /// Đang bung ra từ viên thuốc, từ lúc nào.
    bung: Option<Instant>,
    trang: Trang,
    /// Lúc tới và nội dung, mới nhất trước; `None` là chưa đọc xong.
    ds: Option<Vec<(i64, ThongBao)>>,
    dau: usize,
    /// Ghi chú đang sửa.
    sua: Option<usize>,
    go: Option<OGo>,
    /// Câu nhắc việc đang gõ.
    cau: String,
    /// Ghi chú vừa bấm xoá lần đầu.
    hoi: Option<usize>,
    /// Tháng và năm đang xem.
    thang: (i32, i32),
    mic: Option<bool>,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
    phim: Option<Nut>,
    /// Đang giữ chuột trên thanh độ sáng hay âm lượng.
    keo: Option<Nut>,
    /// Đang giữ chuột trên file trong kệ, từ chỗ nào.
    nhac_len: Option<(Nut, f32, f32)>,
}

/// Những thứ nằm ngoài bảng mà bảng có hiện.
struct Canh<'a> {
    nay: Ngay,
    so: &'a So,
    may: May,
    loa: Option<(u32, bool)>,
    thuc: bool,
    hen: bool,
}

/// Ngày, tháng, năm.
type Ngay = (i32, i32, i32);

fn hom_nay() -> Ngay {
    let t = gio_viet_nam(unsafe { GetSystemTimeAsFileTime() });
    (t.wDay as i32, t.wMonth as i32, t.wYear as i32)
}

/// Giây tính từ 1970.
fn bay_gio() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)
}

fn doi_thang((thang, nam): (i32, i32), buoc: i32) -> (i32, i32) {
    let t = nam * 12 + thang - 1 + buoc;
    (t.rem_euclid(12) + 1, t.div_euclid(12))
}

/// Mùng một rơi vào cột nào (0 là thứ Hai), và tháng có mấy ngày.
fn khuon((thang, nam): (i32, i32)) -> (i32, i32) {
    let (dau, sau) = (jd(1, thang, nam), doi_thang((thang, nam), 1));
    (dau % 7, jd(1, sau.0, sau.1) - dau)
}

fn thu((ngay, thang, nam): Ngay) -> &'static str {
    ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"][jd(ngay, thang, nam) as usize % 7]
}

/// Mỗi trang thấy mấy dòng cùng lúc, và mỗi dòng cao bao nhiêu.
fn dong(t: Trang) -> (usize, f32) {
    if t == Trang::ThongBao { (4, 64.0) } else { (5, 48.0) }
}

/// Điểm bấm `x` trên thanh kéo `r` là bao nhiêu phần trăm.
fn phan_tram(r: &O, x: f32) -> u32 {
    let (tu, den) = (r.left + 46.0, r.right - 62.0);
    ((x - tu) / (den - tu) * 100.0).clamp(0.0, 100.0).round() as u32
}

/// Dòng chữ nhỏ phía trên ô gõ việc cần nhắc: câu đang gõ được hiểu thế nào.
fn doc_cau(cau: &str, nay: i64) -> String {
    let nay = tu_giay(nay);
    match hieu(cau, nay) {
        _ if cau.trim().is_empty() => "Ví dụ: 6 giờ chiều gọi mẹ, mai 9h họp".into(),
        Hieu::Duoc(luc, viec) => format!("Nhắc lúc {}: {viec}", ke(luc, nay.0)),
        Hieu::ThieuGio => "Cần thêm giờ, ví dụ: 6 giờ chiều".into(),
        Hieu::DaQua => "Giờ đó qua rồi".into(),
    }
}

/// Vẽ nội dung bảng. `phan` từ 0 tới 1 là đã bung được bao nhiêu.
fn ve(k: &mut Khung<Nut>, b: BoCuc, t: &Tin, c: &Canh, phan: f32) {
    let (goc, bo): (f32, f32) = if t.tu_vien { (28.0, 14.0) } else if b == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 22.0) };
    let (rong, cao) = giua((190.0, 34.0), (RONG, CAO), phan);
    let (rong, cao) = (rong.min(RONG), cao.min(CAO));
    let khung = o((RONG - rong) / 2.0, 0.0, rong, cao);
    let goc = goc.min(cao / 2.0);
    let treo = t.lech > 0.0;
    if treo {
        k.v.khoi_treo(khung, t.lech, goc, k.m.nen, k.m.vien);
    } else {
        k.v.dac(khung, goc, k.m.nen);
    }
    let v = k.v;
    v.trong_khung_bo(O { top: if treo { -goc } else { 0.0 }, ..khung }, goc, ((phan - 0.12) / 0.3).clamp(0.0, 1.0), || {
        cac_trang(k, t, c, bo);
        lich(k, t.thang, c, bo);
        nut_nhanh(k, t, c, bo);
    });
    if !treo {
        k.v.vien(khung, goc, 1.0, k.m.vien);
    }
}

/// Một dòng trong danh sách, đã sẵn chữ để vẽ.
struct Dong {
    khoa: Option<String>,
    hinh: char,
    tren: String,
    duoi: String,
    phai: String,
}

fn cac_dong(t: &Tin, c: &Canh) -> Vec<Dong> {
    let gio = unsafe { GetSystemTimeAsFileTime() };
    let trong = || Dong { khoa: None, hinh: ' ', tren: String::new(), duoi: String::new(), phai: String::new() };
    let thay = dong(t.trang).0;
    match t.trang {
        Trang::ThongBao => t.ds.iter().flatten().skip(t.dau).take(thay).map(|(luc, tb)| Dong { khoa: Some(khoa_hinh(&tb.ma)), hinh: '\u{EA8F}', tren: if tb.tieu_de.is_empty() { &tb.app } else { &tb.tieu_de }.clone(), duoi: tb.noi_dung.clone(), phai: gio_ngay(*luc, gio) }).collect(),
        Trang::Nhac => {
            let nay = jd(c.nay.0, c.nay.1, c.nay.2);
            c.so.nhac.iter().skip(t.dau).take(thay).map(|n| Dong { hinh: '\u{E823}', tren: n.viec.clone(), duoi: ke(tu_giay(n.luc), nay), ..trong() }).collect()
        }
        Trang::Ghi => c.so.ghi.iter().skip(t.dau).take(thay).map(|g| Dong { hinh: '\u{E70B}', tren: g.chu.lines().find(|d| !d.trim().is_empty()).unwrap_or_default().trim().into(), duoi: gio_ngay(g.luc, gio), ..trong() }).collect(),
        Trang::Ke => c.so.ke.iter().skip(t.dau).take(thay).map(|p| {
            let (thu_muc, ten) = p.rsplit_once('\\').filter(|x| !x.1.is_empty()).unwrap_or(("", p));
            Dong { khoa: Some(khoa_ke(p)), hinh: '\u{E8A5}', tren: ten.into(), duoi: thu_muc.into(), ..trong() }
        }).collect(),
    }
}

fn khoa_ke(p: &str) -> String {
    format!("ke:{p}")
}

fn cac_trang(k: &mut Khung<Nut>, t: &Tin, c: &Canh, bo: f32) {
    let m = k.m;
    for (i, (tr, ten)) in [(Trang::ThongBao, "Thông báo"), (Trang::Nhac, "Nhắc việc"), (Trang::Ghi, "Ghi chú"), (Trang::Ke, "Kệ file")].into_iter().enumerate() {
        let r = o(14.0 + i as f32 * 101.0, 12.0, 97.0, 44.0);
        k.bam(Nut::Trang(tr), r, bo);
        let dang = t.trang == tr;
        k.v.chu(ten, r, 14.0, if dang { Net::Dam } else { Net::Thuong }, Can::Giua, if dang { m.chu } else { m.phu });
        if dang {
            let dai = k.v.rong(ten, 14.0, Net::Dam);
            k.v.dac(o((r.left + r.right - dai) / 2.0, r.bottom - 6.0, dai, 2.0), 1.0, m.nhan);
        }
    }
    let nut_day = |k: &mut Khung<Nut>, n: Nut, phai: f32, chu: &str, chinh: bool| {
        let rong = k.v.rong(chu, 14.0, Net::Dam) + 32.0;
        k.nut_chu(n, o(phai - rong, DAY, rong, 44.0), bo, chu, chinh);
        phai - rong - 8.0
    };
    let o_go = |k: &mut Khung<Nut>, r: O| {
        k.v.dac(r, bo, m.nen2);
        k.v.vien(r, bo, 1.5, m.nhan);
        k.vien_phim(Nut::Go, r, bo);
        k.nut.push((r, Nut::Go));
    };
    if t.trang == Trang::Ghi && let Some(i) = t.sua {
        o_go(k, O_GHI);
        let phai = nut_day(k, Nut::XongGhi, CHIA - 14.0, "Xong", true);
        nut_day(k, Nut::XoaGhi, phai, if t.hoi == Some(i) { "Bấm lần nữa để xoá" } else { "Xoá" }, false);
        return;
    }

    let (thay, cao) = dong(t.trang);
    let tong = t.so(c.so);
    for (n, d) in cac_dong(t, c).into_iter().enumerate() {
        let (i, y) = (t.dau + n, DAU + n as f32 * cao);
        let giua = y + cao / 2.0;
        let xoa = o(CHIA - 56.0, giua - 22.0, 44.0, 44.0);
        // Nút nằm trên dòng nên phải đứng trước dòng trong danh sách chỗ bấm.
        k.nut.push((xoa, Nut::Xoa(i)));
        let hang = o(8.0, y + 1.0, CHIA - 16.0, cao - 2.0);
        // Việc cần nhắc thì không có gì để mở.
        if t.trang != Trang::Nhac {
            k.bam(Nut::Muc(i), hang, bo);
        }
        let mut phai = xoa.left - 6.0;
        if t.trang == Trang::Ghi && t.hoi == Some(i) {
            // Ghi chú xoá là mất hẳn nên hỏi lại.
            let r = O { left: xoa.right - 142.0, ..xoa };
            k.nut.retain(|n| n.1 != Nut::Xoa(i));
            k.nut.insert(0, (r, Nut::Xoa(i)));
            k.v.dac(r, bo, m.dam);
            k.v.chu("Bấm lần nữa để xoá", r, 13.0, Net::Dam, Can::Giua, chu_tren(m.dam));
            k.vien_phim(Nut::Xoa(i), r, bo);
            phai = r.left - 6.0;
        } else {
            let re = k.re == Some(Nut::Xoa(i));
            if re {
                k.v.dac(xoa, bo, m.nen2.pha(m.chu, 0.12));
            }
            k.v.hinh('\u{E711}', xoa, 12.0, if re { m.chu } else { m.phu });
            k.vien_phim(Nut::Xoa(i), xoa, bo);
        }
        let canh = if t.trang == Trang::ThongBao { 36.0 } else { 28.0 };
        let anh = o(38.0 - canh / 2.0, giua - canh / 2.0, canh, canh);
        match d.khoa.and_then(|k| HINH.lock().unwrap().get(&k).cloned()) {
            Some(a) => k.v.trong_khung_bo(anh, if t.trang == Trang::ThongBao { 9.0 } else { 0.0 }, 1.0, || k.v.anh(&a, anh)),
            None => k.v.hinh(d.hinh, anh, canh * 0.6, m.nhan),
        }
        let dai = if d.phai.is_empty() { 0.0 } else { k.v.rong(&d.phai, 12.0, Net::Thuong) + 4.0 };
        k.v.chu(&d.phai, o(phai - dai, giua - 21.0, dai, 22.0), 12.0, Net::Thuong, Can::Phai, m.phu);
        let mot = d.duoi.is_empty();
        k.v.chu_gon(&d.tren, o(68.0, if mot { giua - 11.0 } else { giua - 21.0 }, phai - dai - 10.0 - 68.0, 22.0), 14.0, Net::Dam, false, m.chu);
        k.v.chu_gon(&d.duoi, o(68.0, giua + 1.0, phai - 68.0, 18.0), 13.0, Net::Thuong, false, m.phu);
    }
    if tong > thay {
        let (cao, dai) = (thay as f32 * cao, (thay as f32 / tong as f32 * thay as f32 * cao).max(28.0));
        k.v.dac(o(CHIA - 6.0, DAU + (cao - dai) * t.dau as f32 / (tong - thay) as f32, 3.0, dai), 1.5, m.phu);
    }
    if tong == 0 {
        let chu: &[&str] = match t.trang {
            Trang::ThongBao if !DUOC.load(Relaxed) => &["Windows chưa cho app đọc thông báo"],
            Trang::ThongBao => if t.ds.is_some() { &["Không có thông báo nào"] } else { &[] },
            Trang::Nhac => &["Chưa có việc nào cần nhắc"],
            Trang::Ghi => &["Chưa có ghi chú nào"],
            Trang::Ke => &["Kéo file thả vào viên thuốc hay thanh để cất tạm,", "lúc cần thì kéo từ đây ra."],
        };
        for (i, c) in chu.iter().enumerate() {
            k.v.chu(c, o(0.0, 170.0 + i as f32 * 22.0, CHIA, 22.0), 14.0, Net::Thuong, Can::Giua, m.phu);
        }
    }
    match t.trang {
        Trang::ThongBao if tong > 0 => _ = nut_day(k, Nut::Chinh, CHIA - 14.0, "Xoá hết", false),
        Trang::Nhac => {
            k.v.chu_gon(&doc_cau(&t.cau, bay_gio()), o(22.0, DAY - 25.0, CHIA - 44.0, 20.0), 13.0, Net::Thuong, false, m.phu);
            o_go(k, O_NHAC);
            k.nut_chu(Nut::Chinh, o(CHIA - 90.0, DAY, 76.0, 44.0), bo, "Thêm", true);
        }
        Trang::Ghi => _ = nut_day(k, Nut::Chinh, CHIA - 14.0, "Ghi chú mới", true),
        Trang::Ke if tong > 0 => {
            let phai = nut_day(k, Nut::Chinh, CHIA - 14.0, "Dọn kệ", false);
            if tong > 1 {
                nut_day(k, Nut::KeoHet, phai, "Kéo tất cả", false);
            }
        }
        _ => {}
    }
}

fn lich(k: &mut Khung<Nut>, xem: (i32, i32), c: &Canh, bo: f32) {
    let (m, nay) = (k.m, c.nay);
    k.v.dac(o(CHIA + 1.0, 20.0, 1.0, 362.0), 0.0, m.vien);
    let rong = RONG - 14.0 - LICH;
    k.v.chu(&format!("Tháng {}, {}", xem.0, xem.1), o(LICH + 8.0, 14.0, 200.0, 44.0), 16.0, Net::Dam, Can::Trai, m.chu);
    for (n, hinh, x) in [(Nut::Lui, '\u{E76B}', RONG - 106.0), (Nut::Toi, '\u{E76C}', RONG - 58.0)] {
        let r = o(x, 14.0, 44.0, 44.0);
        k.bam(n, r, bo);
        k.v.hinh(hinh, r, 13.0, m.chu);
    }
    let cot = rong / 7.0;
    for (i, t) in ["T2", "T3", "T4", "T5", "T6", "T7", "CN"].into_iter().enumerate() {
        k.v.chu(t, o(LICH + i as f32 * cot, DAU, cot, 22.0), 12.0, Net::Dam, Can::Giua, m.phu);
    }
    let (lech, so) = khuon(xem);
    let dau = jd(1, xem.0, xem.1);
    for ngay in 1..=so {
        let i = lech + ngay - 1;
        let (x, y) = (LICH + (i % 7) as f32 * cot, 86.0 + (i / 7) as f32 * 42.0);
        let la_nay = (ngay, xem.0, xem.1) == nay;
        if la_nay {
            k.v.dac(o(x + (cot - 40.0) / 2.0, y + 1.0, 40.0, 40.0), 12.0, m.dam);
        }
        let al = am_lich(ngay, xem.0, xem.1);
        let (chu, phu) = if la_nay { (chu_tren(m.dam), chu_tren(m.dam)) } else { (m.chu, if matches!(al.ngay, 1 | 15) { m.nhan } else { m.phu }) };
        k.v.chu(&ngay.to_string(), o(x, y + 3.0, cot, 20.0), 14.0, if la_nay { Net::Dam } else { Net::Thuong }, Can::Giua, chu);
        k.v.chu(&if al.ngay == 1 { format!("1/{}", al.thang) } else { al.ngay.to_string() }, o(x, y + 22.0, cot, 15.0), 11.0, Net::Thuong, Can::Giua, phu);
        // Chấm nhỏ: hôm đó có việc cần nhắc.
        if c.so.nhac.iter().any(|n| tu_giay(n.luc).0 == dau + ngay - 1) {
            let mau = if la_nay { chu_tren(m.dam) } else { m.nhan };
            k.v.tron((x + cot / 2.0 + 14.0, y + 9.0), 2.5, mau, mau);
        }
    }
    let al = am_lich(nay.0, nay.1, nay.2);
    let r = o(LICH, 340.0, rong, 44.0);
    k.bam(Nut::HomNay, r, bo);
    k.v.chu(&format!("{} {}/{}, âm lịch {}/{}{}", thu(nay), nay.0, nay.1, al.ngay, al.thang, if al.nhuan { " nhuận" } else { "" }), r, 14.0, Net::Thuong, Can::Giua, m.chu);
}

fn nut_nhanh(k: &mut Khung<Nut>, t: &Tin, c: &Canh, bo: f32) {
    let m = k.m;
    k.v.dac(o(14.0, 391.0, RONG - 28.0, 1.0), 0.0, m.vien);
    let (tat, may) = (c.loa.is_some_and(|l| l.1), c.may);
    for (n, x, hinh, muc, khong) in [(Nut::Sang, 14.0, '\u{E706}', may.sang, if may.xong { "Không chỉnh được độ sáng" } else { "Độ sáng" }), (Nut::Loa, 358.0, hinh_loa(c.loa), c.loa.map(|l| l.0), "Không có loa")] {
        let r = o(x, 402.0, 336.0, 44.0);
        k.v.vien(r, bo, 1.0, m.vien);
        k.v.hinh(hinh, o(x + 12.0, r.top, 24.0, 44.0), 16.0, if muc.is_some() { m.chu } else { m.phu });
        let Some(muc) = muc else {
            k.v.chu(khong, o(x + 46.0, r.top, 270.0, 44.0), 13.0, Net::Thuong, Can::Trai, m.phu);
            continue;
        };
        let (tu, den) = (r.left + 46.0, r.right - 62.0);
        let toi = tu + (den - tu) * muc.min(100) as f32 / 100.0;
        let mau = if n == Nut::Loa && tat { m.phu } else { m.nhan };
        k.v.dac(o(tu, r.top + 20.0, den - tu, 4.0), 2.0, m.vien);
        k.v.dac(o(tu, r.top + 20.0, toi - tu, 4.0), 2.0, mau);
        k.v.tron((toi, r.top + 22.0), if k.re == Some(n) || t.keo == Some(n) { 8.0 } else { 6.0 }, mau, mau);
        k.v.chu(&format!("{muc}%"), o(den + 6.0, r.top, 46.0, 44.0), 13.0, Net::Dam, Can::Phai, m.chu);
        k.vien_phim(n, r, bo);
        k.nut.push((r, n));
    }
    let r = o(RONG - 58.0, 402.0, 44.0, 44.0);
    k.bam(Nut::CaiDat, r, bo);
    k.v.vien(r, bo, 1.0, m.vien);
    k.v.hinh('\u{E713}', r, 16.0, m.chu);
    for (i, (n, hinh, chu, bat)) in o_bat_tat(t, c).into_iter().enumerate() {
        let r = o(14.0 + (i % 4) as f32 * 185.0, 454.0 + (i / 4) as f32 * 52.0, O_RONG, 44.0);
        let mau = if bat == Some(true) { chu_tren(m.dam) } else if bat.is_none() { m.phu } else { m.chu };
        if bat == Some(true) {
            k.v.dac(r, bo, m.dam);
            if k.re == Some(n) {
                k.v.vien(r, bo, 2.0, m.chu);
            }
            k.vien_phim(n, r, bo);
            k.nut.push((r, n));
        } else {
            k.bam(n, r, bo);
            k.v.vien(r, bo, 1.0, m.vien);
        }
        let dai = k.v.rong(&chu, 13.0, Net::Dam);
        let x = r.left + (O_RONG - 24.0 - dai) / 2.0;
        k.v.hinh(hinh, o(x, r.top, 16.0, 44.0), 15.0, mau);
        k.v.chu(&chu, o(x + 24.0, r.top, dai + 4.0, 44.0), 13.0, Net::Dam, Can::Trai, mau);
    }
}

const O_RONG: f32 = 177.0;

/// Tám ô bấm: hình, chữ, và đang bật hay không (`None` là máy không có).
fn o_bat_tat(t: &Tin, c: &Canh) -> [(Nut, char, String, Option<bool>); 8] {
    let may = |ten: &str, bat: Option<bool>| match bat {
        Some(b) => format!("{ten}: {}", if b { "bật" } else { "tắt" }),
        // Chưa đọc xong thì mới chỉ có tên.
        None if c.may.wifi.or(c.may.bluetooth).or(c.may.dem).or(c.may.phien).is_none() && !c.may.xong => ten.into(),
        None => format!("Không có {ten}"),
    };
    let khong = |ten: &str, bat: Option<bool>| if bat.is_none() && c.may.xong { format!("{ten}: lỗi") } else { may(ten, bat) };
    [
        (Nut::Wifi, '\u{E701}', may("Wi-Fi", c.may.wifi), c.may.wifi),
        (Nut::Bluetooth, '\u{E702}', may("Bluetooth", c.may.bluetooth), c.may.bluetooth),
        (Nut::Dem, '\u{E708}', khong("Ánh sáng đêm", c.may.dem), c.may.dem),
        (Nut::Phien, '\u{E7ED}', khong("Không làm phiền", c.may.phien), c.may.phien),
        (Nut::Mic, '\u{E720}', match t.mic { Some(true) => "Mic đang tắt", Some(false) => "Tắt mic", None => "Không có mic" }.into(), t.mic),
        (Nut::Thuc, '\u{E7B3}', if c.thuc { "Đang giữ máy thức" } else { "Giữ máy thức" }.into(), Some(c.thuc)),
        (Nut::Hen, '\u{E916}', if c.hen { "Dừng tập trung" } else { "Tập trung 25 phút" }.into(), Some(c.hen)),
        (Nut::Chup, '\u{E722}', "Chụp màn hình".into(), Some(false)),
    ]
}

impl Tin {
    pub fn moi(h: HWND) -> Tin {
        Tin { h, mo: false, dong_luc: Instant::now(), tu_vien: false, lech: 0.0, bung: None, trang: Trang::ThongBao, ds: None, dau: 0, sua: None, go: None, cau: String::new(), hoi: None, thang: (1, 2027), mic: None, nut: Vec::new(), re: None, phim: None, keo: None, nhac_len: None }
    }

    /// Trang đang mở có mấy dòng.
    fn so(&self, so: &So) -> usize {
        match self.trang {
            Trang::ThongBao => self.ds.as_ref().map_or(0, Vec::len),
            Trang::Nhac => so.nhac.len(),
            Trang::Ghi => so.ghi.len(),
            Trang::Ke => so.ke.len(),
        }
    }

    fn cuon(&mut self, buoc: isize, so: &So) {
        (self.dau, self.re) = (self.dau.saturating_add_signed(buoc).min(self.so(so).saturating_sub(dong(self.trang).0)), None);
    }
}

/// `tu_vien`: bung ra từ viên thuốc ở mép trên; không thì hiện ngay trên thanh.
pub fn mo(tu_vien: bool) {
    // Hỏi mic trước, vì trong lúc hỏi Windows có thể gửi tin khác tới app.
    let mic = he_thong::mic(None);
    app(|a| a.mo_tin(tu_vien, mic));
}

impl App {
    fn mo_tin(&mut self, tu_vien: bool, mic: Option<bool>) {
        if self.tin.mo || self.tin.dong_luc.elapsed() < Duration::from_millis(250) {
            return self.dong_tin();
        }
        self.hen_goi_y(false);
        let nay = hom_nay();
        let t = &mut self.tin;
        t.tu_vien = tu_vien && self.c.bo_cuc == BoCuc::MotThanh;
        t.lech = if t.tu_vien && self.c.dang == Dang::Treo { VAI } else { 0.0 };
        t.bung = (t.tu_vien && chuyen_dong()).then(Instant::now);
        (t.mo, t.trang, t.ds, t.dau, t.thang, t.mic, t.re, t.phim, t.hoi, t.keo, t.nhac_len) = (true, Trang::ThongBao, None, 0, (nay.1, nay.2), mic, None, None, None, None, None);
        let h = t.h;
        dieu_khien::lam(Lenh::Xem, h);
        self.doc_lai_tin();
        self.ve_tin();
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(h);
            if self.tin.bung.is_some() {
                SetTimer(Some(h), NHIP, 10, None);
            }
        }
    }

    pub fn dong_tin(&mut self) {
        if std::mem::take(&mut self.tin.mo) {
            self.cat_ghi();
            (self.tin.dong_luc, self.tin.ds, self.tin.go, self.tin.cau, self.tin.bung) = (Instant::now(), None, None, String::new(), None);
            unsafe {
                let _ = KillTimer(Some(self.tin.h), NHIP);
                let _ = ShowWindow(self.tin.h, SW_HIDE);
            }
        }
    }

    /// Có thông báo mới tới trong lúc bảng đang mở thì đọc lại danh sách.
    pub fn doc_lai_tin(&self) {
        if self.tin.mo {
            let _ = self.doc_tb.send(thong_bao::Viec::Xem(self.tin.h.0 as isize));
        }
    }

    pub fn luu_so(&mut self) {
        if let Err(e) = self.so.luu() {
            self.nhan("Không lưu được sổ tay", &e.to_string(), "");
        }
    }

    /// Thôi sửa ghi chú: cất chữ trong ô gõ rồi ghi ra file nếu có đổi.
    fn cat_ghi(&mut self) {
        let Some(i) = self.tin.sua.take() else { return };
        let chu = self.tin.go.as_ref().map(OGo::chu).or_else(|| Some(self.so.d.ghi.get(i)?.chu.clone()));
        self.so.d.sua_ghi(i, chu.unwrap_or_default(), bay_gio());
        self.luu_so();
    }

    fn sang_trang(&mut self, t: Trang) {
        self.cat_ghi();
        (self.tin.trang, self.tin.dau, self.tin.hoi) = (t, 0, None);
        self.tin.cau.clear();
    }

    /// Bảng đang mở thì sang trang Kệ file; trả về bảng có đang mở không.
    pub fn xem_ke(&mut self) -> bool {
        if self.tin.mo {
            if self.tin.trang != Trang::Ke {
                self.sang_trang(Trang::Ke);
            }
            self.tin.cuon(0, &self.so.d);
            self.ve_tin();
        }
        self.tin.mo
    }

    /// Việc nào tới giờ thì đưa lên viên thuốc, ở đó tới khi người dùng bấm.
    pub fn nhac_viec(&mut self) {
        let nay = bay_gio();
        let ds = self.so.d.toi_gio(nay);
        if ds.is_empty() {
            return;
        }
        let gio = unsafe { GetSystemTimeAsFileTime() };
        for n in ds {
            let noi_dung = format!("Nhắc lúc {}", gio_ngay(n.luc, gio));
            HANG.lock().unwrap().push_back(ThongBao { app: "Nhắc việc".into(), tieu_de: n.viec, noi_dung, tep: Some(String::new()), nhac: Some(n.luc), ..Default::default() });
        }
        let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
        self.luu_so();
    }

    /// Trước khi thoát: lưu ghi chú đang gõ, và để lại những lời nhắc người dùng chưa bấm.
    pub fn cat_so(&mut self) {
        self.dong_tin();
        let cho = self.vien.bao.take().map(|b| b.0).into_iter().chain(HANG.lock().unwrap().drain(..)).filter_map(|t| Some(Nhac { luc: t.nhac?, viec: t.tieu_de })).collect::<Vec<_>>();
        cho.into_iter().for_each(|n| self.so.d.them_nhac(n));
        let _ = self.so.luu();
    }

    /// Gọi mỗi giây và mỗi khi có gì đổi; bảng đang đóng thì không làm gì.
    pub fn ve_tin(&mut self) {
        if !self.tin.mo {
            return;
        }
        let tl = self.ti_le;
        let r = if self.tin.tu_vien {
            let m = man_hinh(self.thanh);
            let treo = self.tin.lech > 0.0;
            let (rong, cao, tren) = (((RONG + 2.0 * self.tin.lech) * tl).ceil() as i32, (CAO * tl).ceil() as i32, m.top + if treo { 0 } else { (HO * tl).round() as i32 });
            let trai = (m.left + m.right - rong) / 2;
            RECT { left: trai, top: tren, right: trai + rong, bottom: tren + cao }
        } else {
            let tam = self.cho_nut(NutThanh::Gio).or(self.cho_nut(NutThanh::ThongBao)).map_or(self.vung.right, |r| (r.left + r.right) / 2);
            self.tren_thanh(tam, RONG, CAO)
        };
        let phan = self.tin.bung.map_or(1.0, |t| t.elapsed().as_secs_f32() / BUNG.as_secs_f32()).min(1.0);
        if phan >= 1.0 && self.tin.bung.take().is_some() {
            let _ = unsafe { KillTimer(Some(self.tin.h), NHIP) };
        }
        self.dat_go(r);
        let t = &self.tin;
        let can: Vec<(String, Option<String>)> = match t.trang {
            Trang::ThongBao => t.ds.iter().flatten().skip(t.dau).take(dong(t.trang).0).map(|(_, tb)| (khoa_hinh(&tb.ma), ung_dung::muc_cua_ma(&tb.ma))).collect(),
            Trang::Ke => self.so.d.ke.iter().skip(t.dau).take(dong(t.trang).0).map(|p| (khoa_ke(p), Some(p.clone()))).collect(),
            _ => Vec::new(),
        };
        for (khoa, muc) in can {
            // Hình nào không lấy được thì năm giây mới xin lại.
            if !HINH.lock().unwrap().contains_key(&khoa) && self.xin_hinh.get(&khoa).is_none_or(|t| t.elapsed() > Duration::from_secs(5)) && let Some(muc) = muc {
                let _ = self.viec.send(ung_dung::Viec::Hinh { khoa: khoa.clone(), muc, ghim: true, cua_so: None, canh: (36.0 * tl).round() as i32 });
                self.xin_hinh.insert(khoa, Instant::now());
            }
        }
        let c = Canh { nay: hom_nay(), so: &self.so.d, may: *MAY.lock().unwrap(), loa: self.d.ht.loa, thuc: self.thuc, hen: self.vien.hen.is_some() };
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(t.h, r, tl, |v| {
            let mut k = Khung::moi(v, self.c.bang(), t.re, t.phim);
            v.lech(t.lech, || ve(&mut k, self.c.bo_cuc, t, &c, phan));
            nut = k.nut;
        });
        self.tin.nut = nut;
        self.bo_ve_hong(xong);
    }

    /// Mở, dời hay cất ô gõ chữ cho khớp với trang đang xem. `r` là chỗ của bảng trên màn hình.
    fn dat_go(&mut self, r: RECT) {
        let (t, tl) = (&mut self.tin, self.ti_le);
        let (cho, nhieu) = match t.trang {
            _ if t.bung.is_some() => return,
            Trang::Nhac => (o(O_NHAC.left + 12.0, O_NHAC.top + 12.0, O_NHAC.right - O_NHAC.left - 24.0, 20.0), false),
            Trang::Ghi if t.sua.is_some() => (o(O_GHI.left + 12.0, O_GHI.top + 10.0, O_GHI.right - O_GHI.left - 24.0, O_GHI.bottom - O_GHI.top - 20.0), true),
            _ => {
                if t.go.take().is_some() {
                    let _ = unsafe { SetForegroundWindow(t.h) };
                }
                return;
            }
        };
        let doi = |v: f32, goc: i32| goc + (v * tl).round() as i32;
        let vung = RECT { left: doi(cho.left + t.lech, r.left), top: doi(cho.top, r.top), right: doi(cho.right + t.lech, r.left), bottom: doi(cho.bottom, r.top) };
        if t.go.as_ref().is_some_and(|g| g.vung == vung && g.nhieu == nhieu) {
            return;
        }
        // Từ ô ghi chú sang ô nhắc việc thì không mang chữ theo.
        let chu = match (t.go.take().filter(|g| g.nhieu == nhieu), t.sua) {
            (Some(g), _) => g.chu(),
            (None, Some(i)) => self.so.d.ghi.get(i).map(|g| g.chu.clone()).unwrap_or_default(),
            _ => t.cau.clone(),
        };
        t.go = OGo::mo(t.h, vung, nhieu, &chu, &self.c.bang(), tl);
        if let Some(g) = &t.go {
            g.vao();
        }
    }

    fn go_tin(&mut self, v: VIRTUAL_KEY) -> Option<Nut> {
        let huong = match v {
            VK_ESCAPE if self.tin.sua.is_some() => return Some(Nut::XongGhi),
            VK_ESCAPE => {
                self.dong_tin();
                return None;
            }
            VK_RETURN | VK_SPACE => return self.tin.phim,
            VK_NEXT => return Some(Nut::Toi),
            VK_PRIOR => return Some(Nut::Lui),
            VK_LEFT | VK_RIGHT if matches!(self.tin.phim, Some(Nut::Sang | Nut::Loa)) => {
                self.nhich(self.tin.phim.unwrap_or(Nut::Loa), if v == VK_RIGHT { 5 } else { -5 });
                return None;
            }
            VK_TAB if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 => Huong::Truoc,
            VK_LEFT => Huong::Truoc,
            VK_TAB | VK_RIGHT => Huong::Sau,
            VK_UP => Huong::Len,
            VK_DOWN => Huong::Xuong,
            _ => return None,
        };
        self.di_tin(huong);
        None
    }

    fn di_tin(&mut self, huong: Huong) {
        let t = &mut self.tin;
        // Đang ở danh sách thì lên xuống từng dòng, hết chỗ nhìn thấy thì cuộn.
        let ke = match (t.phim, huong) {
            (Some(Nut::Muc(i) | Nut::Xoa(i)), Huong::Len) => i.checked_sub(1),
            (Some(Nut::Muc(i) | Nut::Xoa(i)), Huong::Xuong) => Some(i + 1).filter(|i| *i < t.so(&self.so.d)),
            _ => None,
        };
        if let Some(i) = ke {
            t.dau = t.dau.clamp((i + 1).saturating_sub(dong(t.trang).0), i);
            t.phim = Some(if t.trang == Trang::Nhac { Nut::Xoa(i) } else { Nut::Muc(i) });
        } else {
            t.phim = di(&t.nut, t.phim, huong);
        }
        self.ve_tin();
    }

    /// Đặt độ sáng hay âm lượng; hiện số mới ngay, không đợi máy làm xong.
    fn dat_muc(&mut self, n: Nut, v: u32) {
        if n == Nut::Sang {
            let mut m = MAY.lock().unwrap();
            if m.sang.is_none_or(|cu| cu == v) {
                return;
            }
            m.sang = Some(v);
            drop(m);
            dieu_khien::lam(Lenh::Sang(v), self.tin.h);
        } else {
            self.d.ht.loa = Some((v, false));
            let _ = self.loa.send(he_thong::Tin::Dat(v as f32 / 100.0));
        }
        self.ve_tin();
    }

    fn nhich(&mut self, n: Nut, buoc: i32) {
        let cu = if n == Nut::Sang { MAY.lock().unwrap().sang } else { self.d.ht.loa.map(|l| l.0) };
        if let Some(cu) = cu {
            self.dat_muc(n, cu.saturating_add_signed(buoc).min(100));
        }
    }

    fn keo_muc(&mut self, x: f32) {
        if let Some((r, n)) = self.tin.nut.iter().find(|n| Some(n.1) == self.tin.keo).copied() {
            self.dat_muc(n, phan_tram(&r, x));
        }
    }

    fn them_viec(&mut self) {
        if let Hieu::Duoc(luc, viec) = hieu(&self.tin.cau, tu_giay(bay_gio())) {
            self.so.d.them_nhac(Nhac { luc: ra_giay(luc), viec });
            self.luu_so();
            self.tin.cau.clear();
            if let Some(g) = &self.tin.go {
                g.dat("");
            }
        }
        if let Some(g) = &self.tin.go {
            g.vao();
        }
    }

    fn xoa_muc(&mut self, i: usize) {
        match self.tin.trang {
            Trang::ThongBao => {
                if let Some(ds) = self.tin.ds.as_mut().filter(|d| i < d.len()) {
                    let _ = self.doc_tb.send(thong_bao::Viec::Xoa(ds.remove(i).1.id));
                }
            }
            Trang::Nhac if i < self.so.d.nhac.len() => _ = self.so.d.nhac.remove(i),
            Trang::Ghi if self.tin.hoi != Some(i) => {
                self.tin.hoi = Some(i);
                return;
            }
            Trang::Ghi if i < self.so.d.ghi.len() => _ = self.so.d.ghi.remove(i),
            Trang::Ke if i < self.so.d.ke.len() => _ = self.so.d.ke.remove(i),
            _ => {}
        }
        self.tin.hoi = None;
        self.tin.cuon(0, &self.so.d);
        self.luu_so();
    }

    fn bam_chinh(&mut self) {
        match self.tin.trang {
            Trang::ThongBao => {
                let _ = self.doc_tb.send(thong_bao::Viec::XoaHet);
                self.tin.ds = Some(Vec::new());
            }
            Trang::Nhac => return self.them_viec(),
            Trang::Ghi => {
                self.so.d.ghi.insert(0, Ghi { luc: bay_gio(), chu: String::new() });
                self.tin.sua = Some(0);
            }
            Trang::Ke => {
                self.so.d.ke.clear();
                self.luu_so();
            }
        }
        (self.tin.phim, self.tin.hoi) = (None, None);
        self.tin.cuon(0, &self.so.d);
    }

    fn doi_may(&mut self, n: Nut) {
        let m = *MAY.lock().unwrap();
        let l = match n {
            Nut::Wifi => m.wifi.map(|b| Lenh::Wifi(!b)),
            Nut::Bluetooth => m.bluetooth.map(|b| Lenh::Bluetooth(!b)),
            Nut::Dem => m.dem.map(|b| Lenh::Dem(!b)),
            _ => m.phien.map(|b| Lenh::Phien(!b)),
        };
        if let Some(l) = l {
            dieu_khien::lam(l, self.tin.h);
        }
    }
}

fn bam(n: Nut) {
    // Bấm chỗ khác thì thôi hỏi lại chuyện xoá.
    app(|a| if !matches!(n, Nut::Xoa(_) | Nut::XoaGhi) { a.tin.hoi = None });
    match n {
        Nut::Muc(i) => {
            enum Mo {
                App(String),
                Tep(String),
            }
            let mo = app(|a| match a.tin.trang {
                Trang::ThongBao => {
                    let t = a.tin.ds.as_ref()?.get(i)?.1.clone();
                    let _ = a.doc_tb.send(thong_bao::Viec::Xoa(t.id));
                    a.dong_tin();
                    Some(Mo::App(t.ma))
                }
                Trang::Ghi => {
                    a.tin.sua = Some(i);
                    None
                }
                Trang::Ke => {
                    let p = a.so.d.ke.get(i)?.clone();
                    a.dong_tin();
                    Some(Mo::Tep(p))
                }
                Trang::Nhac => None,
            });
            match mo.flatten() {
                Some(Mo::App(ma)) => toi_app(&ma),
                Some(Mo::Tep(p)) => ung_dung::mo_app(p),
                None => {}
            }
        }
        Nut::Mic => {
            let mic = doi_mic();
            app(|a| a.tin.mic = mic);
        }
        Nut::Chup => {
            app(|a| {
                a.dong_tin();
                unsafe { SetTimer(Some(a.thanh), HEN_CHUP, 300, None) };
            });
        }
        Nut::CaiDat => {
            app(|a| {
                a.dong_tin();
                a.mo_cai_dat();
            });
        }
        _ => {
            app(|a| match n {
                Nut::Trang(t) => a.sang_trang(t),
                Nut::Xoa(i) => a.xoa_muc(i),
                Nut::Chinh => a.bam_chinh(),
                Nut::Go => {
                    if let Some(g) = &a.tin.go {
                        g.vao();
                    }
                }
                Nut::XongGhi => a.cat_ghi(),
                Nut::XoaGhi => {
                    if a.tin.hoi.is_none() {
                        a.tin.hoi = a.tin.sua;
                    } else if let Some(i) = a.tin.sua.take() {
                        a.xoa_muc(i);
                    }
                }
                Nut::Lui => a.tin.thang = doi_thang(a.tin.thang, -1),
                Nut::Toi => a.tin.thang = doi_thang(a.tin.thang, 1),
                Nut::HomNay => {
                    let nay = hom_nay();
                    a.tin.thang = (nay.1, nay.2);
                }
                Nut::Wifi | Nut::Bluetooth | Nut::Dem | Nut::Phien => a.doi_may(n),
                Nut::Thuc => a.doi_thuc(),
                Nut::Hen => a.doi_hen(),
                // Kéo chứ không bấm.
                _ => {}
            });
        }
    }
    app(App::ve_tin);
}

/// Bắt đầu kéo file từ kệ ra ngoài; trở về khi đã thả.
fn keo_ra(h: HWND, n: Nut) {
    let tep = app(|a| match n {
        Nut::Muc(i) => a.so.d.ke.get(i).cloned().into_iter().collect::<Vec<_>>(),
        _ => a.so.d.ke.clone(),
    })
    .unwrap_or_default();
    let (co, mat): (Vec<_>, Vec<_>) = tep.into_iter().partition(|t| std::path::Path::new(t).exists());
    if !mat.is_empty() {
        app(|a| {
            a.so.d.ke.retain(|k| !mat.contains(k));
            a.luu_so();
            a.tin.cuon(0, &a.so.d);
            a.nhan(&format!("{} file không còn ở chỗ cũ", mat.len()), "Đã bỏ khỏi kệ", "");
            a.ve_tin();
        });
    }
    if !co.is_empty() {
        keo_tha::keo_ra(h, &co);
    }
}

pub extern "system" fn tin_bang_tin(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cho = |a: &App| {
        let (x, y) = diem(lp, a.ti_le);
        (x - a.tin.lech, y)
    };
    let duoi = |a: &App| {
        let (x, y) = cho(a);
        tim(&a.tin.nut, x, y)
    };
    let re = |a: &mut App, n| {
        if a.tin.re != n {
            a.tin.re = n;
            a.ve_tin();
        }
    };
    match tin {
        TIN_MOI => {
            app(|a| {
                if a.tin.mo {
                    a.tin.ds = Some(std::mem::take(&mut TAT.lock().unwrap()));
                    a.tin.cuon(0, &a.so.d);
                    a.ve_tin();
                }
            });
        }
        TIN_DK | WM_TIMER => _ = app(App::ve_tin),
        TIN_GO => match wp.0 {
            o_go::DOI => {
                app(|a| {
                    if a.tin.trang == Trang::Nhac && let Some(g) = &a.tin.go {
                        a.tin.cau = g.chu();
                        a.ve_tin();
                    }
                });
            }
            o_go::XONG => bam(if app(|a| a.tin.sua.is_some()) == Some(true) { Nut::XongGhi } else { Nut::Chinh }),
            o_go::THOI => {
                if let Some(n) = app(|a| a.go_tin(VK_ESCAPE)).flatten() {
                    bam(n);
                }
            }
            // Ô gõ vừa cất đi hay vừa thay bằng ô mới cũng báo tin này, lúc đó bảng hoặc ô mới của nó đang ở trước.
            o_go::ROI if unsafe { [GetForegroundWindow(), GetWindow(GetForegroundWindow(), GW_OWNER).unwrap_or_default()] }.contains(&h) => {}
            o_go::ROI => _ = app(App::dong_tin),
            ma => {
                let _ = unsafe { SetForegroundWindow(h) };
                app(|a| {
                    a.tin.phim = Some(Nut::Go);
                    a.di_tin(if ma == o_go::SAU { Huong::Sau } else { Huong::Truoc });
                });
            }
        },
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            let ra = app(|a| {
                let (x, y) = cho(a);
                // Cửa sổ khác giành mất chuột thì không có tin thả ra.
                if wp.0 & 1 == 0 {
                    a.tin.keo = None;
                }
                if a.tin.keo.is_some() {
                    a.keo_muc(x);
                    return None;
                }
                if let Some((n, cx, cy)) = a.tin.nhac_len.filter(|_| wp.0 & 1 != 0) {
                    return ((x - cx).abs().max((y - cy).abs()) > 5.0).then(|| {
                        a.tin.nhac_len = None;
                        n
                    });
                }
                let n = tim(&a.tin.nut, x, y);
                re(a, n);
                None
            });
            if let Some(n) = ra.flatten() {
                let _ = unsafe { ReleaseCapture() };
                keo_ra(h, n);
            }
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_MOUSEWHEEL => {
            // Tin này mang toạ độ màn hình.
            let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let _ = unsafe { ScreenToClient(h, &mut p) };
            let len = (wp.0 >> 16) as i16 > 0;
            app(|a| {
                let (x, y) = (p.x as f32 / a.ti_le - a.tin.lech, p.y as f32 / a.ti_le);
                match tim(&a.tin.nut, x, y) {
                    Some(n @ (Nut::Sang | Nut::Loa)) => return a.nhich(n, if len { 2 } else { -2 }),
                    _ if y > 390.0 => return,
                    // Lăn trên lịch thì sang tháng khác, còn lại thì cuộn danh sách.
                    _ if x > CHIA => a.tin.thang = doi_thang(a.tin.thang, if len { -1 } else { 1 }),
                    _ => a.tin.cuon(if len { -1 } else { 1 }, &a.so.d),
                }
                a.ve_tin();
            });
        }
        WM_LBUTTONDOWN => {
            let keo = app(|a| {
                let ((x, y), n) = (cho(a), duoi(a));
                a.tin.keo = n.filter(|n| matches!(n, Nut::Sang | Nut::Loa));
                a.tin.nhac_len = n.filter(|n| a.tin.trang == Trang::Ke && matches!(n, Nut::Muc(_) | Nut::KeoHet)).map(|n| (n, x, y));
                a.keo_muc(x);
                // Kéo nhanh ra khỏi bảng thì tin chuột vẫn phải về đây.
                a.tin.keo.is_some() || a.tin.nhac_len.is_some()
            });
            if keo == Some(true) {
                unsafe { SetCapture(h) };
            }
        }
        WM_LBUTTONUP => {
            let n = app(|a| {
                (a.tin.phim, a.tin.nhac_len) = (None, None);
                let keo = a.tin.keo.take().is_some();
                duoi(a).filter(|_| !keo)
            });
            let _ = unsafe { ReleaseCapture() };
            if let Some(n) = n.flatten() {
                bam(n);
            }
        }
        // Giữ Enter ở nút xoá không được xoá liền một mạch.
        WM_KEYDOWN if lp.0 >> 30 & 1 != 0 && [VK_RETURN.0, VK_SPACE.0].contains(&(wp.0 as u16)) => {}
        WM_KEYDOWN => {
            if let Some(n) = app(|a| a.go_tin(VIRTUAL_KEY(wp.0 as u16))).flatten() {
                bam(n);
            }
        }
        // Sang ô gõ chữ của chính bảng này thì không phải là rời đi.
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE && unsafe { GetWindow(HWND(lp.0 as *mut _), GW_OWNER) }.ok() != Some(h) => crate::roi_di(h, wp, lp, App::dong_tin),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::ve::Ve;

    fn day(so: usize) -> Tin {
        let tb = |i: usize| (1_798_000_000, ThongBao { id: i as u32, app: "Zalo".into(), tieu_de: ["Mẹ", ""][i % 2].into(), noi_dung: "Tối nay về ăn cơm nhé con, mẹ nấu canh chua cá lóc với thịt kho".into(), ..Default::default() });
        Tin { ds: Some((0..so).map(tb).collect()), thang: (12, 2026), mic: Some(true), ..Tin::moi(HWND::default()) }
    }

    fn so(n: usize) -> So {
        let luc = |i: usize| 1_798_455_600 + i as i64 * 40_000;
        So {
            ke: (0..n).map(|i| format!("D:\\Ảnh\\Chuyến đi {i}\\ảnh số {i}.png")).collect(),
            nhac: (0..n).map(|i| Nhac { luc: luc(i), viec: "Gọi mẹ".into() }).collect(),
            ghi: (0..n).map(|i| Ghi { luc: luc(i), chu: "\nĐi chợ mua cá\nrau".into() }).collect(),
        }
    }

    fn canh(so: &So, may: May) -> Canh<'_> {
        Canh { nay: (28, 12, 2026), so, may, loa: Some((46, false)), thuc: false, hen: true }
    }

    const DU: May = May { xong: true, sang: Some(75), wifi: Some(false), bluetooth: Some(true), dem: Some(true), phien: Some(false) };

    #[test]
    fn lich_dung_cot_dung_ngay() {
        assert_eq!([(12, 2026), (2, 2027), (2, 2028), (3, 2026)].map(khuon), [(1, 31), (0, 28), (1, 29), (6, 31)]);
        assert_eq!((doi_thang((12, 2026), 1), doi_thang((1, 2027), -1), doi_thang((6, 2026), -18)), ((1, 2027), (12, 2026), (12, 2024)));
        assert_eq!([(28, 12, 2026), (3, 1, 2027)].map(thu), ["Thứ Hai", "Chủ Nhật"]);
    }

    #[test]
    fn nut_du_lon_va_khong_de_nhau() {
        let v = Ve::mo().unwrap();
        for trang in [Trang::ThongBao, Trang::Nhac, Trang::Ghi, Trang::Ke] {
            for (n, may, hoi, sua) in [(0, May::default(), None, None), (3, May { xong: true, ..Default::default() }, Some(1), None), (40, DU, None, Some(0))] {
                let s = so(n);
                // Tháng 8/2026 trải đủ sáu hàng.
                let t = Tin { trang, hoi, sua: sua.filter(|_| trang == Trang::Ghi), thang: (8, 2026), dau: n.saturating_sub(dong(trang).0), ..day(n) };
                let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
                ve(&mut k, BoCuc::BaCum, &t, &canh(&s, may), 1.0);
                let dong = if t.sua.is_some() { 0 } else { n.min(dong(trang).0) };
                assert_eq!(k.nut.iter().filter(|n| matches!(n.1, Nut::Xoa(_))).count(), dong, "{trang:?}");
                for (i, (r, n)) in k.nut.iter().enumerate() {
                    assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && r.left >= 0.0 && r.right <= RONG && r.bottom <= CAO, "{trang:?} {n:?}");
                    let khac = |q: &O| r.right <= q.left || q.right <= r.left || r.bottom <= q.top || q.bottom <= r.top;
                    assert!(k.nut[i + 1..].iter().all(|(q, b)| khac(q) || matches!((n, b), (Nut::Xoa(x), Nut::Muc(y)) if x == y)), "{trang:?}: {n:?} de len nut khac");
                }
                for (n, _, chu, _) in o_bat_tat(&t, &canh(&s, may)) {
                    assert!(v.rong(&chu, 13.0, Net::Dam) <= O_RONG - 24.0 - 10.0, "{n:?}: {chu} khong vua o");
                }
            }
        }
    }

    #[test]
    fn cuon_khong_qua_cuoi() {
        let mut t = day(8);
        for (buoc, dau) in [(1, 1), (9, 4), (-1, 3), (-9, 0)] {
            t.cuon(buoc, &So::default());
            assert_eq!(t.dau, dau);
        }
        (t.trang, t.dau) = (Trang::Ke, 4);
        t.cuon(0, &so(6));
        assert_eq!(t.dau, 1);
        t.cuon(1, &So::default());
        assert_eq!(t.dau, 0);
    }

    #[test]
    fn keo_thanh_va_doc_cau() {
        let r = o(14.0, 402.0, 336.0, 44.0);
        assert_eq!([0.0, 60.0, 174.0, 288.0, 400.0].map(|x| phan_tram(&r, x)), [0, 0, 50, 100, 100]);
        // 10 giờ sáng thứ Hai 28/12/2026.
        let nay = 1_798_426_800;
        assert_eq!(doc_cau("6h chiều gọi mẹ", nay), "Nhắc lúc 18:00 hôm nay: Gọi mẹ");
        assert!(doc_cau(" ", nay).starts_with("Ví dụ") && doc_cau("gọi mẹ", nay).starts_with("Cần thêm giờ") && doc_cau("8h sáng nay họp", nay).starts_with("Giờ đó"));
    }

    /// Vẽ ra điểm ảnh BGRA để soi bằng mắt: `ANH=đường-dẫn cargo test bang_tin::tests::ve_ra_anh -- --ignored`.
    #[test]
    #[ignore = "ghi file ảnh, chỉ chạy khi cần xem"]
    fn ve_ra_anh() {
        DUOC.store(true, Relaxed);
        let (v, mut a) = (Ve::mo().unwrap(), crate::anh_chup::Tam::moi(1600, 1740).unwrap());
        let s = so(7);
        let khong = So::default();
        for (i, (t, so, may)) in [
            (Tin { tu_vien: true, re: Some(Nut::Muc(1)), ..day(9) }, &s, DU),
            (Tin { tu_vien: true, lech: VAI, trang: Trang::Nhac, cau: "6h chiều gọi mẹ".into(), ..day(0) }, &s, DU),
            (Tin { trang: Trang::Ghi, hoi: Some(2), ..day(0) }, &s, May { sang: None, dem: None, ..DU }),
            (Tin { trang: Trang::Ke, re: Some(Nut::Sang), thang: (8, 2026), ..day(0) }, &s, DU),
            (Tin { trang: Trang::Ghi, sua: Some(0), ..day(0) }, &s, May::default()),
            (Tin { trang: Trang::Ke, ..day(0) }, &khong, May { xong: true, ..Default::default() }),
        ].into_iter().enumerate() {
            let (x, y) = (8 + (i % 2) as i32 * 798, 6 + (i / 2) as i32 * 578);
            let nho = crate::anh_chup::Tam::moi((RONG + 2.0 * t.lech) as i32, CAO as i32).unwrap();
            let r = RECT { left: 0, top: 0, right: (RONG + 2.0 * t.lech) as i32, bottom: CAO as i32 };
            let mut k = Khung::moi(&v, CaiDat::default().bang(), t.re, None);
            v.len_anh(nho.dc, r, |v| v.lech(t.lech, || ve(&mut k, BoCuc::MotThanh, &t, &canh(so, may), 1.0))).unwrap();
            a.chep(x, y, nho.dc, &r).unwrap();
        }
        std::fs::write(std::env::var("ANH").unwrap(), a.diem()).unwrap();
    }
}
