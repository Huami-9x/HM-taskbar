//! Chụp màn hình: lớp phủ cả màn hình để chọn vùng và vẽ lên ảnh, thanh công cụ, ảnh ghim.
//! Số đo theo mẫu đã duyệt `mau-giao-dien/mau-giao-dien.html`. Ảnh chỉ nằm trong RAM cho tới khi người dùng bấm Lưu.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, Result, w};

use crate::anh_chup::{self, Tam, cao, rong};
use crate::cai_dat::BoCuc;
use crate::mau::{Mau, chu_tren};
use crate::thanh::{rong_goi_y, ve_goi_y};
use crate::thong_bao::{HANG, ThongBao};
use crate::ung_dung::pid_cua;
use crate::ve::{Can, Khung, Net, O, Ve, o, tim};
use crate::quay::{self, Quay};
use crate::{App, TIN_CUON, TIN_QUAY, app, cuon, diem, doc_chu, gui, man_hinh, menu, theo_doi_chuot};

pub const LOP_GHIM: PCWSTR = w!("ThanhRieng.Ghim");
/// Đọc chữ xong. Gửi cho lớp phủ.
const TIN_DOC_XONG: u32 = WM_APP + 9;
/// Hoàn tác được bấy nhiêu bước; mỗi bước giữ một mảnh ảnh cũ trong RAM.
const SO_LUI: usize = 20;
/// Chỗ trống giữa thanh công cụ và vùng chọn, và chiều cao của nhãn cỡ vùng.
const HO: f32 = 18.0;
const NHAN: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CheDo {
    Vung,
    CuaSo,
    Het,
    Doc,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CongCu {
    But,
    MuiTen,
    Khung,
    Chu,
    Mo,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    CheDo(CheDo),
    /// Mở hoặc cất hàng công cụ vẽ.
    Ve,
    Cong(CongCu),
    Mau(usize),
    Lui,
    Ghim,
    Luu,
    /// Chụp cả trang dài.
    Cuon,
    Quay,
    Chep,
    Huy,
}

const MAU: [(Mau, &str); 5] = [(Mau(0xE81123), "Đỏ"), (Mau(0xFFB900), "Vàng"), (Mau(0x00CC6A), "Xanh lá"), (Mau(0x0078D4), "Xanh dương"), (Mau(0xFFFFFF), "Trắng")];

type Diem = (i32, i32);

enum Keo {
    /// Kéo vùng mới từ điểm này.
    Moi(Diem),
    /// Kéo mép (-1, 0, 1 theo từng chiều) từ điểm `tu`; (0, 0) là dời cả vùng.
    Doi { mep: (i8, i8), tu: Diem, goc: RECT },
    /// Nét đang vẽ. Trừ bút, các nét khác chỉ cần điểm đầu và điểm cuối.
    Ve(Vec<(f32, f32)>),
}

/// Một lần chụp. Mọi toạ độ là điểm ảnh, tính từ góc trên bên trái của màn hình.
pub struct Chup {
    m: RECT,
    tl: f32,
    /// Ảnh chụp, nét vẽ ghi thẳng vào đây.
    goc: Tam,
    toi: Tam,
    dem: Tam,
    /// Khung các cửa sổ lúc chụp, cái trên cùng đứng đầu.
    cua_so: Vec<RECT>,
    che_do: CheDo,
    vung: Option<RECT>,
    /// Cửa sổ đang có chuột ở trên, khi chọn theo cửa sổ.
    tro: Option<RECT>,
    keo: Option<Keo>,
    cong_cu: Option<CongCu>,
    mau: usize,
    /// Mảnh ảnh trước mỗi nét, để hoàn tác.
    lui: Vec<(RECT, Tam)>,
    chu: Option<(Diem, String)>,
    /// Lời nhắn hiện ở chỗ nhãn cỡ vùng.
    tin: Option<String>,
    doc: Option<Receiver<String>>,
    /// Chỗ khác nền tối ở lần vẽ trước.
    cu: RECT,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
    phim: Option<Nut>,
    truoc: HWND,
}

fn chuan(a: Diem, b: Diem, (rong, cao): Diem) -> RECT {
    RECT { left: a.0.min(b.0).clamp(0, rong), top: a.1.min(b.1).clamp(0, cao), right: a.0.max(b.0).clamp(0, rong), bottom: a.1.max(b.1).clamp(0, cao) }
}

/// Điểm nằm ở mép nào của vùng: -1, 0, 1 theo từng chiều, (0, 0) là bên trong. Ở ngoài hẳn thì không có.
fn mep(r: &RECT, (x, y): Diem, gan: i32) -> Option<(i8, i8)> {
    if x < r.left - gan || x > r.right + gan || y < r.top - gan || y > r.bottom + gan {
        return None;
    }
    let ben = |v: i32, a: i32, b: i32| {
        let (a, b) = ((v - a).abs(), (v - b).abs());
        if a.min(b) > gan { 0 } else if a <= b { -1 } else { 1 }
    };
    Some((ben(x, r.left, r.right), ben(y, r.top, r.bottom)))
}

fn doi_vung(r: &RECT, mep: (i8, i8), (dx, dy): Diem, co: Diem) -> RECT {
    if mep == (0, 0) {
        let (dx, dy) = (dx.clamp(-r.left, co.0 - r.right), dy.clamp(-r.top, co.1 - r.bottom));
        return RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
    }
    let (mut a, mut b) = ((r.left, r.top), (r.right, r.bottom));
    match mep.0 {
        -1 => a.0 += dx,
        1 => b.0 += dx,
        _ => {}
    }
    match mep.1 {
        -1 => a.1 += dy,
        1 => b.1 += dy,
        _ => {}
    }
    chuan(a, b, co)
}

fn giao(a: &RECT, b: &RECT) -> RECT {
    let r = RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    if r.left < r.right && r.top < r.bottom { r } else { RECT::default() }
}

fn gop(a: &RECT, b: &RECT) -> RECT {
    match (*a == RECT::default(), *b == RECT::default()) {
        (true, _) => *b,
        (_, true) => *a,
        _ => RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) },
    }
}

fn no(r: &RECT, them: i32) -> RECT {
    RECT { left: r.left - them, top: r.top - them, right: r.right + them, bottom: r.bottom + them }
}

fn trong(r: &RECT, (x, y): Diem) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Khung bao quanh nét vẽ, tính cả bề dày và đầu mũi tên.
fn bao_net(d: &[(f32, f32)], tl: f32) -> RECT {
    let (mut a, mut b) = (d[0], d[0]);
    for p in d {
        a = (a.0.min(p.0), a.1.min(p.1));
        b = (b.0.max(p.0), b.1.max(p.1));
    }
    no(&RECT { left: a.0 as i32, top: a.1 as i32, right: b.0 as i32, bottom: b.1 as i32 }, (24.0 * tl) as i32)
}

