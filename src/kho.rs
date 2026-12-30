//! Kho: những thứ vừa chép (chỉ giữ trong RAM, tắt app là hết, trừ mục người dùng ghim) và ảnh, video đã chụp bằng app.
//! Không đụng tới Win+V của Windows. App giữ mật khẩu đánh dấu "đừng ghi lại" thì ở đây cũng bỏ qua.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_BITMAP, CF_UNICODETEXT};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::anh_chup::{self, Tam};
use crate::cai_dat::{BoCuc, Phan};
use crate::chup::bao_vien;
use crate::hinh::{self, Anh};
use crate::quay::thu_muc_video;
use crate::thanh::Nut as NutThanh;
use crate::thong_bao::{self, ThongBao};
use crate::ve::{Can, Huong, Khung, Net, O, di, o, tim};
use crate::{App, app, diem, gio_ngay, gui, theo_doi_chuot, ung_dung};

/// Có thứ mới trong kho.
const TIN_MOI: u32 = WM_APP + 16;
const RONG: f32 = 440.0;
const CAO: f32 = 576.0;
const DAU: f32 = 64.0;
const HANG: f32 = 64.0;
const THAY: usize = 7;
/// Giữ bấy nhiêu mục chưa ghim, trong đó ảnh nhiều nhất bấy nhiêu.
const TOI_DA: usize = 100;
const ANH_TOI_DA: usize = 50;
/// Các ảnh chưa ghim cộng lại nặng nhất bấy nhiêu byte, kẻo tốn RAM.
const ANH_NANG: usize = 200 << 20;
const DA_CHEP: &str = "Đã chép chữ";
/// Chữ dài hơn (đơn vị UTF-16) hay ảnh nhiều điểm hơn thì không giữ, kẻo tốn RAM.
const CHU_DAI: usize = 200_000;
const ANH_LON: i64 = 60_000_000;

enum Chua {
    Chu(String),
    /// Ảnh nén PNG, rộng, cao.
    Anh(Vec<u8>, i32, i32),
}

struct Muc {
    dau: u64,
    chua: Chua,
    hinh: Option<Arc<Anh>>,
    luc: i64,
    /// Mục ghim đứng trên cùng, không bị đẩy ra hay xoá hết, và được ghi ra ổ đĩa.
    ghim: AtomicBool,
}

#[derive(Clone)]
struct Tep {
    duong: PathBuf,
    luc: i64,
    nang: u64,
    hinh: Option<Arc<Anh>>,
}

/// Mục ghim đứng trước theo thứ tự ghim, rồi tới mục mới nhất.
static CLIP: Mutex<Vec<Arc<Muc>>> = Mutex::new(Vec::new());
static TEP: Mutex<Vec<Tep>> = Mutex::new(Vec::new());

enum Viec {
    /// Clipboard vừa đổi.
    Doc,
    /// Xem lại thư mục ảnh.
    XemTep,
    Chep(u64),
    Luu(u64),
    /// Đọc lại các mục đã ghim từ ổ đĩa.
    DocGhim,
    /// Mục vừa được ghim, bỏ ghim hay xoá: ghi hoặc xoá file của nó.
    Ghim(Arc<Muc>),
    ChepTep(PathBuf),
    Bo(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    Trang(usize),
    /// Bấm cả hàng: mục đã chép thì chép lại, ảnh thì mở.
    Hang(usize),
    Chep(usize),
    Luu(usize),
    /// Ghim hay bỏ ghim.
    Ghim(usize),
    Xoa(usize),
    /// Xoá hết những thứ đã chép, hay mở thư mục ảnh.
    Chung,
}

pub struct Kho {
    pub h: HWND,
    viec: Sender<Viec>,
    trang: usize,
    /// Hàng đầu tiên đang thấy.
    dau: usize,
    /// Các hàng đang thấy, bắt đầu từ `dau`.
    thay: Vec<La>,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
    phim: Option<Nut>,
    mo: bool,
    dong_luc: Instant,
    /// Đang nghe clipboard.
    nghe: bool,
}

/// Đúng thứ người dùng nhìn thấy trên một hàng. Danh sách có thể đổi giữa lúc vẽ và lúc bấm, nên không bấm theo số thứ tự.
#[derive(Clone, PartialEq)]
enum La {
    Clip(u64),
    Tep(PathBuf),
}

/// Một hàng trên màn hình.
struct Hien {
    la: La,
    hinh: Option<Arc<Anh>>,
    bieu: char,
    chinh: String,
    phu: String,
    chep: bool,
    luu: bool,
    /// Đang ghim hay không; ảnh đã chụp thì không ghim được.
    ghim: Option<bool>,
}

fn bay_gio() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)
}

fn dau_vet(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

/// Đưa mục ghim lên trước, ngoài ra giữ nguyên thứ tự.
fn xep_ghim(ds: &mut [Arc<Muc>]) {
    ds.sort_by_key(|m| !m.ghim.load(Relaxed));
}

/// Có sẵn thì kéo lên đầu, mục ghim thì đứng yên. Trả về false khi phải làm mục mới.
fn len_dau(ds: &mut Vec<Arc<Muc>>, dau: u64) -> bool {
    let Some(i) = ds.iter().position(|m| m.dau == dau) else { return false };
    if !ds[i].ghim.load(Relaxed) {
        let m = ds.remove(i);
        ds.insert(0, m);
        xep_ghim(ds);
    }
    true
}

fn them(ds: &mut Vec<Arc<Muc>>, m: Muc) {
    ds.insert(0, Arc::new(m));
    let (mut so, mut anh, mut nang) = (0, 0, 0);
    ds.retain(|m| {
        if m.ghim.load(Relaxed) {
            return true;
        }
        let mut giu = so < TOI_DA;
        if let Chua::Anh(b, ..) = &m.chua {
            (anh, nang) = (anh + 1, nang + b.len());
            giu &= anh <= ANH_TOI_DA && (anh == 1 || nang <= ANH_NANG);
        }
        so += giu as usize;
        giu
    });
    xep_ghim(ds);
}

fn thu_muc_ghim() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("ghim-clipboard")
}

