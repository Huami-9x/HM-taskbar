//! Menu Start của app, chỉ mở khi người dùng bật trong Cài đặt. Phím Windows vẫn mở Start của Windows.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use windows::Data::Json::JsonObject;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

use crate::cai_dat::{BoCuc, CaiDat, NhomStart};
use crate::nhom_start::{self, DAU_NHOM, Dich};
use crate::thanh::Nut as NutThanh;
use crate::tim_file::{self, DA_THAY, KQ, KetQua};
use crate::ung_dung::{self, HINH, Moc, Viec};
use crate::ve::{Can, Huong, Khung, Net, O, di, o, tim};
use crate::{App, app, diem, gui, menu, theo_doi_chuot};

/// Đọc xong danh sách app.
const TIN_MOI: u32 = WM_APP + 19;
/// Tìm file xong.
const TIN_TEP: u32 = WM_APP + 23;
const RONG: f32 = 600.0;
const CAO: f32 = 660.0;
const LE: f32 = 20.0;
const COT: usize = 6;
const O_CAO: f32 = 92.0;
const TEP_CAO: f32 = 48.0;
const DAU: f32 = 76.0;
const DAY: f32 = CAO - 76.0;
/// Hàng có nút quay lại và tên của nhóm đang mở.
const DAU_NHOM_CAO: f32 = 48.0;
/// Nhịp tự cuộn khi kéo icon tới mép trên hay mép dưới.
const HEN_CUON: usize = 2;

/// Tên và cách mở, theo thứ tự chữ cái.
static APP: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// Lúc cài và lần dùng cuối của từng app, theo cách mở.
static MOC: Mutex<Option<HashMap<String, Moc>>> = Mutex::new(None);
/// App cài trong bấy nhiêu ngày mà chưa mở lần nào thì là app mới, và gợi ý nhiều nhất bấy nhiêu app như vậy.
const NGAY_MOI: u64 = 7;
const MOI_TOI_DA: usize = 3;
/// Danh sách ghim lấy từ Start của Windows, chỉ một lần khi app chưa có danh sách riêng.
static GHIM_WIN: Mutex<Option<Vec<String>>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    App(usize),
    /// Mở file, và mở thư mục chứa nó.
    Tep(usize),
    Chua(usize),
    OTim,
    XoaTim,
    /// Trong nhóm: quay lại, và tên nhóm (bấm để đổi).
    Ve,
    Ten,
    CaiDat,
    /// Mở ba ô hẹn giờ tắt máy; đang hẹn thì là huỷ hẹn.
    Hen,
    /// Ô giờ, phút, giây.
    So(usize),
    DatHen,
    ThoiHen,
    Khoa,
    Ngu,
    Lai,
    Tat,
}

pub struct Start {
    pub h: HWND,
    mo: bool,
    dong_luc: Instant,
    tim: String,
    /// Người dùng đã bấm vào ô tìm hay đã gõ, nên ô sáng viền và có con trỏ.
    go: bool,
    /// Con trỏ gõ chữ đang ở nhịp sáng.
    nhay: bool,
    /// Dòng đầu tiên đang thấy.
    dau: usize,
    ds: Vec<(String, String)>,
    /// Bao nhiêu mục đầu của `ds` là app ghim.
    ghim: usize,
    /// Tiếp theo là bao nhiêu app gợi ý.
    goi_y: usize,
    /// File và thư mục tìm được, của câu tìm gần nhất.
    tep: KetQua,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
    phim: Option<Nut>,
    /// Tắt máy, khởi động lại và huỷ hẹn phải bấm hai lần.
    hoi: Option<Nut>,
    /// Đang điền giờ hẹn.
    dien: Option<Dien>,
    hen: Option<HenTat>,
    /// Nhóm đang mở, ghi bằng một app trong nhóm, và tên nhóm đang gõ dở.
    nhom: Option<String>,
    ten: Option<String>,
    /// Tên nhóm đang mở, và app trong từng ô nhóm để vẽ hình nhỏ.
    ten_nhom: String,
    con: HashMap<String, Vec<String>>,
    keo: Option<Keo>,
}

/// App hay nhóm đang được nắm; `dang` là chuột đã đi đủ xa để coi là kéo chứ không phải bấm.
struct Keo {
    ma: String,
    ten: String,
    tu: POINT,
    /// Chỗ chuột trong menu.
    cho: (f32, f32),
    dang: bool,
    /// Đã bấm Esc: nhả chuột ra thì không làm gì.
    huy: bool,
    dich: Option<Dich>,
}

/// Đang hẹn tắt máy. Tắt app là mất hẹn.
struct HenTat {
    luc: Instant,
    /// "23:45".
    gio: String,
    da_bao: bool,
}

/// Ba ô giờ, phút, giây.
#[derive(Default)]
struct Dien {
    o: [String; 3],
    dang: usize,
}

impl Dien {
    /// Đủ hai số thì sang ô kế; gõ vào ô đã đủ thì viết lại từ đầu.
    fn go(&mut self, c: char) {
        let (o, het) = (&mut self.o[self.dang], [23, 59, 59][self.dang]);
        if !c.is_ascii_digit() {
            return;
        }
        if o.len() >= 2 {
            o.clear();
        }
        o.push(c);
        if o.parse().is_ok_and(|n: u32| n > het) {
            *o = het.to_string();
        }
        if o.len() == 2 && self.dang < 2 {
            self.dang += 1;
        }
    }

    fn xoa(&mut self) {
        if self.o[self.dang].pop().is_none() && self.dang > 0 {
            self.dang -= 1;
            self.o[self.dang].pop();
        }
    }

    fn giay(&self) -> u32 {
        self.o.iter().fold(0, |t, o| t * 60 + o.parse::<u32>().unwrap_or(0))
    }
}

#[derive(Debug, PartialEq)]
enum Buoc {
    Cho,
    Bao,
    Tat,
    /// Máy ngủ qua giờ hẹn: vừa mở máy lên mà tắt thì mất việc của người dùng, nên bỏ hẹn.
    Lo,
}

/// `con` là còn bao nhiêu giây, âm là đã quá giờ. Báo trước ít nhất nửa phút; hẹn dưới một phút thì coi như đã báo.
fn buoc_hen(con: f32, da_bao: bool) -> Buoc {
    match con {
        c if c > 60.0 => Buoc::Cho,
        c if c < if da_bao { -30.0 } else { 30.0 } => Buoc::Lo,
        _ if !da_bao => Buoc::Bao,
        c if c > 0.0 => Buoc::Cho,
        _ => Buoc::Tat,
    }
}

/// Giờ Việt Nam sau bấy nhiêu giây nữa, "23:45".
fn gio_sau(giay: u32) -> String {
    let nay = unsafe { GetSystemTimeAsFileTime() };
    let v = ((nay.dwHighDateTime as u64) << 32 | nay.dwLowDateTime as u64) + giay as u64 * 10_000_000;
    let t = crate::gio_viet_nam(FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 });
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

/// Không có /f: app nào còn việc chưa lưu thì Windows dừng lại hỏi.
fn tat_may(kieu: &str) {
    _ = std::process::Command::new("shutdown").args([kieu, "/t", "0"]).creation_flags(CREATE_NO_WINDOW.0).spawn();
}