/// Góc trên bên trái của thanh công cụ. Bố cục một thanh: giữa mép trên. Bố cục ba cụm: ngay dưới vùng chọn,
/// hết chỗ thì lên trên, vẫn không đủ thì nằm trong vùng.
fn cho_thanh(b: BoCuc, vung: Option<RECT>, (w, h): Diem, (rong, cao): Diem, tl: f32) -> Diem {
    let (ho, nhan) = ((HO * tl) as i32, (NHAN * tl) as i32);
    let giua = |a: i32, b: i32| ((a + b - w) / 2).min(rong - w - ho).max(ho);
    match vung {
        _ if b == BoCuc::MotThanh => ((rong - w) / 2, 0),
        None => (giua(0, rong), cao - h - ho),
        Some(r) => {
            let y = if r.bottom + ho * 2 + h <= cao {
                r.bottom + ho
            } else if r.top >= nhan + ho * 2 + h {
                r.top - nhan - ho - h
            } else {
                r.bottom - ho - h
            };
            (giua(r.left, r.right), y)
        }
    }
}

/// Khung cửa sổ đang thấy trên màn hình `m`, không tính bóng đổ.
fn cac_cua_so(m: &RECT) -> Vec<RECT> {
    extern "system" fn mot(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let ds = &mut *(l.0 as *mut Vec<RECT>);
            // Bảng phụ và lớp phủ trong suốt của app khác thì bỏ qua, kẻo che mất cửa sổ thật.
            let kieu = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || pid_cua(h) == std::process::id() || [WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE].into_iter().any(|k| kieu.contains(k)) {
                return true.into();
            }
            let (mut giau, mut r) = (0u32, RECT::default());
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut giau).cast(), 4);
            if giau == 0 && DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).is_ok() {
                let mut ten = [0u16; 32];
                let n = GetClassNameW(h, &mut ten) as usize;
                if !["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&ten[..n]).as_str()) {
                    ds.push(r);
                }
            }
            true.into()
        }
    }
    let mut ds: Vec<RECT> = Vec::new();
    let _ = unsafe { EnumWindows(Some(mot), LPARAM(&raw mut ds as isize)) };
    ds.iter().map(|r| giao(r, m)).filter(|r| rong(r) >= 24 && cao(r) >= 24).map(|r| RECT { left: r.left - m.left, top: r.top - m.top, right: r.right - m.left, bottom: r.bottom - m.top }).collect()
}

fn net_ve(v: &Ve, c: CongCu, d: &[(f32, f32)], tl: f32, m: Mau) {
    let (a, b, day) = (d[0], d[d.len() - 1], 4.0 * tl);
    let khung = O { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) };
    match c {
        CongCu::But => v.duong_gay(d, day, m),
        CongCu::MuiTen => {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let dai = dx.hypot(dy).max(1.0);
            let (ux, uy, l) = (dx / dai, dy / dai, (18.0 * tl).min(dai));
            let canh = |s: f32| (b.0 - l * (ux * 0.85 + s * uy * 0.5), b.1 - l * (uy * 0.85 - s * ux * 0.5));
            v.duong_gay(&[a, b], day, m);
            v.duong_gay(&[canh(1.0), b, canh(-1.0)], day, m);
        }
        CongCu::Khung => v.vien(khung, 4.0 * tl, day, m),
        CongCu::Mo => v.vien(khung, 1.0, 2.0 * tl, m),
        CongCu::Chu => {}
    }
}

fn co_chu(tl: f32) -> f32 {
    22.0 * tl
}

fn ve_chu(v: &Ve, (x, y): Diem, t: &str, tl: f32, m: Mau) {
    let co = co_chu(tl);
    v.chu(t, o(x as f32, y as f32 - co * 0.7, 8000.0, co * 1.4), co, Net::Dam, Can::Trai, m);
}

impl Chup {
    fn moi(m: RECT, tl: f32) -> Result<Chup> {
        let truoc = unsafe { GetForegroundWindow() };
        let goc = anh_chup::chup(&m)?;
        Ok(Chup { m, tl, toi: goc.toi()?, dem: Tam::moi(goc.rong, goc.cao)?, goc, cua_so: cac_cua_so(&m), che_do: CheDo::Vung, vung: None, tro: None, keo: None, cong_cu: None, mau: 0, lui: Vec::new(), chu: None, tin: None, doc: None, cu: RECT { right: rong(&m), bottom: cao(&m), ..Default::default() }, nut: Vec::new(), re: None, phim: None, truoc })
    }

    fn co(&self) -> Diem {
        (self.goc.rong, self.goc.cao)
    }

    fn het(&self) -> RECT {
        RECT { left: 0, top: 0, right: self.goc.rong, bottom: self.goc.cao }
    }