/// Mục đang ghim thì ghi ra file, không còn ghim thì xoá file. Ghi ra file tạm rồi đổi tên, để mất điện giữa chừng không để lại file dở.
fn luu_ghim(d: &Path, m: &Muc) -> std::io::Result<()> {
    let (duoi, b) = match &m.chua {
        Chua::Chu(t) => ("txt", t.as_bytes()),
        Chua::Anh(b, ..) => ("png", &b[..]),
    };
    let f = d.join(format!("{:016x}.{duoi}", m.dau));
    if !m.ghim.load(Relaxed) {
        return std::fs::remove_file(f).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) });
    }
    if f.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(d)?;
    let tam = f.with_extension("tam");
    std::fs::write(&tam, b)?;
    std::fs::rename(tam, f)
}

/// Các mục đã ghim, theo thứ tự ghim. File hỏng thì bỏ qua.
fn doc_ghim(d: &Path) -> Vec<Muc> {
    let mut ds: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    ds.sort();
    let mot = |(luc, p): (SystemTime, PathBuf)| {
        // Lấy lại dấu vết từ tên file, để lúc bỏ ghim xoá đúng file đó.
        let dau = u64::from_str_radix(p.file_stem()?.to_str()?, 16).ok()?;
        let (chua, hinh) = match p.extension()?.to_str()? {
            "txt" => (Chua::Chu(std::fs::read_to_string(&p).ok()?), None),
            "png" => {
                let b = std::fs::read(&p).ok()?;
                let (rong, cao, _) = hinh::doc_byte(&b).ok()?;
                let hinh = hinh::tu_byte(&b, 112, 16.0).ok();
                (Chua::Anh(b, rong as i32, cao as i32), hinh)
            }
            _ => return None,
        };
        Some(Muc { dau, chua, hinh, luc: luc.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64, ghim: true.into() })
    };
    ds.into_iter().filter_map(mot).collect()
}

/// Đang mở clipboard, bỏ đi là đóng.
struct Mo;

impl Mo {
    fn thu() -> Option<Mo> {
        (0..10).find_map(|i| {
            std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 20 }));
            unsafe { OpenClipboard(None) }.is_ok().then_some(Mo)
        })
    }
}

impl Drop for Mo {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn khoi<R>(kieu: u32, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
    unsafe {
        let g = HGLOBAL(GetClipboardData(kieu).ok()?.0);
        let p = GlobalLock(g);
        if p.is_null() {
            return None;
        }
        let ra = f(std::slice::from_raw_parts(p.cast(), GlobalSize(g)));
        let _ = GlobalUnlock(g);
        Some(ra)
    }
}

/// Chữ đang nằm trong clipboard, cho người dùng tự dán: khác với kho, chữ app khác dặn đừng nhớ cũng lấy.
pub fn chu_de_dan() -> Option<String> {
    let _mo = Mo::thu()?;
    khoi(CF_UNICODETEXT.0 as u32, |b| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).take(1000).collect::<Vec<_>>()))
}

enum DocDuoc {
    Chu(String),
    Anh(Tam),
}

fn doc_clipboard() -> Option<DocDuoc> {
    let _mo = Mo::thu()?;
    unsafe {
        let ma = |t: PCWSTR| RegisterClipboardFormatW(t);
        let co = |k: u32| IsClipboardFormatAvailable(k).is_ok();
        if co(ma(w!("ExcludeClipboardContentFromMonitorProcessing"))) || co(ma(w!("Clipboard Viewer Ignore"))) {
            return None;
        }
        let nho = ma(w!("CanIncludeInClipboardHistory"));
        if co(nho) && khoi(nho, |b| b.iter().take(4).all(|x| *x == 0)).unwrap_or(true) {
            return None;
        }
        // Excel, Word đưa cả chữ lẫn ảnh: lấy chữ thôi, xin ảnh thì Excel phải vẽ lại cả bảng.
        if co(CF_UNICODETEXT.0 as u32) {
            let t = khoi(CF_UNICODETEXT.0 as u32, |b| {
                let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).take(CHU_DAI + 1).collect();
                (u.len() <= CHU_DAI).then(|| String::from_utf16_lossy(&u))
            })??;
            return Some(t).filter(|t| !t.trim().is_empty()).map(DocDuoc::Chu);
        }
        if !co(CF_BITMAP.0 as u32) {
            return None;
        }
        let anh = HBITMAP(GetClipboardData(CF_BITMAP.0 as u32).ok()?.0);
        let mut b = BITMAP::default();
        GetObjectW(anh.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast()));
        if b.bmWidth < 1 || b.bmHeight < 1 || b.bmWidth as i64 * b.bmHeight as i64 > ANH_LON {
            return None;
        }
        let mut t = Tam::moi(b.bmWidth, b.bmHeight).ok()?;
        let dc = CreateCompatibleDC(None);
        let cu = SelectObject(dc, anh.into());
        let xong = t.chep(0, 0, dc, &RECT { right: b.bmWidth, bottom: b.bmHeight, ..Default::default() });
        SelectObject(dc, cu);
        let _ = DeleteDC(dc);
        xong.ok()?;
        t.diem().chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Some(DocDuoc::Anh(t))
    }
}