#[derive(Debug, PartialEq)]
enum Dong {
    Chu(&'static str),
    App(std::ops::Range<usize>),
    ChuTep,
    Tep(usize),
}

fn cac_dong(ghim: usize, goi_y: usize, tong: usize, tep: Option<usize>) -> Vec<Dong> {
    let mut ra = Vec::new();
    for (ten, tu, den) in [("Đã ghim", 0, ghim), ("Gợi ý", ghim, ghim + goi_y), (if tep.is_some() { "App" } else { "Tất cả app" }, ghim + goi_y, tong)] {
        if tu < den {
            ra.push(Dong::Chu(ten));
            ra.extend((tu..den).step_by(COT).map(|i| Dong::App(i..(i + COT).min(den))));
        }
    }
    if let Some(n) = tep {
        ra.push(Dong::ChuTep);
        ra.extend((0..n).map(Dong::Tep));
    }
    ra
}

/// 1234567 thành "1.234.567".
fn so(n: usize) -> String {
    let t = n.to_string();
    t.char_indices().flat_map(|(i, c)| (i > 0 && (t.len() - i).is_multiple_of(3)).then_some('.').into_iter().chain([c])).collect()
}

/// Bỏ dấu tiếng Việt thì gõ "may tinh" cũng ra "Máy tính".
pub fn khong_dau(t: &str) -> String {
    const BANG: [(&str, char); 7] = [("àáảãạăằắẳẵặâầấẩẫậ", 'a'), ("èéẻẽẹêềếểễệ", 'e'), ("ìíỉĩị", 'i'), ("òóỏõọôồốổỗộơờớởỡợ", 'o'), ("ùúủũụưừứửữự", 'u'), ("ỳýỷỹỵ", 'y'), ("đ", 'd')];
    t.to_lowercase().chars().map(|c| BANG.iter().find(|b| b.0.contains(c)).map_or(c, |b| b.1)).collect()
}

/// Danh sách ghim của Start: mục nào còn trong máy thì hiện, theo thứ tự đã ghim.
fn ds_ghim(ghim: &[String], ds: &[(String, String)]) -> Vec<(String, String)> {
    let lnk = |m: &String| {
        let f = Path::new(m);
        (f.extension()?.eq_ignore_ascii_case("lnk") && f.exists()).then(|| (f.file_stem().unwrap_or_default().to_string_lossy().into_owned(), m.clone()))
    };
    ghim.iter().filter_map(|m| ds.iter().find(|a| a.1.eq_ignore_ascii_case(m)).cloned().or_else(|| lnk(m))).collect()
}

/// Một hàng gợi ý: app mới cài chưa mở lần nào đứng trước, rồi app vừa dùng gần đây. App đã ghim thì có sẵn ở trên rồi.
fn goi_y(ds: &[(String, String)], ghim: &[(String, String)], moc: &HashMap<String, Moc>, nay: u64) -> Vec<(String, String)> {
    // Trình gỡ, trang hướng dẫn đi kèm và chính app này thì không phải app mới.
    let la_app = |(ten, muc): &(String, String)| {
        let (t, m) = (khong_dau(ten), muc.trim_start_matches("shell:AppsFolder\\").to_lowercase());
        let go = t.contains("uninstall") || t.starts_with("go cai dat") || t.starts_with("go bo ");
        !go && (!m.contains('\\') || m.ends_with(".exe")) && !m.contains(r"\thanh-rieng") && !m.contains("://")
    };
    let mut ung: Vec<_> = ds.iter().filter(|a| !ghim.iter().any(|g| g.1.eq_ignore_ascii_case(&a.1))).filter_map(|a| Some((a, *moc.get(&a.1)?))).collect();
    ung.sort_by_key(|(_, m)| std::cmp::Reverse(m.cai));
    let moi: Vec<_> = ung.iter().filter(|(a, m)| m.dung == 0 && la_app(a) && m.cai + NGAY_MOI * 24 * 3600 * 10_000_000 > nay).take(MOI_TOI_DA).map(|x| x.0).collect();
    ung.sort_by_key(|(_, m)| std::cmp::Reverse(m.dung));
    let dung = ung.iter().filter(|(_, m)| m.dung > 0).map(|x| x.0);
    moi.into_iter().chain(dung).take(COT).cloned().collect()
}

/// Các app đang ghim ở Start của Windows, qua lệnh xuất bố cục có sẵn trong Windows.
fn doc_ghim_win(ds: &[(String, String)]) -> Option<Vec<String>> {
    let f = std::env::temp_dir().join("thanh-rieng-start.json");
    let chay = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "Export-StartLayout -Path $env:TR_FILE"]).env("TR_FILE", &f).creation_flags(CREATE_NO_WINDOW.0).status();
    let t = std::fs::read_to_string(&f).ok().filter(|_| chay.is_ok_and(|c| c.success()));
    let _ = std::fs::remove_file(&f);
    ghim_tu_json(&t?, ds)
}

fn ghim_tu_json(t: &str, ds: &[(String, String)]) -> Option<Vec<String>> {
    let l = JsonObject::Parse(&HSTRING::from(t.trim_start_matches('\u{feff}'))).ok()?.GetNamedArray(&HSTRING::from("pinnedList")).ok()?;
    let mot = |i| {
        let v = l.GetObjectAt(i).ok()?;
        if let Ok(ma) = v.GetNamedString(&HSTRING::from("packagedAppId")) {
            return Some(format!("shell:AppsFolder\\{}", ma.to_string_lossy()));
        }
        let p = v.GetNamedString(&HSTRING::from("desktopAppLink")).ok()?.to_string_lossy();
        // "%APPDATA%\Microsoft\…\Zalo.lnk"
        let p = match p.strip_prefix('%').and_then(|r| r.split_once('%')) {
            Some((bien, con)) => std::env::var(bien).ok()? + con,
            None => p,
        };
        // Trùng tên với một app trong danh sách thì ghi theo app đó, để biết là nó đang ghim.
        let ten = khong_dau(&Path::new(&p).file_stem()?.to_string_lossy());
        Some(ds.iter().find(|a| khong_dau(&a.0) == ten).map_or(p, |a| a.1.clone()))
    };
    Some((0..l.Size().ok()?).filter_map(mot).collect())
}

/// Tên bắt đầu bằng chữ đang tìm thì đứng trước, rồi tới một từ ở giữa, rồi tới chỗ bất kỳ, sau cùng là
/// tên file chạy: gõ "cmd" thì ra Command Prompt.
fn loc(ds: &[(String, String)], t: &str) -> Vec<(String, String)> {
    let t = khong_dau(t.trim());
    let mut ra: Vec<_> = ds
        .iter()
        .filter_map(|a| {
            let ten = khong_dau(&a.0);
            let hang = if ten.starts_with(&t) { 0 } else if ten.contains(&format!(" {t}")) { 1 } else if ten.contains(&t) { 2 } else {
                let file = a.1.rsplit('\\').next().unwrap_or_default().to_lowercase();
                if file.ends_with(".exe") && file.starts_with(&t) { 3 } else { return None }
            };
            Some((hang, a.clone()))
        })
        .collect();
    ra.sort_by_key(|x| x.0);
    ra.into_iter().map(|x| x.1).collect()
}

/// Thả ở điểm này thì icon đi đâu. `nut` và `s.ds` là của lần vẽ gần nhất.
fn cho_tha(nut: &[(O, Nut)], s: &Start, ma: &str, (x, y): (f32, f32)) -> Option<Dich> {
    if !(0.0..RONG).contains(&x) || !(DAU..DAY).contains(&y) {
        return None;
    }
    if s.nhom.is_some() && y < s.dinh() {
        return Some(Dich::Ra);
    }
    if s.ghim == 0 {
        return (y < DAU + 32.0).then_some(Dich::Truoc(None));
    }
    let ghim: Vec<_> = nut.iter().filter_map(|(r, n)| match n {
        Nut::App(i) if *i < s.ghim => Some((r, *i)),
        _ => None,
    }).collect();
    // Hai lề thì tính là ô sát lề.
    let x = x.clamp(LE + 1.0, RONG - LE - 1.0);
    let Some((r, i)) = ghim.iter().find(|(r, _)| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)) else {
        let (dau, cuoi) = (ghim.first()?.0, ghim.last()?.0);
        // Khoảng trống sau icon cuối; trong nhóm thì cả phần trống bên dưới.
        return (y >= dau.top && (y < cuoi.bottom || s.nhom.is_some())).then_some(Dich::Truoc(None));
    };
    let (o, phan) = (&s.ds[*i].1, (x - r.left) / (r.right - r.left));
    if o == ma {
        return None;
    }
    if s.nhom.is_none() && !ma.starts_with(DAU_NHOM) && (0.25..0.75).contains(&phan) {
        return Some(Dich::Vao(o.clone()));
    }
    Some(Dich::Truoc(if phan < 0.5 { Some(o.clone()) } else { s.ds[..s.ghim].get(i + 1).map(|a| a.1.clone()) }))
}

/// Ô nhóm: tối đa bốn hình nhỏ.
fn ve_nhom(k: &Khung<Nut>, r: O, app: &[String], can: &mut Vec<(String, String)>) {
    k.v.dac(r, 8.0, k.m.nen2.pha(k.m.chu, 0.08));
    k.v.vien(r, 8.0, 1.0, k.m.vien);
    for (i, muc) in app.iter().take(4).enumerate() {
        let r = o(r.left + 4.0 + (i % 2) as f32 * 15.0, r.top + 4.0 + (i / 2) as f32 * 15.0, 13.0, 13.0);
        match HINH.lock().unwrap().get(&khoa(muc)) {
            Some(a) => k.v.anh(a, r),
            None => {
                k.v.hinh('\u{ECAA}', r, 10.0, k.m.phu);
                can.push((khoa(muc), muc.clone()));
            }
        }
    }
}