    /// Phần sáng lên: vùng đã chọn, không thì cửa sổ đang trỏ vào.
    fn hien(&self) -> Option<RECT> {
        self.vung.or(self.tro)
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.tl).round() as i32
    }

    /// Giữ lại mảnh ảnh cũ ở `r` (chỉ trong vùng chọn) rồi cho `f` sửa lên ảnh.
    fn sua(&mut self, r: RECT, f: impl FnOnce(&mut Tam, RECT)) {
        let r = giao(&r, &self.vung.unwrap_or(self.het()));
        if r == RECT::default() {
            return;
        }
        let Ok(cu) = self.goc.cat(&r) else {
            self.tin = Some("Hết bộ nhớ, chưa vẽ được".into());
            return;
        };
        if self.lui.len() == SO_LUI {
            self.lui.remove(0);
        }
        self.lui.push((r, cu));
        f(&mut self.goc, r);
    }

    fn hoan_tac(&mut self) {
        if let Some((r, t)) = self.lui.pop() {
            let _ = self.goc.chep(r.left, r.top, t.dc, &RECT { right: t.rong, bottom: t.cao, ..Default::default() });
        }
    }

    /// Ghi chữ đang gõ vào ảnh.
    fn xong_chu(&mut self, v: &Ve) {
        let Some((p, t)) = self.chu.take().filter(|c| !c.1.trim().is_empty()) else { return };
        let (tl, m, co) = (self.tl, MAU[self.mau].0, co_chu(self.tl));
        let r = RECT { left: p.0, top: p.1 - co as i32, right: p.0 + (v.rong(&t, co, Net::Dam) + co) as i32, bottom: p.1 + co as i32 };
        self.sua(r, |goc, r| _ = v.len_anh(goc.dc, r, |v| ve_chu(v, p, &t, tl, m)));
    }

    fn xong_net(&mut self, v: &Ve, d: &[(f32, f32)]) {
        let Some(c) = self.cong_cu else { return };
        let (tl, m, r) = (self.tl, MAU[self.mau].0, bao_net(d, self.tl));
        if c == CongCu::Mo {
            let o = self.px(16.0);
            let r = chuan((d[0].0 as i32, d[0].1 as i32), (d[d.len() - 1].0 as i32, d[d.len() - 1].1 as i32), self.co());
            self.sua(r, |goc, r| goc.lam_mo(&r, o));
        } else {
            self.sua(r, |goc, r| _ = v.len_anh(goc.dc, r, |v| net_ve(v, c, d, tl, m)));
        }
    }

    /// Dựng lại phần `ban` của lớp phủ.
    fn dung(&self, v: &Ve, m: &crate::mau::Bang, ban: &RECT) -> Result<()> {
        self.dem.chep(ban.left, ban.top, self.toi.dc, ban)?;
        let Some(r) = self.hien() else { return Ok(()) };
        let sang = giao(&r, ban);
        if sang != RECT::default() {
            self.dem.chep(sang.left, sang.top, self.goc.dc, &sang)?;
        }
        let tl = self.tl;
        let rf = O { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 };
        v.len_anh(self.dem.dc, *ban, |v| {
            v.trong_khung(rf, || {
                if let (Some(Keo::Ve(d)), Some(c)) = (&self.keo, self.cong_cu) {
                    net_ve(v, c, d, tl, if c == CongCu::Mo { m.nhan } else { MAU[self.mau].0 });
                }
                if let Some((p, t)) = &self.chu {
                    ve_chu(v, *p, t, tl, MAU[self.mau].0);
                    let (x, co) = (p.0 as f32 + v.rong(t, co_chu(tl), Net::Dam) + 2.0, co_chu(tl) * 0.6);
                    v.duong((x, p.1 as f32 - co), (x, p.1 as f32 + co), 2.0 * tl, MAU[self.mau].0);
                }
            });
            let day = 2.0 * tl;
            v.vien(O { left: rf.left - day, top: rf.top - day, right: rf.right + day, bottom: rf.bottom + day }, 1.0, day, m.nhan);
            if self.vung.is_some() && self.keo.is_none() {
                for p in [(rf.left, rf.top), (rf.right, rf.top), (rf.left, rf.bottom), (rf.right, rf.bottom)] {
                    v.tron(p, 6.0 * tl, m.nhan, m.nhan);
                    v.tron(p, 4.0 * tl, Mau(0xFFFFFF), Mau(0xFFFFFF));
                }
            }
            let t = self.tin.clone().unwrap_or_else(|| format!("{} × {}", rong(&r), cao(&r)));
            let (rn, co) = (v.rong(&t, 14.0 * tl, Net::Thuong) + 20.0 * tl, 27.0 * tl);
            let y = if rf.top >= NHAN * tl { rf.top - NHAN * tl } else { rf.top + 8.0 * tl };
            let x = (rf.left + if rf.top >= NHAN * tl { 0.0 } else { 8.0 * tl }).min(self.goc.rong as f32 - rn);
            let k = o(x, y, rn, co);
            v.dac(k, 6.0 * tl, m.nen);
            v.chu(&t, k, 14.0 * tl, Net::Thuong, Can::Giua, m.chu);
        })
    }

    /// Chỗ có gì đó khác nền tối. Nhãn có thể dài hơn vùng chọn, nên chừa thêm bên phải.
    fn cho_ve(&self) -> RECT {
        let Some(r) = self.hien() else { return RECT::default() };
        let r = no(&r, self.px(NHAN + 6.0));
        let r = RECT { left: r.left.min(self.goc.rong - self.px(420.0)), right: r.right + self.px(420.0), ..r };
        giao(&r, &self.het())
    }
}