/// Đầu đoạn chữ, gom về một dòng.
fn gon(t: &str) -> String {
    t.chars().take(400).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Chép liền tay thì lời báo cũ còn đang chờ bị bỏ, kẻo chúng nối đuôi nhau.
fn xep_bao(h: &mut VecDeque<ThongBao>, t: &str) {
    h.retain(|b| b.tieu_de != DA_CHEP);
    h.push_front(ThongBao { tieu_de: DA_CHEP.into(), noi_dung: gon(t), tep: Some(String::new()), ..Default::default() });
}

/// Chính app này vừa chép thì nơi chép đã báo rồi.
fn app_tu_chep() -> bool {
    let mut pid = 0;
    unsafe { GetClipboardOwner().is_ok_and(|h| GetWindowThreadProcessId(h, Some(&mut pid)) != 0) && pid == std::process::id() }
}

/// Đọc thứ vừa chép vào kho.
fn doc() {
    let (dau, luc) = (|b: &[u8]| dau_vet(b), bay_gio());
    match doc_clipboard() {
        Some(DocDuoc::Chu(t)) => {
            let mut ds = CLIP.lock().unwrap();
            let dau = dau(t.as_bytes());
            // Có app báo một lần chép thành nhiều lần cách nhau một chút.
            let lap = ds.first().is_some_and(|m| m.dau == dau && luc - m.luc <= 1);
            if !lap && !app_tu_chep() {
                xep_bao(&mut thong_bao::HANG.lock().unwrap(), &t);
            }
            if !len_dau(&mut ds, dau) {
                them(&mut ds, Muc { dau, chua: Chua::Chu(t), hinh: None, luc, ghim: false.into() });
            }
        }
        Some(DocDuoc::Anh(mut t)) => {
            let (rong, cao) = (t.rong, t.cao);
            let dau = dau(t.diem());
            if len_dau(&mut CLIP.lock().unwrap(), dau) {
                return;
            }
            if let Ok(png) = anh_chup::thanh_png(t.diem(), rong as u32, cao as u32) {
                let hinh = hinh::tu_byte(&png, 112, 16.0).ok();
                them(&mut CLIP.lock().unwrap(), Muc { dau, chua: Chua::Anh(png, rong, cao), hinh, luc, ghim: false.into() });
            }
        }
        None => {}
    }
}

/// Ảnh trong thư mục Screenshots và video app đã quay, mới nhất đứng đầu.
fn liet_ke(anh: Option<PathBuf>, video: Option<PathBuf>) -> Vec<Tep> {
    let trong = |thu_muc: Option<PathBuf>, giu: fn(&str) -> bool| {
        thu_muc.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().filter(move |f| giu(&f.file_name().to_string_lossy().to_lowercase()))
    };
    let la_anh: fn(&str) -> bool = |t| [".png", ".jpg", ".jpeg"].iter().any(|d| t.ends_with(d));
    let la_video: fn(&str) -> bool = |t| t.starts_with("quay màn hình") && t.ends_with(".mp4");
    let mut ds: Vec<Tep> = trong(anh, la_anh)
        .chain(trong(video, la_video))
        .filter_map(|f| {
            let m = f.metadata().ok()?;
            let luc = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            Some(Tep { duong: f.path(), luc, nang: m.len(), hinh: None })
        })
        .collect();
    ds.sort_by_key(|t| std::cmp::Reverse(t.luc));
    // shortcut: chỉ hiện 200 file mới nhất, thêm trang khi có người cần xem xa hơn.
    ds.truncate(200);
    ds
}

fn la_video(p: &Path) -> bool {
    p.extension().is_some_and(|d| d.eq_ignore_ascii_case("mp4"))
}

fn chep_png(h: isize, png: &[u8]) -> Result<(), String> {
    let viec = || {
        let (rong, cao, diem) = hinh::doc_byte(png)?;
        let mut t = Tam::moi(rong as i32, cao as i32)?;
        t.diem().copy_from_slice(&diem);
        anh_chup::chep_anh(HWND(h as *mut _), &mut t)
    };
    viec().map_err(|e| e.message())
}

/// Bỏ vào Thùng rác. Ổ nào không có Thùng rác thì Windows tự hỏi.
fn bo_file(p: &Path) -> bool {
    let tu: Vec<u16> = p.to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut v = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(tu.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut v) == 0 && !v.fAnyOperationsAborted.as_bool() }
}