/// Trả về khoá và nguồn của những hình chưa có.
fn ve(k: &mut Khung<Nut>, b: BoCuc, s: &Start) -> Vec<(String, String)> {
    let (goc, bo) = if b == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 22.0) };
    let m = k.m;
    k.v.dac(o(0.0, 0.0, RONG, CAO), goc, m.nen);
    k.v.vien(o(0.0, 0.0, RONG, CAO), goc, 1.0, m.vien);
    let r = o(LE, 20.0, RONG - 2.0 * LE, 44.0);
    k.v.dac(r, bo, m.nen2);
    k.v.hinh('\u{E721}', o(r.left, r.top, 44.0, 44.0), 14.0, m.phu);
    let chu = o(r.left + 44.0, r.top, r.right - r.left - 96.0, 44.0);
    let go = s.go && k.phim.is_none();
    if go && s.nhay {
        k.con_tro(&s.tim, chu, 14.0);
    }
    if s.tim.is_empty() {
        k.v.chu("Tìm app, file, thư mục", o(chu.left + 5.0, chu.top, 300.0, 44.0), 14.0, Net::Thuong, Can::Trai, m.phu);
    } else {
        k.v.chu_gon(&s.tim, chu, 14.0, Net::Thuong, false, m.chu);
        let x = o(r.right - 44.0, r.top, 44.0, 44.0);
        if k.re == Some(Nut::XoaTim) {
            k.v.dac(o(x.left + 6.0, x.top + 6.0, 32.0, 32.0), bo.min(16.0), m.nen2.pha(m.chu, 0.15));
        }
        k.v.hinh('\u{E711}', x, 12.0, m.chu);
        k.vien_phim(Nut::XoaTim, x, bo);
        k.nut.push((x, Nut::XoaTim));
    }
    // Viền vẽ sau cùng, để không gì trong ô đè lên nó.
    k.v.vien(r, bo, if go { 1.5 } else { 1.0 }, if go { m.nhan } else if k.re == Some(Nut::OTim) { m.phu } else { m.vien });
    k.vien_phim(Nut::OTim, r, bo);

    let mut can = Vec::new();
    let (mut y, o_rong) = (s.dinh(), (RONG - 2.0 * LE) / COT as f32);
    if s.ds.is_empty() && s.tim.is_empty() {
        k.v.chu("Đang tải…", o(LE, DAU, RONG - 2.0 * LE, 120.0), 14.0, Net::Thuong, Can::Giua, m.phu);
    }
    let dich = s.keo.as_ref().and_then(|k| k.dich.as_ref());
    if s.nhom.is_some() {
        let (ve, ten) = (o(LE, DAU, 44.0, 44.0), o(LE + 48.0, DAU, 360.0, 44.0));
        k.bam(Nut::Ve, ve, bo);
        k.v.hinh('\u{E76B}', ve, 14.0, m.chu);
        if dich == Some(&Dich::Ra) {
            k.v.vien(ve, bo, 2.0, m.nhan);
        }
        k.bam(Nut::Ten, ten, bo);
        let chu = o(ten.left + 12.0, ten.top, 336.0, 44.0);
        match &s.ten {
            Some(t) => {
                if s.nhay {
                    k.con_tro(t, chu, 16.0);
                }
                if t.is_empty() {
                    k.v.chu(nhom_start::TEN, o(chu.left + 5.0, chu.top, 300.0, 44.0), 16.0, Net::Thuong, Can::Trai, m.phu);
                } else {
                    k.v.chu_gon(t, chu, 16.0, Net::Thuong, false, m.chu);
                }
                k.v.vien(ten, bo, 1.5, m.nhan);
            }
            None => k.v.chu_gon(&s.ten_nhom, chu, 16.0, Net::Dam, false, m.chu),
        }
    }
    for d in s.cac_dong().into_iter().skip(s.dau) {
        match d {
            Dong::Chu(t) if y + 32.0 + O_CAO <= DAY => {
                k.v.chu(t, o(LE + 8.0, y, 300.0, 32.0), 14.0, Net::Dam, Can::Trai, m.chu);
                y += 32.0;
            }
            Dong::App(ds) if y + O_CAO <= DAY => {
                for (c, i) in ds.enumerate() {
                    let r = o(LE + c as f32 * o_rong, y, o_rong, O_CAO);
                    // Đang tìm thì Enter mở kết quả đầu, nên khoanh nó lại.
                    if !s.tim.is_empty() && i == 0 && k.phim.is_none() {
                        k.v.vien(r, bo.min(12.0), 1.5, m.nhan);
                    }
                    k.bam(Nut::App(i), r, bo.min(12.0));
                    let (ten, muc) = &s.ds[i];
                    let anh = o(r.left + (o_rong - 36.0) / 2.0, y + 10.0, 36.0, 36.0);
                    if let Some(app) = s.con.get(muc) {
                        ve_nhom(k, anh, app, &mut can);
                    } else {
                        match HINH.lock().unwrap().get(&khoa(muc)) {
                            Some(a) => k.v.anh(a, anh),
                            None => {
                                k.v.hinh('\u{ECAA}', anh, 22.0, m.phu);
                                can.push((khoa(muc), muc.clone()));
                            }
                        }
                    }
                    if i < s.ghim {
                        let vach = |x: f32| k.v.dac(o(x - 1.5, y + 8.0, 3.0, O_CAO - 24.0), 1.5, m.nhan);
                        match dich {
                            Some(Dich::Vao(d)) if d == muc => k.v.vien(r, bo.min(12.0), 2.0, m.nhan),
                            Some(Dich::Truoc(Some(d))) if d == muc => vach(r.left),
                            Some(Dich::Truoc(None)) if i + 1 == s.ghim => vach(r.right),
                            _ => {}
                        }
                    }
                    let c = o(r.left + 5.0, y + 50.0, o_rong - 10.0, 34.0);
                    if k.v.rong(ten, 12.0, Net::Thuong) <= o_rong - 10.0 {
                        k.v.chu(ten, o(c.left, c.top, o_rong - 10.0, 18.0), 12.0, Net::Thuong, Can::Giua, m.chu);
                    } else {
                        k.v.chu_giua(ten, c, 12.0, Net::Thuong, m.chu);
                    }
                }
                y += O_CAO;
            }
            Dong::ChuTep if y + 32.0 <= DAY => {
                let cu = s.tep.cau != s.tim;
                let chu = match s.tep.tong {
                    // Đang đi lại các ổ đĩa thì kết quả còn trên màn hình là của câu trước.
                    _ if cu && (s.tep.ds.is_empty() || DA_THAY.load(Relaxed) > 0) => match DA_THAY.load(Relaxed) {
                        0 => "Đang tìm file…".into(),
                        n => format!("Đang quét ổ đĩa lần đầu, đã thấy {} file…", so(n)),
                    },
                    0 => "Không có file hay thư mục nào".into(),
                    n if n > s.tep.ds.len() => format!("File và thư mục: {} kết quả, đây là {} kết quả khớp nhất", so(n), s.tep.ds.len()),
                    _ => "File và thư mục".to_string(),
                };
                k.v.chu(&chu, o(LE + 8.0, y, 520.0, 32.0), 14.0, Net::Dam, Can::Trai, m.chu);
                y += 32.0;
            }
            Dong::Tep(i) if y + TEP_CAO <= DAY => {
                let (r, t) = (o(LE, y, RONG - 2.0 * LE, TEP_CAO), &s.tep.ds[i]);
                let x = o(r.right - 46.0, y + 2.0, 44.0, 44.0);
                // Nút nằm trên dòng nên phải đứng trước dòng trong danh sách chỗ bấm.
                k.nut.push((x, Nut::Chua(i)));
                if s.ds.is_empty() && i == 0 && k.phim.is_none() {
                    k.v.vien(r, bo.min(12.0), 1.5, m.nhan);
                }
                k.bam(Nut::Tep(i), r, bo.min(12.0));
                if k.re == Some(Nut::Chua(i)) {
                    k.v.dac(x, bo.min(12.0), m.nen2.pha(m.chu, 0.12));
                }
                k.v.hinh('\u{E838}', x, 15.0, m.phu);
                k.vien_phim(Nut::Chua(i), x, bo.min(12.0));
                let anh = o(LE + 10.0, y + 10.0, 28.0, 28.0);
                match HINH.lock().unwrap().get(&khoa_tep(&t.duong)) {
                    Some(a) => k.v.anh(a, anh),
                    None => {
                        k.v.hinh(if t.thu_muc { '\u{E8B7}' } else { '\u{E8A5}' }, anh, 18.0, m.phu);
                        can.push((khoa_tep(&t.duong), t.duong.clone()));
                    }
                }
                let (cha, ten) = t.duong.rsplit_once('\\').unwrap_or(("", &t.duong));
                k.v.chu_gon(ten, o(LE + 50.0, y + 4.0, x.left - LE - 58.0, 22.0), 14.0, Net::Thuong, false, m.chu);
                k.v.chu_gon(cha, o(LE + 50.0, y + 25.0, x.left - LE - 58.0, 18.0), 12.0, Net::Thuong, false, m.phu);
                y += TEP_CAO;
            }
            _ => break,
        }
    }

    k.v.dac(o(LE, CAO - 69.0, RONG - 2.0 * LE, 1.0), 0.0, m.vien);
    let y = CAO - 56.0;
    k.nut_chu(Nut::CaiDat, o(LE, y, 84.0, 44.0), bo, "Cài đặt", false);
    if let Some(n) = s.hoi {
        return {
            let chu = match (n, &s.hen) {
                (Nut::Hen, Some(h)) => format!("Bấm lần nữa để huỷ hẹn tắt lúc {}", h.gio),
                (Nut::Tat, _) => "Bấm lần nữa để tắt máy".into(),
                _ => "Bấm lần nữa để khởi động lại".to_string(),
            };
            k.nut_chu(n, o(RONG - LE - 330.0, y, 330.0, 44.0), bo, &chu, true);
            can
        };
    }
    if let Some(d) = &s.dien {
        let mut x = RONG - LE - 446.0;
        for (i, ten) in ["giờ", "phút", "giây"].into_iter().enumerate() {
            let (r, dang) = (o(x, y, 48.0, 44.0), d.dang == i);
            let chu = o(x + 14.0, y, 30.0, 44.0);
            k.v.dac(r, bo, m.nen2);
            if dang && s.nhay {
                k.con_tro(&d.o[i], chu, 16.0);
            }
            if d.o[i].is_empty() {
                k.v.chu("0", o(chu.left + if dang { 4.0 } else { 0.0 }, y, 26.0, 44.0), 16.0, Net::Thuong, Can::Trai, m.phu);
            } else {
                k.v.chu(&d.o[i], chu, 16.0, Net::Thuong, Can::Trai, m.chu);
            }
            k.v.vien(r, bo, if dang { 1.5 } else { 1.0 }, if dang { m.nhan } else { m.vien });
            k.v.chu(ten, o(x + 53.0, y, 36.0, 44.0), 14.0, Net::Thuong, Can::Trai, m.chu);
            k.nut.push((r, Nut::So(i)));
            x += 90.0;
        }
        k.nut_chu(Nut::DatHen, o(x, y, 96.0, 44.0), bo, "Hẹn tắt", true);
        k.nut_chu(Nut::ThoiHen, o(x + 104.0, y, 72.0, 44.0), bo, "Huỷ", false);
        return can;
    }
    let hen = s.hen.as_ref().map(|h| format!("Tắt {}", h.gio));
    k.nut_chu(Nut::Hen, o(RONG - LE - 466.0, y, 88.0, 44.0), bo, hen.as_deref().unwrap_or("Hẹn giờ"), hen.is_some());
    let r = o(LE, 20.0, RONG - 2.0 * LE, 44.0);
    let mut x = RONG - LE - 370.0;
    for (n, ten, day) in [(Nut::Khoa, "Khoá", 68.0), (Nut::Ngu, "Ngủ", 64.0), (Nut::Lai, "Khởi động lại", 126.0), (Nut::Tat, "Tắt máy", 88.0)] {
        k.nut_chu(n, o(x, y, day, 44.0), bo, ten, false);
        x += day + 8.0;
    }
    k.nut.push((O { right: if s.tim.is_empty() { r.right } else { r.right - 44.0 }, ..r }, Nut::OTim));
    can
}