/// Một món trên thanh công cụ: nút (hình, chữ), vạch ngăn, hoặc lời dẫn.
enum Mon {
    Nut(Nut, char, &'static str),
    Ke,
    Loi(&'static str),
}

fn hang(c: Option<CongCu>) -> Vec<Vec<Mon>> {
    use Mon::*;
    let mut h = vec![vec![
        Nut(self::Nut::CheDo(CheDo::Vung), '\u{E7A8}', "Vùng"),
        Nut(self::Nut::CheDo(CheDo::CuaSo), '\u{E737}', "Cửa sổ"),
        Nut(self::Nut::CheDo(CheDo::Het), '\u{E9A6}', "Cả màn hình"),
        Nut(self::Nut::CheDo(CheDo::Doc), '\u{E8D2}', "Lấy chữ"),
        Ke,
        Nut(self::Nut::Ve, '\u{E70F}', ""),
        Nut(self::Nut::Cong(CongCu::Mo), '\u{E727}', ""),
        Nut(self::Nut::Ghim, '\u{E718}', ""),
        Nut(self::Nut::Luu, '\u{E74E}', ""),
        Ke,
        Nut(self::Nut::Cuon, '\u{EC8F}', ""),
        Nut(self::Nut::Quay, '\u{E714}', ""),
        Ke,
        Nut(self::Nut::Chep, ' ', "Chép ảnh"),
        Nut(self::Nut::Huy, '\u{E711}', ""),
    ]];
    let lui = Nut(self::Nut::Lui, '\u{E7A7}', "Hoàn tác");
    match c {
        None => {}
        Some(CongCu::Mo) => h.push(vec![Loi("Kéo qua chỗ cần che"), Ke, lui]),
        Some(_) => {
            let mut d = vec![Nut(self::Nut::Cong(CongCu::But), '\u{E76D}', "Bút"), Nut(self::Nut::Cong(CongCu::MuiTen), '\u{E72A}', "Mũi tên"), Nut(self::Nut::Cong(CongCu::Khung), '\u{E739}', "Khung"), Nut(self::Nut::Cong(CongCu::Chu), '\u{E8E9}', "Chữ"), Ke];
            d.extend((0..MAU.len()).map(|i| Nut(self::Nut::Mau(i), ' ', "")));
            d.extend([Ke, lui]);
            h.push(d);
        }
    }
    h
}

fn rong_mon(v: &Ve, m: &Mon) -> f32 {
    match m {
        Mon::Nut(Nut::Chep, _, t) => v.rong(t, 14.0, Net::Dam) + 32.0,
        Mon::Nut(_, _, "") => 44.0,
        Mon::Nut(_, _, t) => v.rong(t, 14.0, Net::Dam) + 54.0,
        Mon::Ke => 17.0,
        Mon::Loi(t) => v.rong(t, 14.0, Net::Thuong) + 28.0,
    }
}

fn rong_hang(v: &Ve, h: &[Mon]) -> f32 {
    h.iter().map(|m| rong_mon(v, m) + 4.0).sum::<f32>() - 4.0
}

/// Cỡ thanh công cụ. Đang cầm công cụ vẽ thì có thêm một hàng.
fn co_thanh(v: &Ve, c: Option<CongCu>) -> (f32, f32) {
    let h = hang(c);
    (h.iter().map(|h| rong_hang(v, h)).fold(0.0, f32::max) + 16.0, 58.0 + (h.len() - 1) as f32 * 48.0)
}

fn ve_thanh(k: &mut Khung<Nut>, b: BoCuc, dang: impl Fn(Nut) -> bool, c: Option<CongCu>, (r, h): (f32, f32)) {
    let mot = b == BoCuc::MotThanh;
    let (m, bo) = (k.m, if mot { 8.0 } else { 22.0 });
    let (nen, bon) = if mot { (o(0.0, -20.0, r, h + 20.0), 16.0) } else { (o(0.0, 0.0, r, h), 29.0) };
    k.v.dac(nen, bon, m.nen);
    k.v.vien(nen, bon, 1.0, m.vien);
    for (i, mon) in hang(c).into_iter().enumerate() {
        let (mut x, y) = ((r - rong_hang(k.v, &mon)) / 2.0, 7.0 + i as f32 * 48.0);
        for mo in mon {
            let w = rong_mon(k.v, &mo);
            let q = o(x, y, w, 44.0);
            x += w + 4.0;
            match mo {
                Mon::Ke => k.v.dac(o(q.left + 8.0, y + 9.0, 1.0, 26.0), 0.0, m.vien),
                Mon::Loi(t) => k.v.chu(t, q, 14.0, Net::Thuong, Can::Giua, m.phu),
                Mon::Nut(n, hinh, t) => {
                    k.nut.push((q, n));
                    let (re, bat) = (k.re == Some(n), dang(n));
                    if let Nut::Mau(i) = n {
                        let tam = (q.left + 22.0, y + 22.0);
                        k.v.tron(tam, 10.0, MAU[i].0, MAU[i].0);
                        k.v.cung(tam, 10.5, 1.0, 1.0, m.phu);
                        if re || bat {
                            k.v.cung(tam, 15.0, 1.0, 2.0, if bat { m.nhan } else { m.phu });
                        }
                    } else if n == Nut::Chep {
                        let q = O { top: q.top + 4.0, bottom: q.bottom - 4.0, ..q };
                        k.v.dac(q, bo, if re { m.dam.pha(chu_tren(m.dam), 0.12) } else { m.dam });
                        k.v.chu(t, q, 14.0, Net::Dam, Can::Giua, chu_tren(m.dam));
                    } else {
                        if bat || re {
                            k.v.dac(q, bo, if bat { m.dam } else { m.nen2 });
                        }
                        let mau = if bat { chu_tren(m.dam) } else { m.chu };
                        let oh = if t.is_empty() { q } else { o(q.left + 14.0, y, 18.0, 44.0) };
                        k.v.hinh(hinh, oh, 18.0, mau);
                        k.v.chu(t, o(q.left + 40.0, y, w - 40.0, 44.0), 14.0, if bat { Net::Dam } else { Net::Thuong }, Can::Trai, mau);
                    }
                    k.vien_phim(n, q, bo);
                }
            }
        }
    }
}

/// Lời gợi ý của nút không có chữ, hoặc có phím tắt.
fn loi_nut(n: Nut) -> &'static str {
    match n {
        Nut::Ve => "Vẽ lên ảnh",
        Nut::Cong(CongCu::Mo) => "Làm mờ",
        Nut::Mau(i) => MAU[i].1,
        Nut::Lui => "Hoàn tác (Ctrl+Z)",
        Nut::Ghim => "Ghim lên màn hình",
        Nut::Luu => "Lưu file (Ctrl+S)",
        Nut::Cuon => "Chụp cuộn trang (Esc để dừng)",
        Nut::Quay => "Quay video",
        Nut::Chep => "Chép ảnh (Enter)",
        Nut::Huy => "Huỷ (Esc)",
        _ => "",
    }
}

/// Xếp một lời nhắn cho viên thuốc, gọi từ luồng nào cũng được.
pub fn bao_vien(tieu_de: &str, noi_dung: &str, tep: &str) {
    HANG.lock().unwrap().push_front(ThongBao { tieu_de: tieu_de.into(), noi_dung: noi_dung.into(), tep: Some(tep.into()), ..Default::default() });
}

impl App {
    pub fn mo_chup(&mut self) {
        if self.chup.is_some() || self.cuon {
            return;
        }
        // Lớp phủ sẽ lọt vào video, và che mất nút dừng.
        if self.quay.is_some() {
            return self.nhan("Đang quay video", "Bấm viên thuốc để dừng trước khi chụp", "");
        }
        let m = man_hinh(self.thanh);
        match Chup::moi(m, self.ti_le) {
            Ok(c) => self.chup = Some(c),
            Err(e) => return self.nhan("Không chụp được màn hình", &e.message(), ""),
        }
        self.hen_goi_y(false);
        self.ve_phu(None);
        unsafe {
            let _ = ClipCursor(None); // game có thể đang giữ chuột trong khung của nó
            let _ = SetWindowPos(self.phu, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            // Windows chỉ cho app vừa nhận phím hay chuột giành bàn phím, nên gửi một tin chuột rỗng trước.
            SendInput(&[INPUT::default()], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(self.phu);
        }
        self.ve_thanh_chup();
        self.xem_vien();
    }

    pub fn dong_chup(&mut self) {
        let Some(c) = self.chup.take() else { return };
        unsafe {
            let _ = KillTimer(Some(self.thanh_chup), 1);
            for h in [self.goi_y, self.thanh_chup, self.phu] {
                let _ = ShowWindow(h, SW_HIDE);
            }
            // Trả bộ nhớ của tấm hình phủ kín màn hình.
            let nho = SIZE { cx: 1, cy: 1 };
            let _ = UpdateLayeredWindow(self.phu, None, None, Some(&nho), Some(c.dem.dc), Some(&POINT::default()), COLORREF(0), None, ULW_OPAQUE);
            let _ = SetForegroundWindow(c.truoc);
        }
        self.xem_vien();
    }

    /// Màn hình đổi cỡ giữa chừng thì ảnh đang phủ không còn khớp.
    pub fn xem_lai_chup(&mut self) {
        if self.chup.as_ref().is_some_and(|c| c.m != man_hinh(self.thanh)) {
            self.dong_chup();
        }
    }

    /// Lời nhắn ở viên thuốc. `tep` là file mở ra khi bấm, trống thì không có nút.
    pub fn nhan(&mut self, tieu_de: &str, noi_dung: &str, tep: &str) {
        bao_vien(tieu_de, noi_dung, tep);
        self.xem_vien();
    }

    /// Vẽ lại lớp phủ; biết trước chỉ đổi trong `rieng` thì chỉ vẽ chỗ đó.
    fn ve_phu(&mut self, rieng: Option<RECT>) {
        let m = self.c.bang();
        let Some(c) = &mut self.chup else { return };
        let nay = c.cho_ve();
        let ban = giao(&rieng.unwrap_or(gop(&nay, &c.cu)), &c.het());
        c.cu = nay;
        if ban == RECT::default() {
            return;
        }
        let xong = c.dung(&self.v, &m, &ban).and_then(|_| {
            let (cho, co) = (POINT { x: c.m.left, y: c.m.top }, SIZE { cx: c.goc.rong, cy: c.goc.cao });
            let t = UPDATELAYEREDWINDOWINFO { cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, pptDst: &cho, psize: &co, hdcSrc: c.dem.dc, pptSrc: &POINT::default(), dwFlags: ULW_OPAQUE, prcDirty: &ban, ..Default::default() };
            unsafe { UpdateLayeredWindowIndirect(self.phu, &t) }.ok()
        });
        self.bo_ve_hong(xong);
    }

    fn ve_thanh_chup(&mut self) {
        let (m, b, h) = (self.c.bang(), self.c.bo_cuc, self.thanh_chup);
        let Some(c) = &mut self.chup else { return };
        // Đang kéo thì cất thanh đi cho khỏi vướng.
        if c.keo.is_some() {
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
            return;
        }
        let co = co_thanh(&self.v, c.cong_cu);
        let (w, cao) = ((co.0 * c.tl).ceil() as i32, (co.1 * c.tl).ceil() as i32);
        let (x, y) = cho_thanh(b, c.vung, (w, cao), c.co(), c.tl);
        let r = RECT { left: c.m.left + x, top: c.m.top + y, right: c.m.left + x + w, bottom: c.m.top + y + cao };
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(h, r, c.tl, |v| {
            let mut k = Khung::moi(v, m, c.re, c.phim);
            let dang = |n| match n {
                Nut::CheDo(d) => d == c.che_do,
                Nut::Ve => c.cong_cu.is_some_and(|t| t != CongCu::Mo),
                Nut::Cong(t) => c.cong_cu == Some(t),
                Nut::Mau(i) => i == c.mau,
                _ => false,
            };
            ve_thanh(&mut k, b, dang, c.cong_cu, co);
            nut = k.nut;
        });
        c.nut = nut;
        let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        self.bo_ve_hong(xong);
    }

    fn re_chup(&mut self, n: Option<Nut>) {
        let Some(c) = self.chup.as_mut().filter(|c| c.re != n) else { return };
        c.re = n;
        self.ve_thanh_chup();
        unsafe {
            let _ = ShowWindow(self.goi_y, SW_HIDE);
            match n {
                Some(_) => _ = SetTimer(Some(self.thanh_chup), 1, 450, None),
                None => _ = KillTimer(Some(self.thanh_chup), 1),
            }
        }
    }

    /// Gợi ý nằm dưới thanh công cụ, sát mép dưới màn hình thì lên trên.
    fn goi_y_chup(&mut self) {
        let _ = unsafe { KillTimer(Some(self.thanh_chup), 1) };
        let Some(c) = &self.chup else { return };
        let Some((q, n)) = c.nut.iter().find(|x| Some(x.1) == c.re) else { return };
        let t = loi_nut(*n);
        if t.is_empty() {
            return;
        }
        let mut k = RECT::default();
        let _ = unsafe { GetWindowRect(self.thanh_chup, &mut k) };
        let dai = rong_goi_y(&self.v, t);
        let (w, h, ho) = (c.px(dai), c.px(32.0), c.px(8.0));
        let x = k.left + c.px((q.left + q.right) / 2.0) - w / 2;
        let y = if k.bottom + ho + h <= c.m.bottom { k.bottom + ho } else { k.top - ho - h };
        let _ = self.v.len_cua_so(self.goi_y, RECT { left: x, top: y, right: x + w, bottom: y + h }, c.tl, |v| ve_goi_y(&Khung::moi(v, self.c.bang(), None, None), t, dai));
        let _ = unsafe { SetWindowPos(self.goi_y, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    fn bam_chup(&mut self, n: Nut) {
        let (phu, v) = (self.phu, &self.v);
        let Some(c) = &mut self.chup else { return };
        c.xong_chu(v);
        (c.tin, c.doc) = (None, None);
        let het = c.het();
        let cam = |c: &mut Chup, t: Option<CongCu>| {
            c.cong_cu = t;
            if t.is_some() {
                c.vung.get_or_insert(het);
            }
        };
        match n {
            Nut::Huy => return self.dong_chup(),
            Nut::CheDo(d) => {
                (c.che_do, c.tro, c.cong_cu) = (d, None, None);
                match d {
                    CheDo::Het => c.vung = Some(het),
                    CheDo::Doc if c.vung.is_some() => c.doc_chu(phu),
                    CheDo::Doc => {}
                    CheDo::Vung | CheDo::CuaSo => c.vung = None,
                }
            }
            Nut::Ve => cam(c, if c.cong_cu.is_some_and(|t| t != CongCu::Mo) { None } else { Some(CongCu::But) }),
            Nut::Cong(t) => cam(c, (t != CongCu::Mo || c.cong_cu != Some(t)).then_some(t)),
            Nut::Mau(i) => c.mau = i,
            Nut::Lui => c.hoan_tac(),
            Nut::Cuon | Nut::Quay => {
                let r = c.vung.unwrap_or(het);
                let man = RECT { left: c.m.left + r.left, top: c.m.top + r.top, right: c.m.left + r.right, bottom: c.m.top + r.bottom };
                let duoc = match n {
                    Nut::Quay => quay::vua(&man).ok_or("Vùng quá nhỏ, cần ít nhất 64 × 64"),
                    _ if c.vung.is_none() || cao(&r) < 200 => Err("Kéo chọn phần trang cần cuộn (cao ít nhất 200) rồi bấm lại"),
                    _ => Ok(man),
                };
                match duoc {
                    Ok(man) => {
                        self.dong_chup();
                        return if n == Nut::Quay { self.bat_quay(man) } else { self.bat_cuon(man) };
                    }
                    Err(e) => (c.vung, c.tin) = (Some(r), Some(e.into())),
                }
            }
            Nut::Chep | Nut::Luu | Nut::Ghim => {
                // Chưa chọn vùng nào thì lấy cả màn hình.
                let r = c.vung.unwrap_or(het);
                let co = format!("{} × {}", rong(&r), cao(&r));
                let m = c.m;
                let ra = c.goc.cat(&r).map_err(|e| e.message()).and_then(|mut t| match n {
                    Nut::Chep => anh_chup::chep_anh(phu, &mut t).map(|_| ("Đã chép ảnh", format!("{co}, dán bằng Ctrl+V"), String::new())).map_err(|e| e.message()),
                    Nut::Luu => anh_chup::luu(&mut t).map(|p| ("Đã lưu ảnh, bấm để mở", p.file_name().unwrap_or_default().to_string_lossy().into(), p.to_string_lossy().into())),
                    _ => ghim(v, &t, (m.left + r.left, m.top + r.top), self.c.bang().nhan).map(|_| ("Đã ghim ảnh", "Kéo để di chuyển, bấm đúp để đóng".into(), String::new())).map_err(|e| e.message()),
                });
                match ra {
                    Ok((a, b, tep)) => {
                        self.dong_chup();
                        return self.nhan(a, &b, &tep);
                    }
                    Err(e) => (c.vung, c.tin) = (Some(r), Some(format!("Không thực hiện được: {}", e.trim()))),
                }
            }
        }
        self.ve_phu(None);
        self.ve_thanh_chup();
    }

    fn bat_quay(&mut self, r: RECT) {
        let so = self.thanh.0 as isize;
        // Viên thuốc đếm giờ quay thì chỉ người dùng thấy, video không có.
        let _ = unsafe { SetWindowDisplayAffinity(self.vien.h, WDA_EXCLUDEFROMCAPTURE) };
        self.quay = Some(Quay::bat(r, move |kq| {
            match kq {
                Ok(p) => bao_vien("Đã quay xong, bấm để mở", &p.file_name().unwrap_or_default().to_string_lossy(), &p.to_string_lossy()),
                Err(e) => bao_vien("Không quay được", e.trim(), ""),
            }
            gui(so, TIN_QUAY);
        }));
        self.xem_vien();
    }

    pub fn quay_xong(&mut self) {
        self.quay = None;
        let _ = unsafe { SetWindowDisplayAffinity(self.vien.h, WDA_NONE) };
        self.xem_vien();
    }

    fn bat_cuon(&mut self, r: RECT) {
        let so = self.thanh.0 as isize;
        self.cuon = true;
        self.xem_vien();
        std::thread::spawn(move || {
            // Chờ lớp phủ biến mất hẳn.
            std::thread::sleep(Duration::from_millis(250));
            match cuon::chup_dai(&r).and_then(|mut t| anh_chup::chep_anh(HWND(so as *mut _), &mut t).map(|_| (t.rong, t.cao))) {
                Ok((w, h)) => bao_vien("Đã chụp cả trang", &format!("{w} × {h}, dán bằng Ctrl+V"), ""),
                Err(e) => bao_vien("Không chụp cuộn được", e.message().trim(), ""),
            }
            gui(so, TIN_CUON);
        });
    }

    fn doc_xong(&mut self) {
        let phu = self.phu;
        let Some(c) = &mut self.chup else { return };
        let Some(t) = c.doc.as_ref().and_then(|d| d.try_recv().ok()) else { return };
        c.doc = None;
        c.tin = if t.trim().is_empty() {
            Some("Không tìm thấy chữ".into())
        } else {
            match anh_chup::chep_chu(phu, &t) {
                Ok(()) => {
                    self.dong_chup();
                    return self.nhan("Đã chép chữ", &t.split_whitespace().collect::<Vec<_>>().join(" "), "");
                }
                Err(e) => Some(format!("Không chép được chữ: {}", e.message().trim())),
            }
        };
        self.ve_phu(None);
    }

    fn chuot_xuong(&mut self, p: Diem) {
        let v = &self.v;
        let Some(c) = &mut self.chup else { return };
        c.xong_chu(v);
        (c.tin, c.doc, c.phim) = (None, None, None);
        let cho = c.vung.and_then(|r| mep(&r, p, c.px(12.0)));
        match (c.cong_cu, cho, c.vung) {
            (Some(_), ..) if !c.vung.is_some_and(|r| trong(&r, p)) => {}
            (Some(CongCu::Chu), ..) => c.chu = Some((p, String::new())),
            (Some(_), ..) => c.keo = Some(Keo::Ve(vec![(p.0 as f32, p.1 as f32)])),
            // Chọn theo cửa sổ: bấm giữa vùng là chọn cửa sổ ở đó, mép thì vẫn kéo được.
            (None, None | Some((0, 0)), _) if c.che_do == CheDo::CuaSo => c.vung = c.cua_so.iter().find(|r| trong(r, p)).copied().or(c.vung),
            (None, Some(mep), Some(goc)) => c.keo = Some(Keo::Doi { mep, tu: p, goc }),
            _ => (c.vung, c.keo) = (None, Some(Keo::Moi(p))),
        }
        self.ve_phu(None);
        self.ve_thanh_chup();
    }

    fn chuot_re(&mut self, p: Diem, giu: bool) {
        let Some(c) = &mut self.chup else { return };
        let co = c.co();
        let mut rieng = None;
        match &mut c.keo {
            // Nhả chuột ở nơi app không thấy, như lúc bấm Alt+Tab giữa chừng.
            Some(_) if !giu => return self.chuot_nha(),
            Some(Keo::Moi(tu)) => c.vung = Some(chuan(*tu, p, co)),
            // Cả màn hình thì không dời đi đâu được: kéo ở trong là chọn vùng mới.
            Some(Keo::Doi { mep: (0, 0), tu, goc }) if (rong(goc), cao(goc)) == co && (p.0 - tu.0).abs() + (p.1 - tu.1).abs() >= 4 => {
                let tu = *tu;
                (c.vung, c.keo, c.che_do) = (Some(chuan(tu, p, co)), Some(Keo::Moi(tu)), CheDo::Vung);
            }
            Some(Keo::Doi { mep, tu, goc }) => c.vung = Some(doi_vung(goc, *mep, (p.0 - tu.0, p.1 - tu.1), co)),
            Some(Keo::Ve(d)) => {
                let (cu, moi) = (bao_net(d, c.tl), (p.0 as f32, p.1 as f32));
                if c.cong_cu == Some(CongCu::But) || d.len() == 1 { d.push(moi) } else { d[1] = moi }
                rieng = Some(gop(&cu, &bao_net(d, c.tl)));
            }
            None => {
                let tro = (c.che_do == CheDo::CuaSo && c.vung.is_none()).then(|| c.cua_so.iter().find(|r| trong(r, p)).copied()).flatten();
                if tro == c.tro {
                    return;
                }
                c.tro = tro;
            }
        }
        self.ve_phu(rieng);
    }

    fn chuot_nha(&mut self) {
        let (v, phu) = (&self.v, self.phu);
        let Some(c) = &mut self.chup else { return };
        match c.keo.take() {
            None => return,
            Some(Keo::Ve(d)) if d.len() > 1 => c.xong_net(v, &d),
            Some(Keo::Ve(_)) => {}
            Some(k) => {
                // Bấm mà không kéo thì coi như bỏ chọn.
                c.vung = c.vung.filter(|r| rong(r) >= 4 && cao(r) >= 4);
                if c.che_do == CheDo::Doc && c.vung.is_some() && matches!(k, Keo::Moi(_)) {
                    c.doc_chu(phu);
                }
            }
        }
        self.ve_phu(None);
        self.ve_thanh_chup();
    }

    fn go_chu(&mut self, ma: u32) {
        let Some(c) = self.chup.as_mut() else { return };
        let Some((_, t)) = &mut c.chu else { return };
        match ma {
            8 => _ = t.pop(),
            13 => c.xong_chu(&self.v),
            27 => c.chu = None,
            // shortcut: bỏ qua ký tự ngoài mặt phẳng cơ bản (emoji), thêm khi có người cần gõ emoji lên ảnh.
            _ => t.extend(char::from_u32(ma).filter(|k| !k.is_control())),
        }
        self.ve_phu(None);
    }

    fn phim_chup(&mut self, vk: VIRTUAL_KEY) {
        let giu = |v: VIRTUAL_KEY| unsafe { GetKeyState(v.0 as i32) } < 0;
        let (ctrl, shift) = (giu(VK_CONTROL), giu(VK_SHIFT));
        // Đang gõ chữ hay đang kéo thì phím không phải lệnh.
        let Some(c) = self.chup.as_mut().filter(|c| c.chu.is_none() && c.keo.is_none()) else { return };
        let buoc = if ctrl { 10 } else { 1 };
        let huong = match vk {
            VK_LEFT => (-buoc, 0),
            VK_RIGHT => (buoc, 0),
            VK_UP => (0, -buoc),
            VK_DOWN => (0, buoc),
            _ => (0, 0),
        };
        match vk {
            VK_ESCAPE => self.dong_chup(),
            VK_RETURN | VK_SPACE => {
                if let Some(n) = c.phim.or((vk == VK_RETURN).then_some(Nut::Chep)) {
                    self.bam_chup(n);
                }
            }
            VK_C if ctrl => self.bam_chup(Nut::Chep),
            VK_S if ctrl => self.bam_chup(Nut::Luu),
            VK_Z if ctrl => self.bam_chup(Nut::Lui),
            VK_TAB if !c.nut.is_empty() => {
                let n = c.nut.len();
                let i = c.nut.iter().position(|x| Some(x.1) == c.phim);
                c.phim = Some(c.nut[i.map_or(if shift { n - 1 } else { 0 }, |i| (i + if shift { n - 1 } else { 1 }) % n)].1);
                self.ve_thanh_chup();
            }
            _ if huong != (0, 0) => {
                // Mũi tên dời vùng, giữ Shift thì kéo góc dưới bên phải.
                if let Some(r) = c.vung {
                    let moi = doi_vung(&r, if shift { (1, 1) } else { (0, 0) }, huong, c.co());
                    c.vung = Some(moi).filter(|r| rong(r) >= 4 && cao(r) >= 4).or(c.vung);
                    self.ve_phu(None);
                    self.ve_thanh_chup();
                }
            }
            _ => {}
        }
    }

    fn con_tro(&self, p: Diem) -> PCWSTR {
        let Some(c) = &self.chup else { return IDC_ARROW };
        match (c.cong_cu, c.vung.and_then(|r| mep(&r, p, c.px(12.0)))) {
            (Some(CongCu::Chu), _) => IDC_IBEAM,
            (Some(_), _) | (None, None) if c.che_do != CheDo::CuaSo => IDC_CROSS,
            (None, Some((0, 0))) if c.che_do != CheDo::CuaSo => IDC_SIZEALL,
            (None, Some((a, b))) if a != 0 && b != 0 => if a == b { IDC_SIZENWSE } else { IDC_SIZENESW },
            (None, Some((a, b))) if (a, b) != (0, 0) => if a != 0 { IDC_SIZEWE } else { IDC_SIZENS },
            (None, _) => IDC_HAND,
            _ => IDC_CROSS,
        }
    }
}

impl Chup {
    fn doc_chu(&mut self, phu: HWND) {
        let Some(mut t) = self.vung.and_then(|r| self.goc.cat(&r).ok()) else { return };
        let (gui_ra, nhan) = channel();
        let (w, h, d, so) = (t.rong as usize, t.cao as usize, t.diem().to_vec(), phu.0 as isize);
        std::thread::spawn(move || {
            // Người dùng đã huỷ thì không còn ai nhận, bỏ kết quả.
            if gui_ra.send(doc_chu::doc(&d, w, h)).is_ok() {
                gui(so, TIN_DOC_XONG);
            }
        });
        (self.doc, self.tin) = (Some(nhan), Some("Đang đọc chữ…".into()));
    }
}

/// Cửa sổ nhỏ luôn ở trên, chỉ có tấm ảnh.
fn ghim(v: &Ve, t: &Tam, (x, y): Diem, mau: Mau) -> Result<()> {
    unsafe {
        v.len_anh(t.dc, RECT { right: t.rong, bottom: t.cao, ..Default::default() }, |v| v.vien(o(0.0, 0.0, t.rong as f32, t.cao as f32), 1.0, 1.0, mau))?;
        let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, LOP_GHIM, w!("Ảnh ghim"), WS_POPUP, 0, 0, 1, 1, None, None, None, None)?;
        if let Err(e) = UpdateLayeredWindow(h, None, Some(&POINT { x, y }), Some(&SIZE { cx: t.rong, cy: t.cao }), Some(t.dc), Some(&POINT::default()), COLORREF(0), None, ULW_OPAQUE) {
            let _ = DestroyWindow(h);
            return Err(e);
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        Ok(())
    }
}

fn cho(lp: LPARAM) -> Diem {
    (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)
}

pub extern "system" fn tin_phu(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match tin {
        TIN_DOC_XONG => _ = app(App::doc_xong),
        // Bấm đúp trong vùng là chép. Đang cầm công cụ thì hai lần bấm là hai nét.
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            app(|a| {
                if tin == WM_LBUTTONDBLCLK && a.chup.as_ref().is_some_and(|c| c.cong_cu.is_none() && c.vung.is_some_and(|r| trong(&r, cho(lp)))) {
                    return a.bam_chup(Nut::Chep);
                }
                a.chuot_xuong(cho(lp));
                if a.chup.as_ref().is_some_and(|c| c.keo.is_some()) {
                    unsafe { SetCapture(h) };
                }
            });
        }
        WM_MOUSEMOVE => _ = app(|a| a.chuot_re(cho(lp), wp.0 & 1 != 0)),
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            app(App::chuot_nha);
        }
        WM_SETCURSOR => {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let hinh = app(|a| a.con_tro(a.chup.as_ref().map_or((0, 0), |c| (p.x - c.m.left, p.y - c.m.top)))).unwrap_or(IDC_ARROW);
            unsafe { SetCursor(LoadCursorW(None, hinh).ok()) };
            return LRESULT(1);
        }
        WM_KEYDOWN => _ = app(|a| a.phim_chup(VIRTUAL_KEY(wp.0 as u16))),
        WM_CHAR => _ = app(|a| a.go_chu(wp.0 as u32)),
        // Sang app khác khi chưa vẽ gì thì thôi chụp. Đã vẽ thì giữ lại cho khỏi mất công.
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => {
            app(|a| {
                if a.chup.as_ref().is_some_and(|c| c.lui.is_empty() && c.chu.is_none()) {
                    a.dong_chup();
                }
            });
        }
        WM_CLOSE => _ = app(App::dong_chup),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

pub extern "system" fn tin_thanh_chup(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let nut = |a: &App| {
        let c = a.chup.as_ref()?;
        let (x, y) = diem(lp, c.tl);
        tim(&c.nut, x, y)
    };
    match tin {
        WM_TIMER => _ = app(App::goi_y_chup),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| a.re_chup(nut(a)));
        }
        WM_MOUSELEAVE => _ = app(|a| a.re_chup(None)),
        WM_LBUTTONUP => {
            app(|a| {
                if let Some(n) = nut(a) {
                    a.bam_chup(n);
                }
            });
        }
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

pub extern "system" fn tin_ghim(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let dong = match tin {
        // Cả tấm ảnh là chỗ nắm kéo.
        WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
        WM_NCLBUTTONDBLCLK => true,
        WM_NCRBUTTONUP => menu(h, &[(1, "Đóng", false)]) == 1,
        WM_KEYDOWN => wp.0 as u16 == VK_ESCAPE.0,
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    };
    if dong {
        let _ = unsafe { DestroyWindow(h) };
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;

    const CO: Diem = (2560, 1440);

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn keo_vung_moi_huong() {
        assert_eq!(chuan((500, 400), (100, 50), CO), r(100, 50, 500, 400));
        assert_eq!(chuan((2500, 1400), (9000, -5), CO), r(2500, 0, 2560, 1400), "khong ra ngoai man hinh");
    }

    #[test]
    fn nhan_ra_mep() {
        let v = r(100, 100, 500, 400);
        let m = |x, y| mep(&v, (x, y), 12);
        assert_eq!((m(95, 105), m(500, 250), m(300, 409)), (Some((-1, -1)), Some((1, 0)), Some((0, 1))));
        assert_eq!((m(300, 250), m(80, 250), m(300, 420)), (Some((0, 0)), None, None));
        assert_eq!(mep(&r(10, 10, 14, 14), (14, 10), 12), Some((1, -1)), "vung nho thi lay mep gan hon");
    }

    #[test]
    fn doi_cho_va_keo_mep() {
        let v = r(100, 100, 500, 400);
        assert_eq!(doi_vung(&v, (0, 0), (-300, 50), CO), r(0, 150, 400, 450), "dung o mep man hinh, giu nguyen co");
        assert_eq!(doi_vung(&v, (0, 0), (9999, 9999), CO), r(2160, 1140, 2560, 1440));
        assert_eq!(doi_vung(&v, (1, 1), (20, -30), CO), r(100, 100, 520, 370));
        assert_eq!(doi_vung(&v, (-1, 0), (500, 77), CO), r(500, 100, 600, 400), "keo qua mep kia thi lat lai");
    }

    #[test]
    fn phep_tinh_vung() {
        assert_eq!(giao(&r(0, 0, 10, 10), &r(5, 5, 20, 20)), r(5, 5, 10, 10));
        assert_eq!(giao(&r(0, 0, 10, 10), &r(10, 0, 20, 20)), RECT::default());
        assert_eq!((gop(&RECT::default(), &r(1, 2, 3, 4)), gop(&r(0, 5, 9, 9), &r(1, 2, 3, 4))), (r(1, 2, 3, 4), r(0, 2, 9, 9)));
    }

    #[test]
    fn thanh_cong_cu_khong_ra_ngoai_va_khong_de_len_vung() {
        let co = (850, 58);
        assert_eq!(cho_thanh(BoCuc::MotThanh, Some(r(0, 0, 9, 9)), co, CO, 1.0), (855, 0));
        // Đúng chỗ trong mẫu: vùng 620, 300 cỡ 1180 × 640 thì thanh ở y = 958.
        assert_eq!(cho_thanh(BoCuc::BaCum, Some(r(620, 300, 1800, 940)), co, CO, 1.0), (785, 958));
        for v in [r(0, 0, 50, 50), r(2500, 1390, 2560, 1440), r(0, 700, 2560, 1440), r(0, 0, 2560, 1440)] {
            let (x, y) = cho_thanh(BoCuc::BaCum, Some(v), co, CO, 1.0);
            assert!(x >= 0 && y >= 0 && x + co.0 <= CO.0 && y + co.1 <= CO.1, "{v:?}");
            let de = giao(&r(x, y, x + co.0, y + co.1), &v) != RECT::default();
            assert_eq!(de, v == r(0, 0, 2560, 1440), "chi de len khi vung kin man hinh: {v:?}");
        }
    }

    #[test]
    fn nut_du_lon_va_nam_gon() {
        let v = Ve::mo().unwrap();
        for b in [BoCuc::MotThanh, BoCuc::BaCum] {
            for (c, so) in [(None, 12), (Some(CongCu::But), 22), (Some(CongCu::Mo), 13)] {
                let co = co_thanh(&v, c);
                let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
                ve_thanh(&mut k, b, |_| false, c, co);
                assert_eq!(k.nut.len(), so);
                for (i, (q, n)) in k.nut.iter().enumerate() {
                    assert!(q.right - q.left >= 44.0 && q.bottom - q.top >= 44.0 && q.left >= 0.0 && q.right <= co.0 && q.bottom <= co.1, "{n:?}");
                    assert!(k.nut[i + 1..].iter().all(|(p, _)| q.right <= p.left || p.right <= q.left || q.bottom <= p.top), "{n:?} de len nut khac");
                }
            }
        }
    }

    /// Ảnh 60 × 40 một màu, đã chọn hết.
    fn thu() -> Chup {
        let moi = || Tam::moi(60, 40).unwrap();
        let mut goc = moi();
        goc.diem().fill(100);
        Chup { m: r(0, 0, 60, 40), tl: 1.0, goc, toi: moi(), dem: moi(), cua_so: vec![], che_do: CheDo::Vung, vung: Some(r(0, 0, 60, 40)), tro: None, keo: None, cong_cu: None, mau: 0, lui: vec![], chu: None, tin: None, doc: None, cu: r(0, 0, 60, 40), nut: vec![], re: None, phim: None, truoc: HWND::default() }
    }

    #[test]
    fn ve_chi_trong_vung_va_hoan_tac_het() {
        let v = Ve::mo().unwrap();
        let mut c = thu();
        c.vung = Some(r(0, 0, 30, 40));
        let dau = c.goc.diem().to_vec();
        for t in [CongCu::But, CongCu::MuiTen, CongCu::Khung] {
            c.cong_cu = Some(t);
            let truoc = c.goc.diem().to_vec();
            c.xong_net(&v, &[(5.0, 5.0), (55.0, 35.0)]);
            assert_ne!(c.goc.diem(), truoc, "{t:?} phai de lai net");
        }
        c.chu = Some(((4, 20), "Ổi".into()));
        c.xong_chu(&v);
        let ngoai = |d: &[u8]| d.chunks_exact(4).enumerate().filter(|(i, _)| i % 60 >= 30).all(|(_, p)| p[..3] == [100; 3]);
        assert!(ngoai(c.goc.diem()), "net khong tran ra ngoai vung chon");
        assert_eq!(c.lui.len(), 4);
        for _ in 0..5 {
            c.hoan_tac();
        }
        let mau = |d: &[u8]| d.chunks_exact(4).flat_map(|p| p[..3].to_vec()).collect::<Vec<_>>();
        assert_eq!(mau(c.goc.diem()), mau(&dau), "hoan tac het thi nhu cu");
    }

    /// Vừa bấm xuống, chưa kéo: nét mới có một điểm.
    #[test]
    fn net_mot_diem_khong_sap() {
        let v = Ve::mo().unwrap();
        let mut c = thu();
        for t in [CongCu::But, CongCu::MuiTen, CongCu::Khung, CongCu::Mo] {
            (c.cong_cu, c.keo) = (Some(t), Some(Keo::Ve(vec![(5.0, 5.0)])));
            c.dung(&v, &CaiDat::default().bang(), &c.het()).unwrap();
        }
    }
}