fn chay(h: isize, thanh: isize) -> Sender<Viec> {
    let (gui_ra, nhan) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let tim_muc = |dau: u64| CLIP.lock().unwrap().iter().find(|m| m.dau == dau).cloned();
        let mut cho: VecDeque<Viec> = Default::default();
        while let Some(v) = cho.pop_front().or_else(|| nhan.recv().ok()) {
            match v {
                Viec::Doc => {
                    // App vừa chép có thể còn đang ghi nốt, và hay báo nhiều lần liền nhau.
                    std::thread::sleep(Duration::from_millis(150));
                    cho.extend(nhan.try_iter().filter(|v| !matches!(v, Viec::Doc)));
                    doc();
                }
                Viec::XemTep => {
                    let mut ds = liet_ke(anh_chup::thu_muc().ok(), thu_muc_video().ok());
                    let cu = std::mem::take(&mut *TEP.lock().unwrap());
                    for t in &mut ds {
                        t.hinh = cu.iter().find(|c| c.duong == t.duong && c.luc == t.luc).and_then(|c| c.hinh.clone());
                    }
                    *TEP.lock().unwrap() = ds.clone();
                    gui(h, TIN_MOI);
                    for t in ds.iter().filter(|t| t.hinh.is_none() && !la_video(&t.duong)) {
                        // Người dùng bấm gì đó thì làm việc đó trước, lát mở lại vẫn vẽ tiếp được.
                        cho.extend(nhan.try_iter());
                        if !cho.is_empty() {
                            break;
                        }
                        let Some(a) = std::fs::read(&t.duong).ok().and_then(|b| hinh::tu_byte(&b, 112, 16.0).ok()) else { continue };
                        if let Some(o) = TEP.lock().unwrap().iter_mut().find(|o| o.duong == t.duong) {
                            o.hinh = Some(a);
                        }
                        gui(h, TIN_MOI);
                    }
                }
                Viec::Chep(dau) => {
                    let kq = match tim_muc(dau).as_deref() {
                        Some(Muc { chua: Chua::Chu(t), .. }) => anh_chup::chep_nguyen(HWND(h as *mut _), t).map_err(|e| e.message()),
                        Some(Muc { chua: Chua::Anh(b, ..), .. }) => chep_png(h, b),
                        None => continue,
                    };
                    match kq {
                        Ok(()) => bao_vien("Đã chép lại", "Dán bằng Ctrl+V", ""),
                        Err(e) => bao_vien("Không chép được", e.trim(), ""),
                    }
                }
                Viec::Luu(dau) => {
                    let Some(m) = tim_muc(dau) else { continue };
                    let Chua::Anh(b, ..) = &m.chua else { continue };
                    match anh_chup::luu_png(b) {
                        Ok(p) => bao_vien("Đã lưu ảnh, bấm để mở", &p.file_name().unwrap_or_default().to_string_lossy(), &p.to_string_lossy()),
                        Err(e) => bao_vien("Không lưu được", e.trim(), ""),
                    }
                }
                Viec::DocGhim => {
                    let ghim = doc_ghim(&thu_muc_ghim());
                    let mut ds = CLIP.lock().unwrap();
                    for m in ghim {
                        match ds.iter().find(|c| c.dau == m.dau) {
                            Some(c) => c.ghim.store(true, Relaxed),
                            None => ds.push(Arc::new(m)),
                        }
                    }
                    xep_ghim(&mut ds);
                }
                Viec::Ghim(m) => {
                    if let Err(e) = luu_ghim(&thu_muc_ghim(), &m) {
                        let ten = if m.ghim.swap(false, Relaxed) { "Không ghim được" } else { "Không bỏ ghim được" };
                        xep_ghim(&mut CLIP.lock().unwrap());
                        bao_vien(ten, &e.to_string(), "");
                    }
                }
                Viec::ChepTep(p) => match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| chep_png(h, &b)) {
                    Ok(()) => bao_vien("Đã chép ảnh", "Dán bằng Ctrl+V", ""),
                    Err(e) => bao_vien("Không chép được", e.trim(), ""),
                },
                Viec::Bo(p) => {
                    if !bo_file(&p) && p.exists() {
                        cho.push_back(Viec::XemTep); // hiện lại
                        bao_vien("Không xoá được", "File đang bận, hoặc bạn đã chọn Không", "");
                    }
                }
            }
            gui(h, TIN_MOI);
            gui(thanh, crate::TIN_CHO_VIEN);
        }
    });
    gui_ra
}

impl Kho {
    pub fn moi(h: HWND, thanh: HWND) -> Kho {
        Kho { h, viec: chay(h.0 as isize, thanh.0 as isize), trang: 0, dau: 0, thay: Vec::new(), nut: Vec::new(), re: None, phim: None, mo: false, dong_luc: Instant::now(), nghe: false }
    }

    /// Bật hay thôi ghi lại những thứ đã chép. Thôi thì quên hết, riêng mục ghim vẫn còn trên ổ đĩa để lần sau bật lại.
    pub fn dat_nghe(&mut self, co: bool) {
        if co != self.nghe {
            self.nghe = co;
            let _ = unsafe { if co { AddClipboardFormatListener(self.h) } else { RemoveClipboardFormatListener(self.h) } };
            if co {
                let _ = self.viec.send(Viec::DocGhim);
            } else {
                CLIP.lock().unwrap().clear();
            }
        }
    }
}

fn so_hang(trang: usize) -> usize {
    if trang == 0 { CLIP.lock().unwrap().len() } else { TEP.lock().unwrap().len() }
}

fn cac_hang(trang: usize, dau: usize) -> Vec<Hien> {
    let nay = unsafe { GetSystemTimeAsFileTime() };
    if trang == 0 {
        let mot = |m: &Arc<Muc>| {
            let (luc, ghim) = (gio_ngay(m.luc, nay), Some(m.ghim.load(Relaxed)));
            match &m.chua {
                Chua::Chu(t) => {
                    let gon = gon(t);
                    Hien { la: La::Clip(m.dau), hinh: None, bieu: if gon.starts_with("http://") || gon.starts_with("https://") { '\u{E71B}' } else { '\u{E8D2}' }, chinh: gon, phu: format!("{} ký tự, {luc}", t.chars().count()), chep: false, luu: false, ghim }
                }
                Chua::Anh(_, r, c) => Hien { la: La::Clip(m.dau), hinh: m.hinh.clone(), bieu: '\u{E8B9}', chinh: format!("Ảnh {r} × {c}"), phu: luc, chep: false, luu: true, ghim },
            }
        };
        return CLIP.lock().unwrap().iter().skip(dau).take(THAY).map(mot).collect();
    }
    let mot = |t: &Tep| {
        let video = la_video(&t.duong);
        let nang = if t.nang >= 1 << 20 { format!("{:.1} MB", t.nang as f32 / 1048576.0).replace('.', ",") } else { format!("{} KB", t.nang.div_ceil(1024)) };
        Hien { la: La::Tep(t.duong.clone()), hinh: t.hinh.clone(), bieu: if video { '\u{E714}' } else { '\u{E8B9}' }, chinh: t.duong.file_stem().unwrap_or_default().to_string_lossy().into(), phu: format!("{}, {nang}", gio_ngay(t.luc, nay)), chep: !video, luu: false, ghim: None }
    };
    TEP.lock().unwrap().iter().skip(dau).take(THAY).map(mot).collect()
}