fn khoa(muc: &str) -> String {
    format!("start:{muc}")
}

/// Câu tìm dài nhất bao nhiêu chữ.
const DAI: usize = 40;

/// Một phím chữ gõ vào ô tìm hay tên nhóm. Trả về false là chữ không đổi.
fn go_chu(t: &mut String, c: Option<char>) -> bool {
    match c {
        Some('\u{8}') => _ = t.pop(),
        // Ctrl+V.
        Some('\u{16}') => match crate::kho::chu_de_dan() {
            Some(d) => *t = noi_chu(std::mem::take(t), &d),
            None => return false,
        },
        Some(c) if !c.is_control() && t.chars().count() < DAI => t.push(c),
        _ => return false,
    }
    true
}

/// Nối chữ dán vào câu tìm: xuống dòng và tab thành khoảng trắng, quá dài thì cắt.
fn noi_chu(t: String, dan: &str) -> String {
    let dan = dan.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().chain(dan.chars().filter(|c| !c.is_control())).take(DAI).collect()
}

fn khoa_tep(duong: &str) -> String {
    format!("tep:{duong}")
}

impl Start {
    pub fn moi(h: HWND) -> Start {
        Start { h, mo: false, dong_luc: Instant::now(), tim: String::new(), go: false, nhay: true, dau: 0, ds: Vec::new(), ghim: 0, goi_y: 0, tep: KetQua::default(), nut: Vec::new(), re: None, phim: None, hoi: None, dien: None, hen: None, nhom: None, ten: None, ten_nhom: String::new(), con: HashMap::new(), keo: None }
    }

    /// Mép trên của phần cuộn được.
    fn dinh(&self) -> f32 {
        if self.nhom.is_some() { DAU + DAU_NHOM_CAO } else { DAU }
    }

    fn xep(&mut self, c: &CaiDat) {
        let ds = APP.lock().unwrap();
        if self.tim.trim().is_empty() {
            let cac_o = nhom_start::cac_o(c);
            self.con.clear();
            let nhom = self.nhom.as_ref().and_then(|m| nhom_start::nhom_cua(&cac_o, m));
            if let Some(n) = nhom {
                (self.ds, self.goi_y, self.ten_nhom) = (ds_ghim(&n.app, &ds), 0, n.ten.clone());
                self.ghim = self.ds.len();
                return;
            }
            (self.nhom, self.ten) = (None, None);
            let ghim = ds_ghim(c.ghim_start.as_deref().unwrap_or_default(), &ds);
            self.ds.clear();
            for NhomStart { ten, app } in cac_o {
                let hien = ds_ghim(&app, &ds);
                if app.len() == 1 {
                    self.ds.extend(hien);
                } else if !hien.is_empty() {
                    let ma = format!("{DAU_NHOM}{}", app[0]);
                    self.con.insert(ma.clone(), hien.into_iter().map(|a| a.1).collect());
                    self.ds.push((ten, ma));
                }
            }
            self.ghim = self.ds.len();
            let nay = unsafe { GetSystemTimeAsFileTime() };
            let nay = (nay.dwHighDateTime as u64) << 32 | nay.dwLowDateTime as u64;
            let them = MOC.lock().unwrap().as_ref().map(|m| goi_y(&ds, &ghim, m, nay)).unwrap_or_default();
            self.goi_y = them.len();
            self.ds.extend(them);
            self.ds.extend(ds.iter().cloned());
        } else {
            (self.ds, self.ghim, self.goi_y) = (loc(&ds, &self.tim), 0, 0);
            // Hai hàng app khớp nhất, để file bên dưới còn thấy được.
            self.ds.truncate(2 * COT);
        }
    }

    fn cac_dong(&self) -> Vec<Dong> {
        if self.nhom.is_some() {
            return (0..self.ds.len()).step_by(COT).map(|i| Dong::App(i..(i + COT).min(self.ds.len()))).collect();
        }
        cac_dong(self.ghim, self.goi_y, self.ds.len(), (!self.tim.trim().is_empty()).then_some(self.tep.ds.len()))
    }

    fn tim_moi(&mut self, t: String, c: &CaiDat) {
        (self.nhom, self.ten) = (None, None);
        (self.tim, self.nhay, self.dau, self.re, self.phim, self.hoi, self.dien) = (t, true, 0, None, None, None, None);
        self.xep(c);
        if self.tim.trim().is_empty() {
            self.tep = KetQua::default();
        } else {
            tim_file::hoi(&self.tim, self.h.0 as isize, TIN_TEP);
        }
    }
}