fn ve(k: &mut Khung<Nut>, b: BoCuc, trang: usize, dau: usize, tong: usize, hang: &[Hien]) {
    let (goc, bo) = if b == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 22.0) };
    let m = k.m;
    k.v.dac(o(0.0, 0.0, RONG, CAO), goc, m.nen);
    k.v.vien(o(0.0, 0.0, RONG, CAO), goc, 1.0, m.vien);
    let mut x = 12.0;
    for (i, ten) in ["Đã chép", "Ảnh đã chụp"].into_iter().enumerate() {
        let r = o(x, 10.0, k.v.rong(ten, 16.0, Net::Dam) + 24.0, 44.0);
        k.bam(Nut::Trang(i), r, bo);
        k.v.chu(ten, r, 16.0, if i == trang { Net::Dam } else { Net::Thuong }, Can::Giua, if i == trang { m.chu } else { m.phu });
        if i == trang {
            k.v.dac(o(x + 12.0, 49.0, r.right - r.left - 24.0, 3.0), 1.5, m.nhan);
        }
        x = r.right + 4.0;
    }
    if hang.is_empty() {
        let t = if trang == 0 { "Chưa có gì. Những thứ bạn chép sẽ hiện ở đây." } else { "Chưa có ảnh nào. Bấm PrtSc để chụp." };
        k.v.chu(t, o(0.0, DAU, RONG, 120.0), 14.0, Net::Thuong, Can::Giua, m.phu);
    }
    for (i, h) in hang.iter().enumerate() {
        let (n, y) = (dau + i, DAU + i as f32 * HANG);
        let mut phai = RONG - 14.0;
        let mut nut = |k: &mut Khung<Nut>, n: Nut, hinh: char| {
            phai -= 44.0;
            let r = o(phai, y + 10.0, 44.0, 44.0);
            // Nút nằm trên hàng nên phải đứng trước hàng trong danh sách chỗ bấm.
            k.nut.push((r, n));
            (r, n, hinh)
        };
        let mut nho = vec![nut(k, Nut::Xoa(n), '\u{E74D}')];
        if h.chep {
            nho.push(nut(k, Nut::Chep(n), '\u{E8C8}'));
        }
        if h.luu {
            nho.push(nut(k, Nut::Luu(n), '\u{E74E}'));
        }
        if let Some(co) = h.ghim {
            nho.push(nut(k, Nut::Ghim(n), if co { '\u{E841}' } else { '\u{E718}' }));
        }
        k.bam(Nut::Hang(n), o(8.0, y + 2.0, RONG - 16.0, HANG - 4.0), bo);
        for (r, n, hinh) in nho {
            let re = k.re == Some(n);
            if re {
                k.v.dac(r, bo, m.nen2.pha(m.chu, 0.12));
            }
            let dang_ghim = h.ghim == Some(true) && matches!(n, Nut::Ghim(_));
            k.v.hinh(hinh, r, 16.0, if dang_ghim { m.nhan } else if re { m.chu } else { m.phu });
            k.vien_phim(n, r, bo);
        }
        let anh = o(16.0, y + 8.0, 48.0, 48.0);
        match &h.hinh {
            Some(a) => k.v.anh(a, anh),
            None => {
                k.v.dac(anh, 7.0, m.nen2);
                k.v.hinh(h.bieu, anh, 20.0, m.phu);
            }
        }
        let rong = phai - 6.0 - 76.0;
        // Chữ dài thì hai dòng.
        let dai = k.v.rong(&h.chinh, 14.0, Net::Thuong) > rong;
        let (tren, cao, duoi) = if dai { (4.0, 38.0, 42.0) } else { (11.0, 22.0, 33.0) };
        k.v.chu_gon(&h.chinh, o(76.0, y + tren, rong, cao), 14.0, Net::Thuong, dai, m.chu);
        k.v.chu_gon(&h.phu, o(76.0, y + duoi, rong, 18.0), 12.0, Net::Thuong, false, m.phu);
    }
    if tong > THAY {
        let (cao, dai) = (THAY as f32 * HANG, (THAY as f32 / tong as f32 * THAY as f32 * HANG).max(28.0));
        k.v.dac(o(RONG - 7.0, DAU + (cao - dai) * dau as f32 / (tong - THAY) as f32, 3.0, dai), 1.5, m.phu);
    }
    let (chu, loi) = if trang == 0 { ("Xoá hết", "Tắt app là mất, trừ mục đã ghim") } else { ("Mở thư mục", "Ảnh xoá sẽ vào Thùng rác") };
    let r = o(RONG - 14.0 - 120.0, CAO - 56.0, 120.0, 44.0);
    k.nut_chu(Nut::Chung, r, bo, chu, false);
    k.v.chu(loi, o(20.0, r.top, 270.0, 44.0), 12.0, Net::Thuong, Can::Trai, m.phu);
}

impl App {
    pub fn mo_kho(&mut self) {
        if self.kho.mo || self.kho.dong_luc.elapsed() < Duration::from_millis(250) {
            return self.dong_kho();
        }
        self.hen_goi_y(false);
        let k = &mut self.kho;
        (k.mo, k.dau, k.re, k.phim) = (true, 0, None, None);
        let _ = k.viec.send(Viec::XemTep);
        let h = k.h;
        self.ve_kho();
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(h);
        }
    }

    fn dong_kho(&mut self) {
        if std::mem::take(&mut self.kho.mo) {
            self.kho.dong_luc = Instant::now();
            let _ = unsafe { ShowWindow(self.kho.h, SW_HIDE) };
        }
    }

    pub fn dat_kho(&mut self) {
        let co = self.c.hien(Phan::Kho);
        self.kho.dat_nghe(co);
        if co { self.ve_kho() } else { self.dong_kho() }
    }

    fn ve_kho(&mut self) {
        if !self.kho.mo {
            return;
        }
        let tam = self.cho_nut(NutThanh::Kho).map_or(self.vung.right, |r| (r.left + r.right) / 2);
        let r = self.tren_thanh(tam, RONG, CAO);
        let tong = so_hang(self.kho.trang);
        let k_ = &mut self.kho;
        k_.dau = k_.dau.min(tong.saturating_sub(THAY));
        let hang = cac_hang(k_.trang, k_.dau);
        k_.thay = hang.iter().map(|h| h.la.clone()).collect();
        let k_ = &self.kho;
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(k_.h, r, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), k_.re, k_.phim);
            ve(&mut k, self.c.bo_cuc, k_.trang, k_.dau, tong, &hang);
            nut = k.nut;
        });
        self.kho.nut = nut;
        self.bo_ve_hong(xong);
    }

    /// Lên xuống bằng phím: đi từng hàng, hết chỗ thì cuộn.
    fn di_hang(&mut self, buoc: isize) {
        let k = &mut self.kho;
        let tong = so_hang(k.trang);
        if tong == 0 {
            return;
        }
        let i = match k.phim {
            Some(Nut::Hang(i) | Nut::Chep(i) | Nut::Luu(i) | Nut::Ghim(i) | Nut::Xoa(i)) => i.saturating_add_signed(buoc).min(tong - 1),
            _ => k.dau,
        };
        k.dau = k.dau.clamp((i + 1).saturating_sub(THAY), i);
        k.phim = Some(Nut::Hang(i));
        self.ve_kho();
    }

    fn bam_kho(&mut self, n: Nut) {
        let k = &mut self.kho;
        let la = |i: usize| i.checked_sub(k.dau).and_then(|i| k.thay.get(i)).cloned();
        let dau = |i: usize| if let Some(La::Clip(d)) = la(i) { Some(d) } else { None };
        let tep = |i: usize| if let Some(La::Tep(p)) = la(i) { Some(p) } else { None };
        let clip = k.trang == 0;
        let viec = match n {
            Nut::Trang(i) => {
                (k.trang, k.dau, k.re) = (i, 0, None);
                None
            }
            Nut::Hang(i) if clip => dau(i).map(Viec::Chep),
            Nut::Hang(i) => {
                if let Some(p) = tep(i) {
                    ung_dung::mo_app(p.to_string_lossy().into());
                }
                return self.dong_kho();
            }
            Nut::Luu(i) => dau(i).map(Viec::Luu),
            Nut::Chep(i) => tep(i).map(Viec::ChepTep),
            Nut::Ghim(i) => {
                let mut ds = CLIP.lock().unwrap();
                let m = ds.iter().find(|m| Some(m.dau) == dau(i)).cloned();
                if let Some(m) = &m {
                    m.ghim.fetch_xor(true, Relaxed);
                    xep_ghim(&mut ds);
                    // Mục vừa đổi chỗ: đang đi bằng phím thì đi theo nó, kẻo bấm lần nữa lại trúng mục khác.
                    if let (Some(_), Some(i)) = (k.phim, ds.iter().position(|x| x.dau == m.dau)) {
                        k.phim = Some(Nut::Ghim(i));
                        k.dau = k.dau.clamp((i + 1).saturating_sub(THAY), i);
                    }
                }
                m.map(Viec::Ghim)
            }
            Nut::Xoa(i) if clip => {
                let mut ds = CLIP.lock().unwrap();
                let m = ds.iter().position(|m| Some(m.dau) == dau(i)).map(|i| ds.remove(i));
                m.filter(|m| m.ghim.swap(false, Relaxed)).map(Viec::Ghim)
            }
            Nut::Xoa(i) => {
                // Bỏ khỏi bảng ngay, file thì luồng kia bỏ vào Thùng rác.
                TEP.lock().unwrap().retain(|t| Some(&t.duong) != tep(i).as_ref());
                tep(i).map(Viec::Bo)
            }
            Nut::Chung if clip => {
                CLIP.lock().unwrap().retain(|m| m.ghim.load(Relaxed));
                None
            }
            Nut::Chung => {
                if let Ok(p) = anh_chup::thu_muc() {
                    ung_dung::mo_app(p.to_string_lossy().into());
                }
                return self.dong_kho();
            }
        };
        let dong = matches!(viec, Some(Viec::Chep(_) | Viec::ChepTep(_) | Viec::Luu(_)));
        if let Some(v) = viec {
            let _ = self.kho.viec.send(v);
        }
        if dong { self.dong_kho() } else { self.ve_kho() }
    }
}