impl App {
    pub fn mo_start(&mut self) {
        if self.start.mo || self.start.dong_luc.elapsed() < Duration::from_millis(250) {
            return self.dong_start();
        }
        self.hen_goi_y(false);
        (self.start.mo, self.start.go) = (true, false);
        self.start.tim_moi(String::new(), &self.c);
        let h = self.start.h;
        let so = h.0 as isize;
        // Mỗi lần mở đọc lại, vì có thể vừa cài app mới; trong lúc đó hiện danh sách cũ.
        let chua_ghim = self.c.ghim_start.is_none();
        std::thread::spawn(move || {
            let ds = ung_dung::moi_app();
            *MOC.lock().unwrap() = Some(ung_dung::doc_moc(&ds));
            *APP.lock().unwrap() = ds.clone();
            gui(so, TIN_MOI);
            if chua_ghim {
                // Không đọc được thì để trống, người dùng tự ghim.
                *GHIM_WIN.lock().unwrap() = Some(doc_ghim_win(&ds).unwrap_or_default());
                gui(so, TIN_MOI);
            }
        });
        // Đọc bảng file chỉ mất vài giây, nên chuẩn bị luôn trong lúc người dùng còn chưa gõ.
        if self.c.tim_admin {
            tim_file::hoi("", so, TIN_TEP);
        }
        self.ve_start();
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(h);
            SetTimer(Some(h), 1, GetCaretBlinkTime(), None);
        }
    }

    /// Nút kính lúp: cùng bảng với nút Start, con trỏ nằm sẵn trong ô tìm.
    pub fn mo_tim(&mut self) {
        self.mo_start();
        if self.start.mo {
            self.start.go = true;
            self.ve_start();
        }
    }

    pub fn dong_start(&mut self) {
        self.thoi_keo_start();
        self.luu_ten_nhom();
        if std::mem::take(&mut self.start.mo) {
            (self.start.dong_luc, self.start.tep) = (Instant::now(), KetQua::default());
            // Hình của file thì nhiều và ít khi cần lại.
            HINH.lock().unwrap().retain(|k, _| !k.starts_with("tep:"));
            self.xin_hinh.retain(|k, _| !k.starts_with("tep:"));
            unsafe {
                let _ = KillTimer(Some(self.start.h), 1);
                let _ = ShowWindow(self.start.h, SW_HIDE);
            }
        }
    }

    pub fn ve_start(&mut self) {
        if !self.start.mo {
            return;
        }
        let tam = self.cho_nut(NutThanh::Start).map_or(self.vung.left, |r| (r.left + r.right) / 2);
        let r = self.tren_thanh(tam, RONG, CAO);
        let canh = (36.0 * self.ti_le).round() as i32;
        let (mut nut, mut can) = (Vec::new(), Vec::new());
        let s = &self.start;
        let xong = self.v.len_cua_so(s.h, r, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), s.re, s.phim);
            can = ve(&mut k, self.c.bo_cuc, s);
            nut = k.nut;
        });
        self.start.nut = nut;
        self.bo_ve_hong(xong);
        for (khoa, muc) in can {
            // Hình nào không lấy được thì năm giây mới xin lại.
            if self.xin_hinh.get(&khoa).is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                self.xin_hinh.insert(khoa.clone(), Instant::now());
                let _ = self.viec.send(Viec::Hinh { khoa, muc, ghim: true, cua_so: None, canh });
            }
        }
    }

    /// Sửa các ô ghim rồi ghi lại. Nhóm đang mở thì vẫn mở, trừ khi nó vừa tan.
    fn sua_o(&mut self, f: impl FnOnce(&mut Vec<NhomStart>)) {
        let mut o = nhom_start::cac_o(&self.c);
        let cu = self.start.nhom.as_ref().and_then(|m| nhom_start::nhom_cua(&o, m)).map(|n| n.app.clone()).unwrap_or_default();
        f(&mut o);
        self.start.nhom = cu.into_iter().find(|a| nhom_start::nhom_cua(&o, a).is_some());
        self.doi(|c| nhom_start::ghi(c, o));
        self.start.xep(&self.c);
        self.ve_start();
    }

    fn mo_nhom(&mut self, ma: &str) {
        let s = &mut self.start;
        (s.nhom, s.dau, s.re, s.phim) = (Some(ma.trim_start_matches(DAU_NHOM).into()), 0, None, s.phim.map(|_| Nut::Ve));
        s.xep(&self.c);
        self.ve_start();
    }

    fn dong_nhom(&mut self) {
        let s = &mut self.start;
        (s.nhom, s.dau, s.re, s.phim) = (None, 0, None, s.phim.map(|_| Nut::App(0)));
        s.xep(&self.c);
        self.ve_start();
    }

    /// Tên mặc định thì để trống ô, khỏi phải xoá trước khi gõ.
    fn sua_ten_nhom(&mut self) {
        let s = &mut self.start;
        (s.ten, s.nhay, s.phim) = (Some(if s.ten_nhom == nhom_start::TEN { String::new() } else { s.ten_nhom.clone() }), true, None);
        self.ve_start();
    }

    fn luu_ten_nhom(&mut self) {
        let (Some(t), Some(ma)) = (self.start.ten.take(), self.start.nhom.clone()) else { return };
        let t = if t.trim().is_empty() { nhom_start::TEN } else { t.trim() };
        self.sua_o(|o| {
            if let Some(n) = o.iter_mut().find(|o| o.app.contains(&ma)) {
                n.ten = t.into();
            }
        });
    }

    /// Bỏ lượt kéo đang dở.
    fn thoi_keo_start(&mut self) {
        let Some(k) = self.start.keo.take() else { return };
        let _ = unsafe { ReleaseCapture() };
        if k.dang {
            unsafe {
                let _ = ShowWindow(self.goi_y, SW_HIDE);
                let _ = KillTimer(Some(self.start.h), HEN_CUON);
            }
            self.ve_start();
        }
    }

    /// Chuột đang nắm một icon và vừa tới `p` trên màn hình, `cho` trong menu.
    fn re_keo_start(&mut self, p: POINT, cho: (f32, f32)) {
        let s = &mut self.start;
        let Some(k) = &mut s.keo else { return };
        k.cho = cho;
        let xa = (8.0 * self.ti_le) as i32;
        if k.huy || !k.dang && (p.x - k.tu.x).abs() < xa && (p.y - k.tu.y).abs() < xa {
            return;
        }
        let vua = !std::mem::replace(&mut k.dang, true);
        let (ma, ten) = (k.ma.clone(), k.ten.clone());
        if vua {
            (s.re, s.phim, s.hoi, s.dien) = (None, None, None, None);
            unsafe { SetTimer(Some(s.h), HEN_CUON, 250, None) };
        }
        let dich = cho_tha(&s.nut, s, &ma, cho);
        let da = ma.starts_with(DAU_NHOM) || self.c.ghim_start.iter().flatten().any(|m| m.eq_ignore_ascii_case(&ma));
        let t = match &dich {
            Some(Dich::Vao(d)) if d.starts_with(DAU_NHOM) => "Thả vào nhóm",
            Some(Dich::Vao(_)) => "Thả để gom nhóm",
            Some(Dich::Ra) => "Thả để đưa ra khỏi nhóm",
            Some(Dich::Truoc(_)) if da => "Thả vào đây",
            Some(Dich::Truoc(_)) => "Thả để ghim",
            None => &ten,
        };
        let doi = s.keo.as_mut().is_some_and(|k| std::mem::replace(&mut k.dich, dich.clone()) != dich);
        if vua || doi {
            self.ve_start();
        }
        let hinh = HINH.lock().unwrap().get(&khoa(ma.trim_start_matches(DAU_NHOM))).cloned();
        self.ve_nhan_keo(p, &hinh, t);
    }

    /// Kéo tới mép thì cuộn.
    fn cuon_luc_keo(&mut self) {
        let Some(k) = self.start.keo.as_ref().filter(|k| k.dang && !k.huy) else { return };
        let (y, dinh) = (k.cho.1, self.start.dinh());
        if (dinh - 24.0..dinh + 24.0).contains(&y) {
            self.cuon_start(-1);
        } else if (DAY - 24.0..CAO).contains(&y) {
            self.cuon_start(1);
        }
    }

    fn cuon_start(&mut self, buoc: isize) {
        let s = &mut self.start;
        let tong = s.cac_dong().len();
        let cu = s.dau;
        (s.dau, s.re) = (s.dau.saturating_add_signed(buoc).min(tong.saturating_sub(5)), None);
        let keo = s.keo.as_ref().filter(|k| k.dang).map(|k| k.cho);
        if keo.is_some() && s.dau == cu {
            return;
        }
        self.ve_start();
        // Các ô vừa chạy đi dưới chuột, nên tính lại chỗ thả.
        if let Some(cho) = keo {
            self.re_keo_start(chuot(), cho);
        }
    }

    fn bam_start(&mut self, n: Nut) {
        let (hoi, dien) = (self.start.hoi.take(), self.start.dien.take());
        match n {
            Nut::App(i) => {
                if let Some((_, muc)) = self.start.ds.get(i).cloned() {
                    if muc.starts_with(DAU_NHOM) {
                        return self.mo_nhom(&muc);
                    }
                    ung_dung::mo_app(muc);
                }
            }
            Nut::Tep(i) => {
                if let Some(t) = self.start.tep.ds.get(i) {
                    ung_dung::mo_app(t.duong.clone());
                }
            }
            Nut::Chua(i) => {
                if let Some(t) = self.start.tep.ds.get(i) {
                    _ = std::process::Command::new(r"C:\Windows\explorer.exe").raw_arg(format!("/select,\"{}\"", t.duong)).spawn();
                }
            }
            Nut::OTim | Nut::XoaTim => {
                self.start.go = true;
                if n == Nut::XoaTim {
                    self.start.tim_moi(String::new(), &self.c);
                }
                self.start.phim = None;
                return self.ve_start();
            }
            Nut::Ve => return self.dong_nhom(),
            Nut::Ten => return self.sua_ten_nhom(),
            Nut::CaiDat => self.mo_cai_dat(),
            Nut::Hen if self.start.hen.is_none() => {
                (self.start.dien, self.start.phim, self.start.nhay) = (Some(Dien::default()), None, true);
                return self.ve_start();
            }
            Nut::So(i) => {
                self.start.dien = dien.map(|d| Dien { dang: i, ..d });
                return self.ve_start();
            }
            Nut::DatHen => {
                match dien.as_ref().map_or(0, Dien::giay) {
                    // Chưa điền gì thì ở lại cho điền.
                    0 => self.start.dien = dien,
                    giay => self.hen_tat(giay),
                }
                return self.ve_start();
            }
            Nut::ThoiHen => return self.ve_start(),
            Nut::Khoa => _ = unsafe { LockWorkStation() },
            // Ngủ xong hàm này mới trở về, nên không để nó giữ luồng cửa sổ.
            Nut::Ngu => _ = std::thread::spawn(|| unsafe { SetSuspendState(0, 0, 0) }),
            Nut::Lai | Nut::Tat | Nut::Hen if hoi != Some(n) => {
                self.start.hoi = Some(n);
                self.start.phim = self.start.phim.map(|_| n);
                return self.ve_start();
            }
            Nut::Hen => {
                self.hen_tat(0);
                return self.ve_start();
            }
            Nut::Lai | Nut::Tat => tat_may(if n == Nut::Tat { "/s" } else { "/r" }),
        }
        self.dong_start();
    }

    /// `giay` là 0 thì huỷ hẹn.
    fn hen_tat(&mut self, giay: u32) {
        self.start.hen = (giay > 0).then(|| HenTat { luc: Instant::now() + Duration::from_secs(giay as u64), gio: gio_sau(giay), da_bao: giay <= 60 });
        match &self.start.hen {
            Some(h) => {
                let gio = format!("Máy sẽ tắt lúc {}", h.gio);
                self.nhan(&gio, "Muốn huỷ thì bấm lại nút đó trong Start", "");
            }
            None => self.nhan("Đã huỷ hẹn tắt máy", "", ""),
        }
    }

    /// Gọi mỗi giây.
    pub fn xem_hen_tat(&mut self) {
        let Some(h) = &mut self.start.hen else { return };
        let nay = Instant::now();
        let con = h.luc.saturating_duration_since(nay).as_secs_f32() - nay.saturating_duration_since(h.luc).as_secs_f32();
        match buoc_hen(con, h.da_bao) {
            Buoc::Cho => {}
            Buoc::Bao => {
                h.da_bao = true;
                let huy = format!("Muốn huỷ: mở Start, bấm nút \"Tắt {}\"", h.gio);
                self.nhan("Máy sắp tắt, còn chưa tới 1 phút", &huy, "");
                let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
            }
            Buoc::Tat => {
                self.start.hen = None;
                tat_may("/s");
            }
            Buoc::Lo => {
                self.start.hen = None;
                self.nhan("Đã bỏ hẹn tắt máy", "Máy ngủ qua giờ hẹn", "");
            }
        }
    }

    fn go_start(&mut self, v: VIRTUAL_KEY) {
        if let Some(k) = self.start.keo.as_mut().filter(|k| k.dang) {
            if v == VK_ESCAPE {
                (k.huy, k.dich) = (true, None);
                let _ = unsafe { ShowWindow(self.goi_y, SW_HIDE) };
                self.ve_start();
            }
            return;
        }
        let s = &mut self.start;
        if s.ten.is_some() {
            match v {
                VK_ESCAPE => s.ten = None,
                VK_RETURN | VK_TAB => return self.luu_ten_nhom(),
                _ => return,
            }
            return self.ve_start();
        }
        if let Some(d) = &mut s.dien {
            let lui = v == VK_LEFT || v == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            match v {
                VK_ESCAPE => s.dien = None,
                VK_RETURN => return self.bam_start(Nut::DatHen),
                VK_TAB | VK_LEFT | VK_RIGHT => d.dang = (d.dang + if lui { 2 } else { 1 }) % 3,
                _ => return,
            }
            s.nhay = true;
            return self.ve_start();
        }
        let huong = match v {
            VK_ESCAPE if s.hoi.is_some() => {
                s.hoi = None;
                return self.ve_start();
            }
            VK_ESCAPE if !s.tim.is_empty() => {
                s.tim_moi(String::new(), &self.c);
                return self.ve_start();
            }
            VK_ESCAPE if s.nhom.is_some() => return self.dong_nhom(),
            VK_ESCAPE => return self.dong_start(),
            VK_RETURN => {
                // Kết quả của câu trước thì chưa mở vội, kẻo mở nhầm file.
                let dau = if s.tim.is_empty() { None } else if !s.ds.is_empty() { Some(Nut::App(0)) } else { (s.tep.cau == s.tim && !s.tep.ds.is_empty()).then_some(Nut::Tep(0)) };
                if let Some(n) = s.phim.or(dau) {
                    self.bam_start(n);
                }
                return;
            }
            VK_NEXT => return self.cuon_start(4),
            VK_PRIOR => return self.cuon_start(-4),
            VK_TAB if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 => Huong::Truoc,
            VK_LEFT => Huong::Truoc,
            VK_TAB | VK_RIGHT => Huong::Sau,
            VK_UP => Huong::Len,
            VK_DOWN => Huong::Xuong,
            _ => return,
        };
        let moi = di(&s.nut, s.phim, huong);
        // Hết hàng nhìn thấy thì cuộn thêm một dòng rồi đi tiếp.
        let cuon = match (s.phim, moi, huong) {
            (Some(n), Some(m), Huong::Xuong) if la_muc(n) && !la_muc(m) => 1,
            (Some(n), m, Huong::Len) if la_muc(n) && s.dau > 0 && !m.is_some_and(la_muc) => -1,
            _ => 0,
        };
        let cu = (s.dau, s.phim);
        if cuon != 0 {
            self.cuon_start(cuon);
            if self.start.dau != cu.0 {
                self.start.phim = di(&self.start.nut, cu.1, huong).filter(|n| la_muc(*n)).or(cu.1);
                return self.ve_start();
            }
        }
        self.start.phim = moi;
        self.ve_start();
    }
}