pub extern "system" fn tin_kho(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let re = |a: &mut App, n: Option<Nut>| {
        if a.kho.re != n {
            a.kho.re = n;
            a.ve_kho();
        }
    };
    let cho = |a: &mut App| {
        let (x, y) = diem(lp, a.ti_le);
        tim(&a.kho.nut, x, y)
    };
    match tin {
        WM_CLIPBOARDUPDATE => _ = app(|a| a.kho.viec.send(Viec::Doc)),
        TIN_MOI => _ = app(App::ve_kho),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                let n = cho(a);
                re(a, n)
            });
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_MOUSEWHEEL => {
            app(|a| {
                let nac = -((wp.0 >> 16) as i16 as isize) / 40;
                a.kho.dau = a.kho.dau.saturating_add_signed(nac);
                a.kho.re = None;
                a.ve_kho();
            });
        }
        WM_LBUTTONUP => {
            app(|a| {
                a.kho.phim = None;
                if let Some(n) = cho(a) {
                    a.bam_kho(n);
                }
            });
        }
        WM_KEYDOWN => {
            let lui = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            app(|a| {
                let huong = match VIRTUAL_KEY(wp.0 as u16) {
                    VK_ESCAPE => return a.dong_kho(),
                    VK_UP => return a.di_hang(-1),
                    VK_DOWN => return a.di_hang(1),
                    VK_RETURN | VK_SPACE => {
                        if let Some(n) = a.kho.phim {
                            a.bam_kho(n);
                        }
                        return;
                    }
                    VK_DELETE => {
                        if let Some(Nut::Hang(i)) = a.kho.phim {
                            a.bam_kho(Nut::Xoa(i));
                        }
                        return;
                    }
                    VK_LEFT => Huong::Truoc,
                    VK_TAB if lui => Huong::Truoc,
                    VK_TAB | VK_RIGHT => Huong::Sau,
                    _ => return,
                };
                // Chỗ bấm xếp nút nhỏ trước hàng; đi bằng phím thì theo mắt nhìn: hàng trước, rồi từ trái sang.
                let mut nut = a.kho.nut.clone();
                nut.sort_by(|x, y| x.0.top.total_cmp(&y.0.top).then(x.0.left.total_cmp(&y.0.left)));
                a.kho.phim = di(&nut, a.kho.phim, huong);
                a.ve_kho();
            });
        }
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => crate::roi_di(h, wp, lp, App::dong_kho),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::ve::Ve;

    fn muc(so: u64, anh: bool) -> Muc {
        Muc { dau: so, chua: if anh { Chua::Anh(vec![], 1, 1) } else { Chua::Chu(so.to_string()) }, hinh: None, luc: 0, ghim: false.into() }
    }

    #[test]
    fn giu_dung_so_muc() {
        let mut ds = Vec::new();
        (0..300).for_each(|i| them(&mut ds, muc(i, i % 3 != 0)));
        assert_eq!(ds.len(), TOI_DA);
        assert_eq!(ds.iter().filter(|m| matches!(m.chua, Chua::Anh(..))).count(), ANH_TOI_DA);
        assert_eq!(ds[0].dau, 299);
        assert!(len_dau(&mut ds, 295) && !len_dau(&mut ds, 999));
        assert_eq!((ds[0].dau, ds[1].dau, ds.len()), (295, 299, TOI_DA), "chep lai thi len dau, khong lap");
        // Ảnh nặng thì giữ ít hơn, nhưng ảnh vừa chép thì luôn còn.
        let nang = |dau, phan| Muc { chua: Chua::Anh(vec![0; ANH_NANG / phan], 1, 1), ..muc(dau, true) };
        let mut ds = Vec::new();
        (0..5).for_each(|i| them(&mut ds, nang(i, 3)));
        assert_eq!(ds.iter().map(|m| m.dau).collect::<Vec<_>>(), [4, 3, 2]);
        them(&mut ds, Muc { chua: Chua::Anh(vec![0; ANH_NANG + 1], 1, 1), ..muc(9, true) });
        assert_eq!(ds.iter().map(|m| m.dau).collect::<Vec<_>>(), [9]);
    }

    #[test]
    fn muc_ghim_dung_yen_va_con_lai_sau_khi_tat_app() {
        let mut ds = Vec::new();
        (0..3).for_each(|i| them(&mut ds, muc(i, i == 0)));
        ds.iter().filter(|m| m.dau < 2).for_each(|m| m.ghim.store(true, Relaxed));
        (10..290).for_each(|i| them(&mut ds, muc(i, i % 3 != 0)));
        assert_eq!((ds[0].dau, ds[1].dau, ds[2].dau, ds.len()), (1, 0, 289, TOI_DA + 2), "muc ghim khong bi day ra, khong tinh vao gioi han");
        assert!(len_dau(&mut ds, 0) && len_dau(&mut ds, 280));
        assert_eq!((ds[0].dau, ds[1].dau, ds[2].dau), (1, 0, 280), "chep lai muc ghim thi no dung yen");

        let d = std::env::temp_dir().join(format!("thanh-rieng-ghim-{}", std::process::id()));
        let png = anh_chup::thanh_png(&[9, 8, 7, 255].repeat(6), 3, 2).unwrap();
        let ghim = |dau, chua| Muc { dau, chua, hinh: None, luc: 0, ghim: true.into() };
        let (chu, anh) = (ghim(u64::MAX, Chua::Chu("a\r\nổi 😀".into())), ghim(5, Chua::Anh(png.clone(), 3, 2)));
        luu_ghim(&d, &chu).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        luu_ghim(&d, &anh).unwrap();
        std::fs::write(d.join("00000000000000aa.png"), "hong").unwrap();
        std::fs::write(d.join("la.txt"), "file la").unwrap();
        let lai = doc_ghim(&d);
        assert_eq!(lai.iter().map(|m| m.dau).collect::<Vec<_>>(), [u64::MAX, 5], "dung thu tu ghim, bo qua file hong");
        assert!(matches!(&lai[0].chua, Chua::Chu(t) if t == "a\r\nổi 😀") && matches!(&lai[1].chua, Chua::Anh(b, 3, 2) if *b == png));
        assert!(lai[1].hinh.is_some());
        for m in &lai {
            m.ghim.store(false, Relaxed);
            luu_ghim(&d, m).unwrap();
            luu_ghim(&d, m).unwrap();
        }
        let con = doc_ghim(&d).len();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(con, 0, "bo ghim thi xoa file");
    }

    #[test]
    fn bao_chu_vua_chep() {
        let mut h = VecDeque::from([ThongBao { tieu_de: "Zalo".into(), ..Default::default() }]);
        xep_bao(&mut h, "cũ");
        xep_bao(&mut h, " dòng 1\r\n\tdòng 2 ");
        assert_eq!(h.iter().map(|t| (t.tieu_de.as_str(), t.noi_dung.as_str())).collect::<Vec<_>>(), [(DA_CHEP, "dòng 1 dòng 2"), ("Zalo", "")], "chep lien tay thi chi bao lan cuoi");
    }

    #[test]
    fn liet_ke_anh_va_video() {
        let d = std::env::temp_dir().join(format!("thanh-rieng-kho-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (i, t) in ["cu.PNG", "ghi chu.txt", "Quay màn hình 1.mp4", "phim nha.mp4", "moi.jpg"].iter().enumerate() {
            let f = std::fs::File::create(d.join(t)).unwrap();
            f.set_modified(UNIX_EPOCH + Duration::from_secs(1000 + i as u64)).unwrap();
        }
        let ds: Vec<_> = liet_ke(Some(d.clone()), Some(d.clone())).iter().map(|t| t.duong.file_name().unwrap().to_string_lossy().into_owned()).collect();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(ds, ["moi.jpg", "Quay màn hình 1.mp4", "cu.PNG"]);
        assert!(liet_ke(None, None).is_empty());
    }

    #[test]
    fn nut_du_lon_va_dung_cho() {
        let v = Ve::mo().unwrap();
        let hang: Vec<Hien> = (0..THAY).map(|i| Hien { la: La::Clip(0), hinh: None, bieu: 'a', chinh: "chữ ".repeat(99), phu: "phụ ".repeat(99), chep: i % 3 == 0, luu: i % 3 == 1, ghim: (i % 3 != 0).then_some(i % 2 == 0) }).collect();
        for b in [BoCuc::MotThanh, BoCuc::BaCum] {
            let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
            ve(&mut k, b, 0, 5, 40, &hang);
            assert_eq!(k.nut.len(), 2 + hang.iter().map(|h| 2 + h.chep as usize + h.luu as usize + h.ghim.is_some() as usize).sum::<usize>() + 1);
            for (r, n) in &k.nut {
                assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && r.left >= 0.0 && r.right <= RONG && r.bottom <= CAO, "{n:?}");
                assert_eq!(tim(&k.nut, r.left + 1.0, r.top + 20.0), Some(*n), "bam vao nut nao thi trung nut do");
            }
        }
    }

    /// Vẽ ra điểm ảnh BGRA để soi bằng mắt: `ANH=đường-dẫn cargo test kho::tests::ve_ra_anh -- --ignored`.
    #[test]
    #[ignore = "ghi file ảnh, chỉ chạy khi cần xem"]
    fn ve_ra_anh() {
        let (v, mut a) = (Ve::mo().unwrap(), Tam::moi(900, 600).unwrap());
        let hien = |chinh: &str, luu, ghim| Hien { la: La::Clip(0), hinh: None, bieu: if luu { '\u{E8B9}' } else { '\u{E8D2}' }, chinh: chinh.into(), phu: "120 ký tự, 21:20".into(), chep: false, luu, ghim: Some(ghim) };
        let hang = [hien("Số tài khoản và địa chỉ giao hàng hay phải gửi cho khách", false, true), hien("Ảnh 2560 × 1440", true, true), hien(&"Một đoạn chữ rất dài vừa chép từ trình duyệt để thử xem có gọn không. ".repeat(3), false, false), hien("Ảnh 800 × 600", true, false)];
        for (i, nen) in ["toi", "sang"].into_iter().enumerate() {
            let (nho, r) = (Tam::moi(RONG as i32, CAO as i32).unwrap(), RECT { left: 0, top: 0, right: RONG as i32, bottom: CAO as i32 });
            let mut k = Khung::moi(&v, CaiDat { nen: nen.into(), nhan: "#0078D4".into(), ..Default::default() }.bang(), (i == 1).then_some(Nut::Ghim(2)), None);
            v.len_anh(nho.dc, r, |_| ve(&mut k, BoCuc::MotThanh, 0, 0, 4, &hang)).unwrap();
            a.chep(5 + i as i32 * 450, 10, nho.dc, &r).unwrap();
        }
        std::fs::write(std::env::var("ANH").unwrap(), a.diem()).unwrap();
    }

    /// Chép thật rồi đọc lại, xong trả clipboard về chữ cũ: cargo test chep_that -- --ignored
    #[test]
    #[ignore = "đụng tới clipboard thật"]
    fn chep_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let h = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.unwrap();
        let cu = doc_clipboard();
        let mut t = Tam::moi(90, 50).unwrap();
        t.diem().chunks_exact_mut(4).enumerate().for_each(|(i, p)| p.copy_from_slice(&[i as u8, (i / 90) as u8, 77, 255]));
        let goc = t.diem().to_vec();
        anh_chup::chep_anh(h, &mut t).unwrap();
        doc();
        let m = CLIP.lock().unwrap()[0].clone();
        let Chua::Anh(png, 90, 50) = &m.chua else { panic!("phai la anh 90 x 50") };
        assert!(m.hinh.is_some());
        anh_chup::chep_nguyen(h, "a\r\nb\nổi").unwrap();
        doc();
        assert!(matches!(&CLIP.lock().unwrap()[0].chua, Chua::Chu(t) if t == "a\r\nb\nổi"), "chu giu nguyen tung ky tu");
        chep_png(h.0 as isize, png).unwrap();
        doc();
        let ds: Vec<u64> = CLIP.lock().unwrap().iter().map(|m| m.dau).collect();
        assert_eq!((ds.len(), ds[0]), (2, m.dau), "chep lai anh cu thi khong thanh muc moi");
        let Some(DocDuoc::Anh(mut lai)) = doc_clipboard() else { panic!() };
        assert!(lai.diem() == goc);
        match cu {
            Some(DocDuoc::Chu(t)) => anh_chup::chep_nguyen(h, &t).unwrap(),
            Some(DocDuoc::Anh(mut t)) => anh_chup::chep_anh(h, &mut t).unwrap(),
            None => {}
        }
    }
}