fn la_muc(n: Nut) -> bool {
    matches!(n, Nut::App(_) | Nut::Tep(_) | Nut::Chua(_))
}

/// Ghim thêm vào cuối, hay bỏ ghim.
pub fn doi_ghim(ds: &mut Vec<String>, muc: String) {
    let co = ds.iter().position(|m| m.eq_ignore_ascii_case(&muc)).map(|i| ds.remove(i)).is_some();
    if !co {
        ds.push(muc);
    }
}

fn chuot() -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

pub extern "system" fn tin_start(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cho = |a: &App| {
        let (x, y) = diem(lp, a.ti_le);
        tim(&a.start.nut, x, y)
    };
    let re = |a: &mut App, n| {
        if a.start.re != n {
            a.start.re = n;
            a.ve_start();
        }
    };
    match tin {
        TIN_MOI => {
            app(|a| {
                if a.c.ghim_start.is_none() && let Some(ds) = GHIM_WIN.lock().unwrap().take() {
                    a.doi(|c| c.ghim_start = Some(ds));
                }
                a.start.xep(&a.c);
                a.ve_start();
            });
        }
        TIN_TEP => {
            app(|a| {
                let mut k = KQ.lock().unwrap();
                if a.start.mo && k.cau == a.start.tim {
                    a.start.tep = std::mem::take(&mut k);
                    drop(k);
                    a.ve_start();
                }
            });
        }
        WM_RBUTTONUP => {
            let Some((muc, da, dau, trai, phai, trong)) = app(|a| {
                let Some(Nut::App(i)) = cho(a) else { return None };
                let s = &a.start;
                let muc = s.ds.get(i)?.1.clone();
                let da = a.c.ghim_start.iter().flatten().any(|m| m.eq_ignore_ascii_case(&muc));
                let ghim = &s.ds[..s.ghim];
                let ma = |i: usize| ghim.get(i).map(|x| x.1.clone());
                let trai = i.checked_sub(1).filter(|_| i < s.ghim).and_then(ma);
                let phai = (i + 1 < s.ghim).then(|| ma(i + 2));
                Some((muc, da, ma(0), trai, phai, s.nhom.is_some()))
            })
            .flatten() else {
                return LRESULT(0);
            };
            let nhom = muc.starts_with(DAU_NHOM);
            let mut ds = vec![(1, "Mở", false)];
            if nhom {
                ds.extend([(8, "Đổi tên", false), (9, "Bỏ nhóm", false)]);
            } else {
                ds.push((2, if da { "Bỏ ghim khỏi Start" } else { "Ghim vào Start" }, false));
            }
            if da || nhom {
                ds.push((3, "Đưa lên đầu", false));
            }
            if trai.is_some() {
                ds.push((5, "Sang trái", false));
            }
            if phai.is_some() {
                ds.push((6, "Sang phải", false));
            }
            if trong {
                ds.push((7, "Đưa ra khỏi nhóm", false));
            }
            let tren_thanh = ung_dung::ghim_cua(&muc);
            if !nhom {
                ds.push((4, if tren_thanh.is_some() { "Bỏ ghim khỏi taskbar" } else { "Ghim vào taskbar" }, false));
            }
            let chon = menu(h, &ds);
            app(|a| match chon {
                0 => {}
                1 if nhom => a.mo_nhom(&muc),
                1 => {
                    ung_dung::mo_app(muc);
                    a.dong_start();
                }
                4 => a.sua_ghim(|ds| doi_ghim(ds, tren_thanh.unwrap_or(muc))),
                8 => {
                    a.mo_nhom(&muc);
                    a.sua_ten_nhom();
                }
                9 => a.sua_o(|o| nhom_start::tan(o, &muc)),
                2 if da => a.sua_o(|o| nhom_start::bo(o, &muc)),
                _ => {
                    let dich = match chon {
                        3 => Dich::Truoc(dau),
                        5 => Dich::Truoc(trai),
                        6 => Dich::Truoc(phai.flatten()),
                        7 => Dich::Ra,
                        _ => Dich::Truoc(None),
                    };
                    let mo = a.start.nhom.clone();
                    a.sua_o(|o| nhom_start::tha(o, mo.as_deref(), &muc, &dich));
                }
            });
        }
        WM_LBUTTONDOWN => {
            app(|a| {
                let n = cho(a);
                if n != Some(Nut::Ten) {
                    a.luu_ten_nhom();
                }
                let Some(Nut::App(i)) = n.filter(|_| a.start.tim.trim().is_empty()) else { return };
                let Some((ten, ma)) = a.start.ds.get(i).cloned() else { return };
                a.start.keo = Some(Keo { ma, ten, tu: chuot(), cho: diem(lp, a.ti_le), dang: false, huy: false, dich: None });
                unsafe { SetCapture(h) };
            });
        }
        // Cửa sổ khác giành mất chuột: coi như không kéo nữa.
        WM_CAPTURECHANGED => _ = app(App::thoi_keo_start),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                a.re_keo_start(chuot(), diem(lp, a.ti_le));
                if a.start.keo.as_ref().is_some_and(|k| k.dang) {
                    return;
                }
                let n = cho(a);
                re(a, n)
            });
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_TIMER if wp.0 == HEN_CUON => _ = app(App::cuon_luc_keo),
        WM_TIMER => {
            app(|a| {
                if a.start.go || a.start.ten.is_some() || a.start.dien.is_some() {
                    a.start.nhay = !a.start.nhay;
                    a.ve_start();
                }
            });
        }
        WM_MOUSEWHEEL => _ = app(|a| a.cuon_start(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 })),
        WM_LBUTTONUP => {
            app(|a| {
                let keo = a.start.keo.as_ref().map(|k| (k.dang, k.ma.clone(), k.dich.clone()));
                a.thoi_keo_start();
                if let Some((true, ma, dich)) = keo {
                    if let Some(dich) = dich {
                        let mo = a.start.nhom.clone();
                        a.sua_o(|o| nhom_start::tha(o, mo.as_deref(), &ma, &dich));
                    }
                    return;
                }
                (a.start.phim, a.start.nhay, a.start.go) = (None, true, false);
                match cho(a) {
                    Some(n) => a.bam_start(n),
                    None => a.ve_start(),
                }
            });
        }
        // Giữ Enter không được tính là bấm lần hai: lần hai ở nút Tắt máy là tắt thật.
        WM_KEYDOWN if wp.0 == VK_RETURN.0 as usize && lp.0 >> 30 & 1 != 0 => {}
        WM_KEYDOWN => _ = app(|a| a.go_start(VIRTUAL_KEY(wp.0 as u16))),
        WM_CHAR => {
            app(|a| {
                if let Some(d) = &mut a.start.dien {
                    match char::from_u32(wp.0 as u32) {
                        Some('\u{8}') => d.xoa(),
                        Some(c) => d.go(c),
                        None => {}
                    }
                    a.start.nhay = true;
                    return a.ve_start();
                }
                if a.start.keo.as_ref().is_some_and(|k| k.dang) {
                    return;
                }
                let c = char::from_u32(wp.0 as u32);
                if let Some(t) = &mut a.start.ten {
                    if go_chu(t, c) {
                        a.start.nhay = true;
                        a.ve_start();
                    }
                    return;
                }
                let mut t = a.start.tim.clone();
                if !go_chu(&mut t, c) {
                    return;
                }
                a.start.go = true;
                a.start.tim_moi(t, &a.c);
                a.ve_start();
            });
        }
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => crate::roi_di(h, wp, lp, App::dong_start),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::tim_file::Tep;
    use crate::ve::Ve;

    fn ds(t: &[&str]) -> Vec<(String, String)> {
        t.iter().map(|t| (t.to_string(), t.to_string())).collect()
    }

    #[test]
    fn tim_khong_can_dau() {
        let d = ds(&["Bảng điều khiển", "Máy tính", "Google Chrome", "Paint", "Character Map"]);
        let t = |c: &str| loc(&d, c).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!((t("may ti"), t("CHR"), t("ĐIỀU"), t("xyz").len()), (vec!["Máy tính".into()], vec!["Google Chrome".into()], vec!["Bảng điều khiển".into()], 0));
        assert_eq!(t("p"), ["Paint", "Character Map"]);
        assert_eq!(cac_dong(2, 3, 6, None), [Dong::Chu("Đã ghim"), Dong::App(0..2), Dong::Chu("Gợi ý"), Dong::App(2..5), Dong::Chu("Tất cả app"), Dong::App(5..6)]);
        assert_eq!(cac_dong(2, 0, 9, None), [Dong::Chu("Đã ghim"), Dong::App(0..2), Dong::Chu("Tất cả app"), Dong::App(2..8), Dong::App(8..9)]);
        assert_eq!(cac_dong(0, 0, 0, None), []);
        assert_eq!(cac_dong(0, 0, 1, Some(2)), [Dong::Chu("App"), Dong::App(0..1), Dong::ChuTep, Dong::Tep(0), Dong::Tep(1)]);
        assert_eq!([0, 999, 1000, 1234567].map(so), ["0", "999", "1.000", "1.234.567"]);
        let d = [("Command Prompt".into(), "shell:AppsFolder\\{1AC14E77}\\cmd.exe".into()), ("Cmdlet".into(), "x".into())];
        assert_eq!(loc(&d, "cmd").iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Cmdlet", "Command Prompt"], "go ten file chay cung ra");
    }

    #[test]
    fn goi_y_app_moi_va_vua_dung() {
        let ngay = 24 * 3600 * 10_000_000u64;
        let nay = 100 * ngay;
        let d = ds(&["Cũ", "Mới 1", "Mới 2", "Mới 3", "Mới 4", "Gỡ cài đặt Mới 1", "C:\\Git\\ReleaseNotes.html", "Ghim", "Dùng xưa", "Vừa dùng", "Mới mà đã mở", "Dùng nữa"]);
        let m = |cai, dung| Moc { cai: cai * ngay, dung: dung * ngay };
        let gio = [m(10, 0), m(95, 0), m(96, 0), m(97, 0), m(98, 0), m(99, 0), m(99, 0), m(99, 99), m(1, 20), m(1, 99), m(99, 98), m(0, 50)];
        let moc: HashMap<_, _> = d.iter().map(|a| a.1.clone()).zip(gio).collect();
        let ten = |n: u64| goi_y(&d, &ds(&["GHIM", "Ghim"]), &moc, n).into_iter().map(|a| a.0).collect::<Vec<_>>();
        assert_eq!(ten(nay), ["Mới 4", "Mới 3", "Mới 2", "Vừa dùng", "Mới mà đã mở", "Dùng nữa"]);
        assert_eq!(ten(nay + 30 * ngay), ["Vừa dùng", "Mới mà đã mở", "Dùng nữa", "Dùng xưa"], "lau khong mo thi thoi la app moi");
        assert!(goi_y(&d, &[], &HashMap::new(), nay).is_empty());
    }

    /// In ra gợi ý thật trên máy: cargo test goi_y_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn goi_y_that() {
        let ds = std::thread::spawn(ung_dung::moi_app).join().unwrap();
        let t = Instant::now();
        let moc = ung_dung::doc_moc(&ds);
        println!("{} app trong {:?}, co luc cai {}, co lan dung {}", moc.len(), t.elapsed(), moc.values().filter(|m| m.cai > 0).count(), moc.values().filter(|m| m.dung > 0).count());
        let nay = unsafe { GetSystemTimeAsFileTime() };
        let nay = (nay.dwHighDateTime as u64) << 32 | nay.dwLowDateTime as u64;
        for a in goi_y(&ds, &[], &moc, nay) {
            println!("{} {:?}", a.0, moc[&a.1]);
        }
        let mut moi: Vec<_> = ds.iter().filter(|a| moc[&a.1].cai + 7 * 24 * 3600 * 10_000_000 > nay).map(|a| (&a.0, moc[&a.1].dung > 0)).collect();
        moi.sort();
        println!("cai trong 7 ngay: {moi:?}");
    }

    #[test]
    fn ghim_cua_start_rieng() {
        let m = |t: &str, ma: &str| (t.to_string(), ma.to_string());
        let d = [m("Zalo", "shell:AppsFolder\\z"), m("Máy tính", "shell:AppsFolder\\Calc!App")];
        let j = r#"{"pinnedList":[{"desktopAppLink":"%APPDATA%\\Programs\\Zalo.lnk"},{"packagedAppId":"calc!app"},{"desktopAppLink":"C:\\khong co\\La.lnk"},{"la":1}]}"#;
        let g = ghim_tu_json(j, &d).unwrap();
        assert_eq!(g, ["shell:AppsFolder\\z", "shell:AppsFolder\\calc!app", "C:\\khong co\\La.lnk"]);
        assert_eq!(ds_ghim(&g, &d), d, "app da go thi an di");
        assert!(ghim_tu_json("hong", &d).is_none());
        let mut g: Vec<String> = ["a", "b"].map(Into::into).into();
        doi_ghim(&mut g, "c".into());
        doi_ghim(&mut g, "A".into());
        assert_eq!(g, ["b", "c"]);
    }

    /// Đọc danh sách ghim thật của Windows: cargo test ghim_win_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn ghim_win_that() {
        let ds = std::thread::spawn(ung_dung::moi_app).join().unwrap();
        let t = Instant::now();
        let g = doc_ghim_win(&ds).unwrap();
        println!("{} muc trong {:?}, hien {}; theo app {}", g.len(), t.elapsed(), ds_ghim(&g, &ds).len(), g.iter().filter(|m| m.starts_with("shell:")).count());
        println!("cmd: {:?}", loc(&ds, "cmd"));
    }

    /// Vẽ ra điểm ảnh BGRA để soi bằng mắt: `ANH=đường-dẫn cargo test menu_start::tests::ve_ra_anh -- --ignored`.
    #[test]
    #[ignore = "ghi file ảnh, chỉ chạy khi cần xem"]
    fn ve_ra_anh() {
        let (v, mut a) = (Ve::mo().unwrap(), crate::anh_chup::Tam::moi(1220, 680).unwrap());
        let app = ds(&["Google Chrome", "Zalo", "Cài đặt Android", "Chạy chương trình bất kỳ trong hộp", "Paint", "HM Ai Office (bản zip cũ)", "Claude"]);
        let dien = std::env::var("DIEN").is_ok();
        for (i, (tim, go, re)) in [("", false, Some(Nut::OTim)), ("hợp đồng", true, Some(Nut::Chua(1)))].into_iter().enumerate() {
            let tep = tep_mau(if go { 9 } else { 0 }, tim);
            let s = Start { ds: app[..if go { 2 } else { 7 }].to_vec(), ghim: if go { 0 } else { 3 }, goi_y: if go { 0 } else { 2 }, tim: tim.into(), go, tep, hen: go.then(|| HenTat { luc: Instant::now(), gio: "23:45".into(), da_bao: false }), dien: dien.then(|| Dien { o: if go { ["1".into(), "30".into(), String::new()] } else { Default::default() }, dang: if go { 1 } else { 0 } }), ..Start::moi(HWND::default()) };
            let s = match std::env::var("NHOM") {
                Ok(_) => {
                    let mut ds = app.clone();
                    ds[1] = ("Văn phòng".into(), "nhom:x".into());
                    let keo = Keo { ma: "Paint".into(), ten: "Paint".into(), tu: POINT::default(), cho: (0.0, 0.0), dang: true, huy: false, dich: Some(if go { Dich::Ra } else { Dich::Truoc(Some("nhom:x".into())) }) };
                    Start { ds, ghim: if go { 7 } else { 3 }, goi_y: if go { 0 } else { 2 }, con: [("nhom:x".to_string(), vec!["a".into(), "b".into(), "c".into()])].into(), nhom: go.then(|| "x".into()), ten: go.then(|| "Văn ph".into()), keo: Some(keo), ..Start::moi(HWND::default()) }
                }
                Err(_) => s,
            };
            let nho = crate::anh_chup::Tam::moi(RONG as i32, CAO as i32).unwrap();
            let r = RECT { left: 0, top: 0, right: RONG as i32, bottom: CAO as i32 };
            let mut k = Khung::moi(&v, CaiDat { nen: "toi".into(), nhan: "#0078D4".into(), ..Default::default() }.bang(), re, None);
            v.len_anh(nho.dc, r, |_| _ = ve(&mut k, BoCuc::MotThanh, &s)).unwrap();
            a.chep(5 + i as i32 * 610, 10, nho.dc, &r).unwrap();
        }
        std::fs::write(std::env::var("ANH").unwrap(), a.diem()).unwrap();
    }

    fn tep_mau(n: usize, cau: &str) -> KetQua {
        KetQua { cau: cau.into(), tong: n * 1000, ds: (0..n).map(|i| Tep { duong: format!("D:\\Công việc\\Năm 2026\\Hợp đồng thuê nhà số {i} bản đã ký và đóng dấu gửi khách hàng ngày 28 tháng 12.docx"), thu_muc: i % 3 == 0 }).collect() }
    }

    #[test]
    fn nut_du_lon_va_khong_de_nhau() {
        let v = Ve::mo().unwrap();
        let s = Start { ds: ds(&vec!["App có tên rất là dài dòng"; 80]), ghim: 80, nhom: Some("x".into()), ten_nhom: "Tên nhóm ".repeat(9), ..Start::moi(HWND::default()) };
        let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
        ve(&mut k, BoCuc::BaCum, &s);
        assert_eq!(k.nut.iter().filter(|n| matches!(n.1, Nut::App(_))).count(), 5 * COT);
        for (i, (r, n)) in k.nut.iter().enumerate() {
            let khac = |q: &O| r.right <= q.left || q.right <= r.left || r.bottom <= q.top || q.bottom <= r.top;
            assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && k.nut[i + 1..].iter().all(|(q, _)| khac(q)), "{n:?}");
        }
        for (hoi, app, it_nhat, dien) in [(None, 80, 16, false), (Some(Nut::Tat), 80, 16, false), (None, 3, 3 + 2 * 7, false), (None, 80, 16, true)] {
            let s = Start { ds: ds(&vec!["App có tên rất là dài dòng"; app]), ghim: if app > 3 { 13 } else { 0 }, hoi, tim: "a".into(), tep: tep_mau(60, "a"), dien: dien.then(Dien::default), ..Start::moi(HWND::default()) };
            let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
            assert!(!ve(&mut k, BoCuc::BaCum, &s).is_empty());
            assert!(k.nut.len() >= it_nhat);
            for (i, (r, n)) in k.nut.iter().enumerate() {
                assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && r.left >= 0.0 && r.right <= RONG && r.bottom <= CAO, "{n:?}");
                let khac = |q: &O| r.right <= q.left || q.right <= r.left || r.bottom <= q.top || q.bottom <= r.top;
                assert!(k.nut[i + 1..].iter().all(|(q, b)| khac(q) || matches!((n, b), (Nut::Chua(x), Nut::Tep(y)) if x == y)), "{n:?}");
            }
        }
    }

    #[test]
    fn tha_vao_dau() {
        let mut s = Start { ds: ds(&["a", "nhom:b", "c", "goi y", "khac"]), ghim: 3, goi_y: 1, ..Start::moi(HWND::default()) };
        let v = Ve::mo().unwrap();
        let ve_nut = |s: &Start| {
            let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
            ve(&mut k, BoCuc::MotThanh, s);
            k.nut
        };
        let nut = ve_nut(&s);
        let rong = (RONG - 2.0 * LE) / COT as f32;
        // Ô thứ mấy, chỗ nào trong ô (0 tới 1).
        let tai = |o: f32, phan: f32| (LE + (o + phan) * rong, DAU + 50.0);
        let truoc = |m: &str| Some(Dich::Truoc(Some(m.into())));
        let t = |s: &Start, ma: &str, cho| cho_tha(&nut, s, ma, cho);
        assert_eq!([t(&s, "c", tai(0.0, 0.1)), t(&s, "c", tai(0.0, 0.5)), t(&s, "c", tai(0.0, 0.9)), t(&s, "c", tai(1.0, 0.5))], [truoc("a"), Some(Dich::Vao("a".into())), truoc("nhom:b"), Some(Dich::Vao("nhom:b".into()))]);
        assert_eq!([t(&s, "a", tai(2.0, 0.9)), t(&s, "a", tai(4.0, 0.5)), t(&s, "a", tai(0.0, 0.5))], [Some(Dich::Truoc(None)), Some(Dich::Truoc(None)), None]);
        assert_eq!(t(&s, "nhom:b", tai(0.0, 0.45)), truoc("a"), "nhom khong long vao nhau");
        assert_eq!([t(&s, "a", (LE + 5.0, DAU + 32.0 + O_CAO + 50.0)), t(&s, "a", (-9.0, DAU + 50.0)), t(&s, "a", (50.0, CAO - 20.0))], [None, None, None], "Goi y, ngoai menu, hang nut");
        s.ghim = 0;
        assert_eq!([t(&s, "khac", (50.0, DAU + 10.0)), t(&s, "khac", (50.0, DAU + 80.0))], [Some(Dich::Truoc(None)), None], "chua ghim gi");
        let s = Start { ds: ds(&["a", "b"]), ghim: 2, nhom: Some("a".into()), ..Start::moi(HWND::default()) };
        let nut = ve_nut(&s);
        let t = |cho| cho_tha(&nut, &s, "b", cho);
        assert_eq!([t((LE + 20.0, DAU + 20.0)), t((LE + rong * 0.45, s.dinh() + 40.0)), t((300.0, DAY - 40.0))], [Some(Dich::Ra), truoc("a"), Some(Dich::Truoc(None))]);
    }

    #[test]
    fn hen_tat_may() {
        let ds = [(61.0, false), (60.0, false), (31.0, false), (59.0, true), (0.5, true), (0.0, true), (-2.0, true)].map(|(c, b)| buoc_hen(c, b));
        assert_eq!(ds, [Buoc::Cho, Buoc::Bao, Buoc::Bao, Buoc::Cho, Buoc::Cho, Buoc::Tat, Buoc::Tat]);
        // Máy vừa ngủ dậy: chưa kịp báo, hoặc báo rồi mới ngủ.
        assert_eq!([(10.0, false), (-1.0, false), (-9000.0, false), (-31.0, true), (-9000.0, true)].map(|(c, b)| buoc_hen(c, b)), [const { Buoc::Lo }; 5]);
    }

    #[test]
    fn dien_gio_hen() {
        let go = |t: &str| {
            let mut d = Dien::default();
            t.chars().for_each(|c| if c == '<' { d.xoa() } else if c == '>' { d.dang += 1 } else { d.go(c) });
            (d.o.join(":"), d.dang, d.giay())
        };
        assert_eq!(go("013005"), ("01:30:05".into(), 2, 5405));
        assert_eq!(go(">45"), (":45:".into(), 2, 2700));
        assert_eq!(go("1>5"), ("1:5:".into(), 1, 3900));
        assert_eq!(go("997777"), ("23:59:59".into(), 2, 86399), "qua muc thi ve muc lon nhat");
        assert_eq!(go("01300512"), ("01:30:12".into(), 2, 5412), "o da du thi viet lai");
        assert_eq!(go("0130<<<<a -"), ("::".into(), 0, 0));
        assert_eq!(go(""), ("::".into(), 0, 0));
    }

    #[test]
    fn dan_vao_o_tim() {
        assert_eq!(noi_chu("ext:pdf ".into(), "  Hợp đồng\r\n\tthuê\u{0} nhà \r\n"), "ext:pdf Hợp đồng thuê nhà");
        assert_eq!(noi_chu("a".into(), &"ộ".repeat(99)).chars().count(), DAI);
        assert_eq!(noi_chu("a ".into(), " \r\n"), "a ");
    }

    /// Chạy: cargo test doc_app_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn doc_app_that() {
        let t = Instant::now();
        let ds = std::thread::spawn(ung_dung::moi_app).join().unwrap();
        println!("{} app, {:?}: {:?}", ds.len(), t.elapsed(), &ds[..5]);
        assert!(ds.len() > 20 && ds.is_sorted_by_key(|d| khong_dau(&d.0)));
    }
}
