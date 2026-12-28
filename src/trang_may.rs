//! Trang quản lý máy, thay Task Manager: mọi app đang chạy và app chạy cùng Windows.
//! Nằm trong tiến trình riêng để có thể mở bằng quyền admin mà app chính vẫn chạy quyền thường.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_NOVALIDATE, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::cai_dat::{BoCuc, CaiDat, Phan};
use crate::giu_file;
use crate::khoi_dong::{self, Muc};
use crate::lich_su;
use crate::may::{self, SO, toc_do};
use crate::quyen;
use crate::tien_trinh::{self as tt, Id, NHOM, Nhom, SoDo, dung_luong, phan_tram};
use crate::trang_lich_su::{KHOANG, Xem};
use crate::ve::{Can, Huong, Khung, Net, O, Ve, di, o, tim, trong};

const LOP: PCWSTR = w!("ThanhRieng.TrangMay");
const TIN_MOI: u32 = WM_APP + 1;
const TIN_MUC: u32 = WM_APP + 2;
/// Mở hộp chọn file hay thư mục (WPARAM 1), và tìm xong.
const TIN_CHON: u32 = WM_APP + 3;
const TIN_GIU: u32 = WM_APP + 4;
type Giu = (String, Result<Vec<u32>>);
static GIU: Mutex<Option<Giu>> = Mutex::new(None);
static MUC: Mutex<Vec<Muc>> = Mutex::new(Vec::new());

const RONG: f32 = 1080.0;
const CAO: f32 = 860.0;
const LE: f32 = 24.0;
const HANG: f32 = 44.0;
/// Danh sách bắt đầu từ đây, và chừa chân trang chừng này.
const DAU: f32 = 176.0;
const CHAN: f32 = 76.0;
const COT: f32 = 108.0;
const THANH_CUON: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    TienTrinh,
    KhoiDong,
    LichSu,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cot {
    Ten,
    Cpu,
    Ram,
    Gpu,
    Dia,
    Mang,
}
const COT_SO: [(Cot, &str); 5] = [(Cot::Cpu, "CPU"), (Cot::Ram, "RAM"), (Cot::Gpu, "GPU"), (Cot::Dia, "Ổ đĩa"), (Cot::Mang, "Mạng")];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Nut {
    Dong,
    ThuNho,
    Quyen,
    /// Task Manager thật, khi app này đang đứng thay nó.
    Goc,
    Tab(Tab),
    /// App nào đang giữ một file, một thư mục.
    GiuFile,
    GiuThuMuc,
    /// 24 giờ, 7 ngày, 30 ngày.
    Khoang(usize),
    XoaTim,
    Cot(Cot),
    /// Hàng thứ mấy trong danh sách đang hiện.
    Mo(usize),
    Hang(usize),
    Cuon,
    ThuMuc,
    Go,
    KetThuc,
    KetThucThat,
    Thoi,
}

/// Một hàng: cả app, hoặc một tiến trình của nó.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hang {
    nhom: usize,
    con: Option<usize>,
}

struct Trang {
    v: Ve,
    h: HWND,
    ti_le: f32,
    co: (f32, f32),
    c: CaiDat,
    admin: bool,
    thay: bool,
    tab: Tab,
    nhom: Vec<Nhom>,
    hang: Vec<Hang>,
    /// App đang mở ra xem từng tiến trình.
    mo: HashSet<String>,
    chon: Option<(String, Option<Id>)>,
    cot: (Cot, bool),
    tim: String,
    /// Trang đang ở trước nên gõ là vào ô tìm, và con trỏ gõ chữ đang ở nhịp sáng.
    go: bool,
    nhay: bool,
    cuon: f32,
    /// Đang kéo thanh cuộn: chỗ cầm, tính từ đầu thanh.
    keo: Option<f32>,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
    phim: Option<Nut>,
    /// Đang hỏi trước khi kết thúc: tên và đúng những tiến trình lúc hỏi.
    hoi: Option<(String, Vec<Id>)>,
    tin: Option<String>,
    muc: Option<Vec<Muc>>,
    xem: Xem,
    /// Chỉ hiện những app đang giữ file này: tên file, các pid.
    giu: Option<(String, Vec<u32>)>,
    doc: Option<Sender<()>>,
}

thread_local!(static TRANG: RefCell<Option<Trang>> = const { RefCell::new(None) });

fn trang<R>(f: impl FnOnce(&mut Trang) -> R) -> Option<R> {
    TRANG.with(|t| t.try_borrow_mut().ok()?.as_mut().map(f))
}

fn so_sanh(a: (&SoDo, &str), b: (&SoDo, &str), cot: Cot) -> Ordering {
    let ten = || a.1.to_lowercase().cmp(&b.1.to_lowercase());
    match cot {
        Cot::Ten => ten(),
        Cot::Cpu => a.0.cpu.total_cmp(&b.0.cpu),
        Cot::Ram => a.0.ram.cmp(&b.0.ram),
        Cot::Gpu => a.0.gpu.total_cmp(&b.0.gpu),
        Cot::Dia => a.0.dia.total_cmp(&b.0.dia),
        Cot::Mang => a.0.mang.total_cmp(&b.0.mang),
    }
}

/// Các hàng cần hiện, theo thứ tự.
fn xep(ds: &[Nhom], mo: &HashSet<String>, (cot, giam): (Cot, bool), tim: &str) -> Vec<Hang> {
    let chieu = |o: Ordering| if giam { o.reverse() } else { o };
    let tim = tim.trim().to_lowercase();
    let hop = |n: &Nhom| tim.is_empty() || n.ten.to_lowercase().contains(&tim) || n.file.to_lowercase().contains(&tim) || n.con.iter().any(|c| c.id.pid.to_string() == tim);
    let mut nhom: Vec<usize> = (0..ds.len()).filter(|i| hop(&ds[*i])).collect();
    // Bằng nhau thì theo RAM rồi tới tên, để các app không dùng gì khỏi đổi chỗ mỗi giây.
    nhom.sort_by(|a, b| {
        let (a, b) = (&ds[*a], &ds[*b]);
        chieu(so_sanh((&a.so, &a.ten), (&b.so, &b.ten), cot)).then_with(|| b.so.ram.cmp(&a.so.ram)).then_with(|| a.khoa.cmp(&b.khoa))
    });
    let mut ra = Vec::new();
    for i in nhom {
        ra.push(Hang { nhom: i, con: None });
        if ds[i].con.len() > 1 && mo.contains(&ds[i].khoa) {
            let mut con: Vec<usize> = (0..ds[i].con.len()).collect();
            con.sort_by(|a, b| {
                let (a, b) = (&ds[i].con[*a], &ds[i].con[*b]);
                chieu(so_sanh((&a.so, ""), (&b.so, ""), cot)).then_with(|| a.id.pid.cmp(&b.id.pid))
            });
            ra.extend(con.into_iter().map(|c| Hang { nhom: i, con: Some(c) }));
        }
    }
    ra
}

impl Trang {
    fn cao_ds(&self) -> f32 {
        self.co.1 - DAU - CHAN
    }

    fn so_hang(&self) -> usize {
        match self.tab {
            Tab::TienTrinh => self.hang.len(),
            Tab::KhoiDong => self.muc_hien().len(),
            Tab::LichSu => 0,
        }
    }

    fn cuon_toi(&mut self, y: f32) {
        self.cuon = y.clamp(0.0, (self.so_hang() as f32 * HANG - self.cao_ds()).max(0.0));
    }

    /// Khung của thanh cuộn, và phần kéo được.
    fn thanh_cuon(&self) -> Option<(O, f32, f32)> {
        let (tong, cao) = (self.so_hang() as f32 * HANG, self.cao_ds());
        (tong > cao).then(|| {
            let nam = (cao * cao / tong).max(44.0);
            (o(self.co.0 - LE - THANH_CUON, DAU, THANH_CUON, cao), nam, self.cuon / (tong - cao) * (cao - nam))
        })
    }

    fn muc_hien(&self) -> Vec<usize> {
        let tim = self.tim.trim().to_lowercase();
        let ds = self.muc.as_deref().unwrap_or_default();
        (0..ds.len()).filter(|i| tim.is_empty() || ds[*i].ten.to_lowercase().contains(&tim) || ds[*i].nguon.to_lowercase().contains(&tim)).collect()
    }

    fn xep_lai(&mut self) {
        self.hang = xep(&self.nhom, &self.mo, self.cot, &self.tim);
        if let Some((_, pid)) = &self.giu {
            let (nhom, co) = (&self.nhom, |c: &tt::TienTrinh| pid.contains(&c.id.pid));
            self.hang.retain(|h| h.con.map_or_else(|| nhom[h.nhom].con.iter().any(co), |c| co(&nhom[h.nhom].con[c])));
        }
        // App đang chọn đã khuất khỏi danh sách thì bỏ chọn, kẻo bấm Kết thúc nhầm thứ không thấy.
        if !self.hang.iter().any(|h| self.la_chon(*h)) {
            self.chon = None;
        }
        self.cuon_toi(self.cuon);
    }

    /// Tên, các tiến trình, và có được tắt hay không của hàng đang chọn.
    fn dang_chon(&self) -> Option<(String, Vec<Id>, bool)> {
        let (khoa, id) = self.chon.as_ref()?;
        let n = self.nhom.iter().find(|n| n.khoa == *khoa)?;
        match id {
            // Đang xem ai giữ file thì chỉ tắt đúng những tiến trình giữ nó, không tắt cả app.
            None => Some((n.ten.clone(), n.id().into_iter().filter(|i| self.giu.as_ref().is_none_or(|g| g.1.contains(&i.pid))).collect(), !n.giu())),
            Some(id) => n.con.iter().any(|c| c.id == *id).then(|| (format!("{} (PID {})", n.ten, id.pid), vec![*id], !n.giu())),
        }
    }

    fn nhom_chon(&self) -> Option<&Nhom> {
        let (khoa, _) = self.chon.as_ref()?;
        self.nhom.iter().find(|n| n.khoa == *khoa)
    }

    fn la_chon(&self, h: Hang) -> bool {
        let n = &self.nhom[h.nhom];
        self.chon.as_ref().is_some_and(|(k, id)| *k == n.khoa && *id == h.con.map(|c| n.con[c].id))
    }

    fn ve(&mut self) {
        if unsafe { IsIconic(self.h) }.as_bool() {
            return;
        }
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.h, &mut r) };
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(self.h, r, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), self.re, self.phim);
            self.noi_dung(&mut k);
            nut = k.nut;
        });
        self.nut = nut;
        if xong.is_err()
            && let Ok(v) = Ve::mo()
        {
            self.v = v; // bộ vẽ hỏng (đổi card, đổi màn hình) thì tạo lại, lần vẽ sau sẽ hiện
        }
    }

    fn noi_dung(&self, k: &mut Khung<Nut>) {
        let (m, (rong, cao)) = (k.m, self.co);
        let (goc, bo) = if self.c.bo_cuc == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 22.0) };
        k.v.dac(o(0.0, 0.0, rong, cao), goc, m.nen);
        k.v.vien(o(0.0, 0.0, rong, cao), goc, 1.0, m.vien);
        k.v.chu("Quản lý máy", o(LE, 16.0, 300.0, 44.0), 22.0, Net::Dam, Can::Trai, m.chu);
        for (n, ma, x) in [(Nut::ThuNho, '\u{E921}', rong - 108.0), (Nut::Dong, '\u{E8BB}', rong - 60.0)] {
            let r = o(x, 16.0, 44.0, 44.0);
            k.bam(n, r, bo);
            k.v.hinh(ma, r, 14.0, m.chu);
        }
        let quyen = o(rong - 290.0, 16.0, 172.0, 44.0);
        if self.admin && self.thay {
            k.nut_chu(Nut::Goc, quyen, bo, "Task Manager gốc", false);
        } else if self.admin {
            k.v.chu("Đang chạy quyền admin", quyen, 14.0, Net::Thuong, Can::Phai, m.phu);
        } else {
            k.nut_chu(Nut::Quyen, quyen, bo, "Chạy với quyền admin", false);
        }

        let mut x = LE;
        for (t, ten) in [(Tab::TienTrinh, "Đang chạy"), (Tab::KhoiDong, "Khởi động cùng Windows"), (Tab::LichSu, "Lịch sử")] {
            let day = k.v.rong(ten, 14.0, Net::Dam) + 32.0;
            let r = o(x, 72.0, day, 44.0);
            k.bam(Nut::Tab(t), r, bo);
            let dang = self.tab == t;
            k.v.chu(ten, r, 14.0, if dang { Net::Dam } else { Net::Thuong }, Can::Giua, if dang { m.chu } else { m.phu });
            if dang {
                k.v.dac(o(x + 16.0, 111.0, day - 32.0, 3.0), 1.5, m.nhan);
            }
            x += day + 4.0;
        }
        if self.tab == Tab::LichSu {
            let mut x = rong - LE;
            for (i, (ten, ..)) in KHOANG.iter().enumerate().rev() {
                x -= 92.0;
                k.nut_chu(Nut::Khoang(i), o(x, 72.0, 84.0, 44.0), bo, ten, self.xem.khoang == i);
            }
            self.xem.ve(k, self.vung_xem());
            return self.ve_chan(k, bo);
        }
        let r = o(rong - LE - 300.0, 72.0, 300.0, 44.0);
        k.v.dac(r, bo, m.nen2);
        k.v.hinh('\u{E721}', o(r.left, r.top, 44.0, 44.0), 14.0, m.phu);
        let chu = o(r.left + 44.0, r.top, 212.0, 44.0);
        let giu = self.giu.as_ref().map(|g| format!("Đang giữ {}", g.0));
        let go = self.go && k.phim.is_none();
        if go && self.nhay && giu.is_none() {
            k.con_tro(&self.tim, chu, 14.0);
        }
        if self.tim.is_empty() && giu.is_none() {
            k.v.vien(r, bo, 1.5, if go { m.nhan } else { m.vien });
            k.v.chu("Gõ để tìm", o(chu.left + 5.0, chu.top, 200.0, 44.0), 14.0, Net::Thuong, Can::Trai, m.phu);
        } else {
            k.v.vien(r, bo, 1.5, m.nhan);
            k.v.chu_gon(giu.as_ref().unwrap_or(&self.tim), chu, 14.0, Net::Thuong, false, m.chu);
            let x = o(r.right - 44.0, r.top, 44.0, 44.0);
            k.bam(Nut::XoaTim, x, bo);
            k.v.hinh('\u{E711}', x, 12.0, m.chu);
        }

        match self.tab {
            Tab::TienTrinh => self.ve_tien_trinh(k, bo),
            Tab::KhoiDong => self.ve_khoi_dong(k),
            Tab::LichSu => {}
        }
        if let Some((r, nam, y)) = self.thanh_cuon() {
            let cam = o(r.left + 5.0, r.top + y, 6.0, nam);
            k.v.dac(cam, 3.0, if self.keo.is_some() || self.re == Some(Nut::Cuon) { m.phu } else { m.vien });
            k.nut.push((r, Nut::Cuon));
        }
        self.ve_chan(k, bo);
    }

    fn vung_xem(&self) -> O {
        o(LE, 136.0, self.co.0 - 2.0 * LE, self.co.1 - CHAN - 136.0)
    }

    /// Nơi các cột số bắt đầu.
    fn dau_cot(&self) -> f32 {
        self.co.0 - LE - THANH_CUON - COT * COT_SO.len() as f32
    }

    fn ve_tien_trinh(&self, k: &mut Khung<Nut>, bo: f32) {
        let m = k.m;
        let mut tong = SoDo::default();
        self.nhom.iter().for_each(|n| tong += n.so);
        let may = *SO.lock().unwrap();
        let so = |c: Cot| match c {
            Cot::Ten => format!("{} app, {} tiến trình", self.nhom.len(), self.nhom.iter().map(|n| n.con.len()).sum::<usize>()),
            Cot::Cpu => may.map_or("--".into(), |s| format!("{}%", s.cpu)),
            Cot::Ram => may.map_or("--".into(), |s| format!("{}%", s.ram)),
            Cot::Gpu => may.and_then(|s| s.gpu).map_or("--".into(), |g| format!("{}%", g.dung)),
            Cot::Dia => toc_do(tong.dia),
            Cot::Mang => toc_do(tong.mang),
        };
        let dau = self.dau_cot();
        let cot = std::iter::once((Cot::Ten, "Tên", o(LE, 126.0, dau - LE, 46.0))).chain(COT_SO.iter().enumerate().map(|(i, (c, t))| (*c, *t, o(dau + i as f32 * COT, 126.0, COT, 46.0))));
        for (c, ten, r) in cot {
            k.bam(Nut::Cot(c), r, bo.min(8.0));
            let (can, trai) = if c == Cot::Ten { (Can::Trai, r.left + 48.0) } else { (Can::Phai, r.left + 4.0) };
            let chu = |y: f32| o(trai, r.top + y, r.right - 10.0 - trai, 18.0);
            k.v.chu(&so(c), chu(5.0), 14.0, Net::Dam, can, m.chu);
            let ten = if self.cot.0 == c { format!("{ten} {}", if self.cot.1 { '▾' } else { '▴' }) } else { ten.into() };
            k.v.chu(&ten, chu(24.0), 12.0, if self.cot.0 == c { Net::Dam } else { Net::Thuong }, can, if self.cot.0 == c { m.nhan } else { m.phu });
        }
        let khung = o(LE, DAU, self.co.0 - 2.0 * LE - THANH_CUON, self.cao_ds());
        k.v.dac(o(LE, DAU - 2.0, khung.right - LE, 1.0), 0.0, m.vien);
        if self.hang.is_empty() {
            k.v.chu(if self.nhom.is_empty() { "Đang tải…" } else { "Không tìm thấy app nào" }, o(LE, DAU, khung.right - LE, 120.0), 14.0, Net::Thuong, Can::Giua, m.phu);
        }
        let mut nut = Vec::new();
        let v = k.v;
        v.trong_khung(khung, || {
            let dau_tien = (self.cuon / HANG) as usize;
            for (i, h) in self.hang.iter().enumerate().skip(dau_tien).take((self.cao_ds() / HANG) as usize + 2) {
                let y = DAU + i as f32 * HANG - self.cuon;
                let r = o(LE, y, khung.right - LE, HANG);
                let n = &self.nhom[h.nhom];
                if self.la_chon(*h) {
                    v.dac(r, 6.0, m.nen2);
                    v.vien(r, 6.0, 1.5, m.nhan);
                } else if [Some(Nut::Hang(i)), Some(Nut::Mo(i))].contains(&self.re) {
                    v.dac(r, 6.0, m.nen2);
                }
                let s = match h.con {
                    Some(c) => {
                        v.chu(&format!("PID {}", n.con[c].id.pid), o(LE + 84.0, y, dau - LE - 92.0, HANG), 14.0, Net::Thuong, Can::Trai, m.phu);
                        &n.con[c].so
                    }
                    None => {
                        if n.con.len() > 1 {
                            let mo = o(LE, y, HANG, HANG);
                            if self.re == Some(Nut::Mo(i)) {
                                v.vien(o(LE + 8.0, y + 8.0, 28.0, 28.0), 6.0, 1.0, m.phu);
                            }
                            v.hinh(if self.mo.contains(&n.khoa) { '\u{E70D}' } else { '\u{E76C}' }, mo, 10.0, m.chu);
                            nut.push((mo, Nut::Mo(i)));
                        }
                        let anh = o(LE + 48.0, y + 10.0, 24.0, 24.0);
                        match n.duong.as_ref().and_then(|d| tt::hinh(d, (24.0 * self.ti_le).round() as i32)) {
                            Some(a) => v.anh(&a, anh),
                            None => v.hinh('\u{ECAA}', anh, 18.0, m.phu),
                        }
                        let ten = if n.con.len() > 1 { format!("{} ({})", n.ten, n.con.len()) } else { n.ten.clone() };
                        v.chu_gon(&ten, o(LE + 84.0, y, dau - LE - 92.0, HANG), 14.0, Net::Thuong, false, m.chu);
                        &n.so
                    }
                };
                let ram = may::ram_tong() as f32;
                let o_so = [(phan_tram(s.cpu), s.cpu / 50.0), (dung_luong(s.ram), s.ram as f32 / ram * 4.0), (phan_tram(s.gpu), s.gpu / 50.0), (toc_do(s.dia), s.dia as f32 / 5e7), (toc_do(s.mang), s.mang as f32 / 5e6)];
                for (j, (chu, phan)) in o_so.iter().enumerate() {
                    let c = o(dau + j as f32 * COT, y, COT, HANG);
                    if *phan > 0.02 {
                        // Càng ngốn thì ô càng đậm.
                        v.dac(o(c.left + 2.0, y + 6.0, COT - 4.0, HANG - 12.0), 5.0, m.nen2.pha(m.nhan, 0.35 * phan.min(1.0)));
                    }
                    let khong = chu.starts_with("0%") || chu.starts_with("0 KB");
                    v.chu(chu, o(c.left, y, COT - 10.0, HANG), 14.0, Net::Thuong, Can::Phai, if khong { m.phu } else { m.chu });
                }
                nut.push((r, Nut::Hang(i)));
            }
        });
        // Hàng nằm nửa trong nửa ngoài thì chỉ phần nhìn thấy mới bấm được.
        k.nut.extend(nut.into_iter().filter_map(|(r, n)| {
            let r = O { top: r.top.max(khung.top), bottom: r.bottom.min(khung.bottom), ..r };
            (r.bottom - r.top > 4.0).then_some((r, n))
        }));
    }

    fn ve_khoi_dong(&self, k: &mut Khung<Nut>) {
        let m = k.m;
        let khung = o(LE, DAU, self.co.0 - 2.0 * LE - THANH_CUON, self.cao_ds());
        k.v.dac(o(LE, DAU - 2.0, khung.right - LE, 1.0), 0.0, m.vien);
        for (t, x) in [("App", LE + 48.0), ("Nguồn", LE + 330.0)] {
            k.v.chu(t, o(x, 140.0, 270.0, 24.0), 12.0, Net::Thuong, Can::Trai, m.phu);
        }
        k.v.chu("Tự chạy", o(khung.right - 130.0, 140.0, 118.0, 24.0), 12.0, Net::Thuong, Can::Phai, m.phu);
        let ds = self.muc.as_deref().unwrap_or_default();
        let hien = self.muc_hien();
        if hien.is_empty() {
            k.v.chu(if self.muc.is_none() { "Đang tải…" } else { "Không có mục nào" }, o(LE, DAU, khung.right - LE, 120.0), 14.0, Net::Thuong, Can::Giua, m.phu);
        }
        let v = k.v;
        let mut nut = Vec::new();
        v.trong_khung(khung, || {
            for (i, j) in hien.iter().enumerate() {
                let (y, d) = (DAU + i as f32 * HANG - self.cuon, &ds[*j]);
                if y + HANG < DAU || y > khung.bottom {
                    continue;
                }
                let r = o(LE, y, khung.right - LE, HANG);
                if self.re == Some(Nut::Hang(i)) {
                    v.dac(r, 6.0, m.nen2);
                }
                if self.phim == Some(Nut::Hang(i)) {
                    v.vien(r, 6.0, 2.0, m.chu);
                }
                let anh = o(LE + 10.0, y + 10.0, 24.0, 24.0);
                match d.hinh.as_ref().and_then(|h| tt::hinh(h, (24.0 * self.ti_le).round() as i32)) {
                    Some(a) => v.anh(&a, anh),
                    None => v.hinh('\u{ECAA}', anh, 18.0, m.phu),
                }
                v.chu_gon(&d.ten, o(LE + 48.0, y, 270.0, HANG), 14.0, Net::Thuong, false, m.chu);
                let nguon = if d.ca_may { format!("Mọi tài khoản: {}", d.nguon) } else { d.nguon.clone() };
                v.chu_gon(&nguon, o(LE + 330.0, y, khung.right - LE - 330.0 - 140.0, HANG), 14.0, Net::Thuong, false, m.phu);
                v.chu(if d.bat { "Bật" } else { "Tắt" }, o(khung.right - 130.0, y, 66.0, HANG), 14.0, Net::Thuong, Can::Phai, if d.bat { m.chu } else { m.phu });
                v.gat(o(khung.right - 54.0, y + 12.0, 42.0, 20.0), d.bat, &m);
                nut.push((r, Nut::Hang(i)));
            }
        });
        k.nut.extend(nut.into_iter().filter_map(|(r, n)| {
            let r = O { top: r.top.max(khung.top), bottom: r.bottom.min(khung.bottom), ..r };
            (r.bottom - r.top > 4.0).then_some((r, n))
        }));
    }

    fn ve_chan(&self, k: &mut Khung<Nut>, bo: f32) {
        let (m, (rong, cao)) = (k.m, self.co);
        let y = cao - 60.0;
        k.v.dac(o(LE, cao - CHAN + 1.0, rong - 2.0 * LE, 1.0), 0.0, m.vien);
        let chu = |r: f32| o(LE, y, r, 44.0);
        if let Some((ten, ds)) = &self.hoi {
            let cau = if ds.len() > 1 { format!("Kết thúc {ten} ({} tiến trình)? Dữ liệu chưa lưu sẽ mất.", ds.len()) } else { format!("Kết thúc {ten}? Dữ liệu chưa lưu sẽ mất.") };
            k.v.chu_gon(&cau, chu(rong - 2.0 * LE - 280.0), 14.0, Net::Dam, false, m.chu);
            // Nút Huỷ nằm trùm chỗ nút Kết thúc vừa bấm, nên bấm đúp không thành tắt luôn.
            k.nut_chu(Nut::KetThucThat, o(rong - LE - 262.0, y, 130.0, 44.0), bo, "Kết thúc", true);
            k.nut_chu(Nut::Thoi, o(rong - LE - 124.0, y, 124.0, 44.0), bo, "Huỷ", false);
            return;
        }
        if self.tab == Tab::KhoiDong {
            let cau = self.tin.as_deref().unwrap_or("Tắt ở đây chỉ để app không tự chạy khi mở máy, không gỡ app.");
            return k.v.chu_gon(cau, chu(rong - 2.0 * LE), 14.0, Net::Thuong, false, if self.tin.is_some() { m.nhan } else { m.phu });
        }
        if self.tab == Tab::LichSu {
            let cau = if self.c.hien(Phan::LichSu) { "Lưu mỗi phút, giữ 30 ngày, chỉ trên máy này. Rê chuột vào biểu đồ để xem chi tiết." } else { "Lịch sử đang tắt. Bật lại trong Cài đặt, trang Windows." };
            return k.v.chu_gon(cau, chu(rong - 2.0 * LE), 14.0, Net::Thuong, false, m.phu);
        }
        let mut phai = rong - LE;
        let c = self.dang_chon().zip(self.nhom_chon());
        if let Some(((_, _, tat_duoc), n)) = &c {
            for (nut, ten, co) in [(Nut::KetThuc, "Kết thúc", *tat_duoc), (Nut::Go, "Gỡ cài đặt", go_duoc(n)), (Nut::ThuMuc, "Mở thư mục", n.duong.is_some())] {
                if co {
                    k.nut_chu(nut, o(phai - 124.0, y, 124.0, 44.0), bo, ten, false);
                    phai -= 132.0;
                }
            }
        }
        if c.is_none() {
            for (nut, ten, day) in [(Nut::GiuThuMuc, "Tìm app giữ thư mục", 176.0), (Nut::GiuFile, "Tìm app giữ file", 146.0)] {
                k.nut_chu(nut, o(phai - day, y, day, 44.0), bo, ten, false);
                phai -= day + 8.0;
            }
        }
        let rong_chu = phai - LE - 8.0;
        match (&self.tin, c) {
            (Some(t), _) => k.v.chu_gon(t, chu(rong_chu), 14.0, Net::Thuong, rong_chu < 700.0, m.nhan),
            (_, Some(((ten, ..), n))) => {
                let dong = |lech: f32| o(LE, y + lech, rong_chu, 20.0);
                let ten = if n.giu() { format!("{ten}: Windows cần để chạy, không nên tắt") } else { ten };
                k.v.chu_gon(&ten, dong(2.0), 14.0, Net::Dam, false, m.chu);
                let noi = n.duong.clone().unwrap_or_else(|| if self.admin { "Không có file chạy riêng".into() } else { "Cần quyền admin để xem thư mục".into() });
                let me = tt::ai_mo(&self.nhom, n).map_or(String::new(), |m| format!("Do {} mở. ", m.ten));
                k.v.chu_gon(&format!("{me}{noi}"), dong(23.0), 12.0, Net::Thuong, false, m.phu);
            }
            _ => k.v.chu("Bấm vào app để xem nó nằm ở đâu và do app nào mở.", chu(rong_chu), 14.0, Net::Thuong, Can::Trai, m.phu),
        }
    }

    fn chon_hang(&mut self, i: usize) {
        if let Some(h) = self.hang.get(i) {
            let n = &self.nhom[h.nhom];
            self.chon = Some((n.khoa.clone(), h.con.map(|c| n.con[c].id)));
            (self.hoi, self.tin) = (None, None);
            // Kéo hàng vào chỗ nhìn thấy.
            let y = i as f32 * HANG;
            self.cuon_toi(self.cuon.clamp(y + HANG - self.cao_ds(), y));
        }
    }

    fn doi_mo(&mut self, i: usize, mo: Option<bool>) {
        let Some(khoa) = self.hang.get(i).map(|h| self.nhom[h.nhom].khoa.clone()) else { return };
        if mo.unwrap_or(!self.mo.contains(&khoa)) {
            self.mo.insert(khoa);
        } else {
            self.mo.remove(&khoa);
        }
        self.xep_lai();
    }

    fn bam(&mut self, n: Nut) {
        match n {
            Nut::Dong => return unsafe { PostQuitMessage(0) },
            Nut::ThuNho => {
                let _ = unsafe { ShowWindow(self.h, SW_MINIMIZE) };
                return;
            }
            Nut::Quyen => match quyen::xin("trang-thay", false) {
                Ok(()) => return unsafe { PostQuitMessage(0) },
                Err(e) => self.tin = Some(e),
            },
            Nut::Goc => self.tin = quyen::task_manager_goc().err().map(|e| format!("Không mở được Task Manager: {}", e.message())),
            Nut::Tab(t) => {
                (self.tab, self.cuon, self.hoi, self.tin, self.tim, self.giu, self.chon) = (t, 0.0, None, None, String::new(), None, None);
                if t == Tab::LichSu {
                    self.doc_lich_su();
                }
                if t == Tab::KhoiDong && self.muc.is_none() {
                    let h = self.h.0 as isize;
                    std::thread::spawn(move || {
                        let ds = khoi_dong::doc();
                        *MUC.lock().unwrap() = ds;
                        gui(h, TIN_MUC);
                    });
                }
                self.xep_lai();
            }
            Nut::Khoang(i) => {
                self.xem.khoang = i;
                self.doc_lich_su();
            }
            Nut::GiuFile | Nut::GiuThuMuc => {
                // Hộp chọn chạy vòng tin riêng, nên phải mở ở ngoài lúc đang mượn trang.
                let _ = unsafe { PostMessageW(Some(self.h), TIN_CHON, WPARAM((n == Nut::GiuThuMuc) as usize), LPARAM(0)) };
            }
            Nut::XoaTim => self.go_tim(String::new()),
            Nut::Cot(c) => {
                self.cot = (c, if self.cot.0 == c { !self.cot.1 } else { c != Cot::Ten });
                self.cuon = 0.0;
                self.xep_lai();
            }
            Nut::Mo(i) => self.doi_mo(i, None),
            Nut::Hang(i) if self.tab == Tab::TienTrinh => self.chon_hang(i),
            Nut::Hang(i) => {
                let Some(m) = self.muc_hien().get(i).copied().and_then(|j| self.muc.as_mut()?.get_mut(j)) else { return };
                self.tin = match khoi_dong::dat(m, !m.bat) {
                    Ok(()) => {
                        m.bat = !m.bat;
                        None
                    }
                    Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Some(format!("{} áp dụng cho mọi tài khoản. Bấm Chạy với quyền admin rồi thử lại.", m.ten)),
                    Err(e) => Some(format!("Không đổi được {}: {}", m.ten, e.message())),
                };
            }
            Nut::Cuon => {}
            Nut::ThuMuc => {
                if let Some(d) = self.nhom_chon().and_then(|n| n.duong.clone()) {
                    explorer(&format!("/select,\"{d}\""));
                }
            }
            Nut::Go => {
                if let Some(n) = self.nhom_chon().filter(|n| go_duoc(n)) {
                    let ten = n.ten.clone();
                    explorer("ms-settings:appsfeatures");
                    self.tin = Some(format!("Tìm {ten} trong danh sách vừa mở rồi bấm Uninstall. Nếu không có thì kết thúc app rồi xoá thư mục của nó."));
                }
            }
            Nut::KetThuc => {
                if let Some((ten, ds, true)) = self.dang_chon() {
                    self.hoi = Some((ten, ds));
                    self.phim = self.phim.map(|_| Nut::Thoi);
                }
            }
            Nut::Thoi => self.hoi = None,
            Nut::KetThucThat => {
                if let Some((ten, ds)) = self.hoi.take() {
                    self.tin = match tt::ket_thuc(&ds) {
                        0 => Some(format!("Đã kết thúc {ten}.")),
                        n if self.admin => Some(format!("Windows không cho tắt {n} tiến trình của {ten}.")),
                        n => Some(format!("Còn {n} tiến trình của {ten} chưa tắt. Bấm Chạy với quyền admin rồi thử lại.")),
                    };
                    self.phim = None;
                }
            }
        }
        self.ve();
    }

    fn go_tim(&mut self, t: String) {
        (self.tim, self.nhay, self.cuon, self.giu) = (t, true, 0.0, None);
        self.xep_lai();
    }

    /// Nhờ app chính ghi nốt phần còn trong RAM rồi mới đọc.
    fn doc_lich_su(&mut self) {
        let app = unsafe { FindWindowW(w!("ThanhRieng.Thanh"), None) }.ok();
        if let Some(h) = app {
            unsafe { SendMessageTimeoutW(h, lich_su::TIN_GHI, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None) };
        }
        let exe = app.and_then(|h| tt::exe_cua(tt::pid_cua(h))).map_or_else(|| std::env::current_exe().unwrap_or_default(), PathBuf::from);
        self.xem.doc(&exe.with_file_name(lich_su::FILE));
    }

    fn tim_xong(&mut self, (ten, kq): Giu) {
        let nhac = if self.admin { "" } else { " Nếu vẫn kẹt, bấm Chạy với quyền admin rồi tìm lại." };
        match kq {
            Ok(pid) if pid.is_empty() => self.tin = Some(format!("Không app nào đang giữ {ten}.{nhac}")),
            Ok(pid) => {
                (self.tab, self.tim, self.cuon, self.chon) = (Tab::TienTrinh, String::new(), 0.0, None);
                self.tin = Some(format!("App đang giữ {ten}. Chọn app rồi bấm Kết thúc để gỡ kẹt."));
                self.giu = Some((ten, pid));
                self.xep_lai();
            }
            Err(e) => self.tin = Some(format!("Không kiểm tra được {ten}: {}", e.message())),
        }
    }

    /// Lên xuống trong danh sách bằng phím.
    fn di_hang(&mut self, buoc: isize) {
        let n = self.so_hang();
        if n == 0 {
            return;
        }
        let toi = |i: Option<usize>| i.map_or(0, |i| (i as isize + buoc).clamp(0, n as isize - 1) as usize);
        if self.tab == Tab::TienTrinh {
            let i = toi(self.hang.iter().position(|h| self.la_chon(*h)));
            self.chon_hang(i);
        } else if self.tab == Tab::KhoiDong {
            let i = toi(if let Some(Nut::Hang(i)) = self.phim { Some(i) } else { None });
            self.phim = Some(Nut::Hang(i));
            let y = i as f32 * HANG;
            self.cuon_toi(self.cuon.clamp(y + HANG - self.cao_ds(), y));
        }
    }

    fn go_phim(&mut self, v: VIRTUAL_KEY) {
        let lui = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let trang = (self.cao_ds() / HANG) as isize - 1;
        match v {
            VK_ESCAPE if self.hoi.is_some() => return self.bam(Nut::Thoi),
            VK_ESCAPE if !self.tim.is_empty() || self.giu.is_some() => self.go_tim(String::new()),
            VK_ESCAPE if self.chon.is_some() => self.chon = None,
            VK_ESCAPE => return self.bam(Nut::Dong),
            VK_RETURN => {
                if let Some(n) = self.phim {
                    return self.bam(n);
                }
            }
            VK_TAB => {
                // Các hàng đi bằng mũi tên, Tab chỉ đi qua các nút.
                let nut: Vec<_> = self.nut.iter().copied().filter(|n| !matches!(n.1, Nut::Hang(_) | Nut::Mo(_) | Nut::Cuon)).collect();
                self.phim = di(&nut, self.phim, if lui { Huong::Truoc } else { Huong::Sau });
            }
            VK_DELETE if self.tab == Tab::TienTrinh => return self.bam(Nut::KetThuc),
            VK_UP => self.di_hang(-1),
            VK_DOWN => self.di_hang(1),
            VK_PRIOR => self.di_hang(-trang),
            VK_NEXT => self.di_hang(trang),
            VK_HOME => self.di_hang(isize::MIN / 2),
            VK_END => self.di_hang(isize::MAX / 2),
            VK_LEFT | VK_RIGHT if self.tab == Tab::TienTrinh => {
                if let Some(i) = self.hang.iter().position(|h| self.la_chon(*h) && h.con.is_none()) {
                    self.doi_mo(i, Some(v == VK_RIGHT));
                }
            }
            _ => return,
        }
        self.ve();
    }

    fn keo_toi(&mut self, y: f32) {
        if let (Some(cam), Some((r, nam, _))) = (self.keo, self.thanh_cuon()) {
            let (tong, cao) = (self.so_hang() as f32 * HANG, self.cao_ds());
            self.cuon_toi((y - r.top - cam) / (cao - nam) * (tong - cao));
            self.ve();
        }
    }

    /// Thu nhỏ thì ngừng đọc, mở ra thì đọc tiếp.
    fn doc_hay_nghi(&mut self, doc: bool) {
        if doc != self.doc.is_some() {
            let h = self.h.0 as isize;
            self.doc = doc.then(|| tt::theo_doi(move || gui(h, TIN_MOI)));
        }
    }
}

/// Hộp chọn của Windows. Bấm Cancel thì không có gì.
fn chon_duong(h: HWND, thu_muc: bool) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        // Không có NOVALIDATE thì hộp này từ chối đúng những file đang bị giữ.
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_NOVALIDATE | if thu_muc { FOS_PICKFOLDERS } else { Default::default() }).ok()?;
        d.SetTitle(if thu_muc { w!("Chọn thư mục đang bị kẹt") } else { w!("Chọn file đang bị kẹt") }).ok()?;
        d.Show(Some(h)).ok()?;
        let t = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let p = t.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(t.0 as *const _));
        p
    }
}

/// Đồ có sẵn của Windows thì không có gì để gỡ.
fn go_duoc(n: &Nhom) -> bool {
    n.duong.as_ref().is_some_and(|d| !d.to_lowercase().starts_with(r"c:\windows\"))
}

/// Nhờ File Explorer đang chạy mở giúp, nên thứ được mở không dính quyền admin của trang này.
fn explorer(doi: &str) {
    let _ = std::process::Command::new(r"C:\Windows\explorer.exe").raw_arg(doi).spawn();
}

fn gui(h: isize, tin: u32) {
    let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), tin, WPARAM(0), LPARAM(0)) };
}

/// Cùng màu và bố cục với app đang chạy.
fn cai_dat_app() -> CaiDat {
    let exe = unsafe { FindWindowW(w!("ThanhRieng.Thanh"), None) }.ok().and_then(|h| tt::exe_cua(tt::pid_cua(h)));
    exe.map_or_else(CaiDat::doc, |e| CaiDat::doc_canh(Path::new(&e)))
}

extern "system" fn tin_trang(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let diem = |t: &Trang| (lp.0 as i16 as f32 / t.ti_le, (lp.0 >> 16) as i16 as f32 / t.ti_le);
    match tin {
        TIN_MOI => {
            trang(|t| {
                t.nhom = NHOM.lock().unwrap().clone();
                t.xep_lai();
                t.ve();
            });
        }
        TIN_MUC => {
            trang(|t| {
                t.muc = Some(std::mem::take(&mut *MUC.lock().unwrap()));
                t.ve();
            });
        }
        TIN_CHON => {
            if let Some(p) = chon_duong(h, wp.0 == 1) {
                let ten = p.file_name().map_or_else(|| p.display().to_string(), |t| t.to_string_lossy().into_owned());
                trang(|t| {
                    t.tin = Some(format!("Đang tìm app giữ {ten}…"));
                    t.ve();
                });
                let h = h.0 as isize;
                std::thread::spawn(move || {
                    *GIU.lock().unwrap() = Some((ten, giu_file::ai_giu(&p)));
                    gui(h, TIN_GIU);
                });
            }
        }
        TIN_GIU => {
            trang(|t| {
                if let Some(g) = GIU.lock().unwrap().take() {
                    t.tim_xong(g);
                    t.ve();
                }
            });
        }
        WM_NCHITTEST => {
            let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let _ = unsafe { ScreenToClient(h, &mut p) };
            let nam = trang(|t| {
                let (x, y) = (p.x as f32 / t.ti_le, p.y as f32 / t.ti_le);
                y < 68.0 && tim(&t.nut, x, y).is_none()
            });
            return LRESULT(if nam == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_MOUSEMOVE => {
            let mut e = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = unsafe { TrackMouseEvent(&mut e) };
            trang(|t| {
                let (x, y) = diem(t);
                if t.keo.is_some() {
                    return t.keo_toi(y);
                }
                let n = tim(&t.nut, x, y);
                let cot = if t.tab == Tab::LichSu { t.xem.cot_o(t.vung_xem(), x, y) } else { None };
                if (t.re, t.xem.re) != (n, cot) {
                    (t.re, t.xem.re) = (n, cot);
                    t.ve();
                }
            });
        }
        WM_MOUSELEAVE => {
            trang(|t| {
                (t.re, t.xem.re) = (None, None);
                t.ve();
            });
        }
        WM_LBUTTONDOWN => {
            trang(|t| {
                let (x, y) = diem(t);
                if let Some((r, nam, dau)) = t.thanh_cuon().filter(|c| trong(&c.0, x, y)) {
                    let trong_cam = y - r.top - dau;
                    t.keo = Some(if (0.0..nam).contains(&trong_cam) { trong_cam } else { nam / 2.0 });
                    unsafe { SetCapture(h) };
                    t.keo_toi(y);
                }
            });
        }
        WM_LBUTTONUP => {
            trang(|t| {
                if t.keo.take().is_some() {
                    let _ = unsafe { ReleaseCapture() };
                    return t.ve();
                }
                t.phim = None;
                let (x, y) = diem(t);
                match tim(&t.nut, x, y) {
                    Some(n) => t.bam(n),
                    // Bấm ra chỗ trống là bỏ chọn.
                    None => {
                        (t.chon, t.nhay) = (None, true);
                        t.ve();
                    }
                }
            });
        }
        WM_CAPTURECHANGED => _ = trang(|t| t.keo = None),
        WM_LBUTTONDBLCLK => {
            trang(|t| {
                let (x, y) = diem(t);
                if let (Some(Nut::Hang(i)), Tab::TienTrinh) = (tim(&t.nut, x, y), t.tab) {
                    t.doi_mo(i, None);
                    t.ve();
                }
            });
        }
        WM_MOUSEWHEEL => {
            trang(|t| {
                t.cuon_toi(t.cuon - (wp.0 >> 16) as i16 as f32 / 120.0 * HANG * 3.0);
                t.ve();
            });
        }
        WM_KEYDOWN => _ = trang(|t| t.go_phim(VIRTUAL_KEY(wp.0 as u16))),
        WM_CHAR => {
            trang(|t| {
                if t.tab == Tab::LichSu {
                    return;
                }
                let mut s = t.tim.clone();
                match char::from_u32(wp.0 as u32) {
                    Some('\u{8}') => _ = s.pop(),
                    Some(c) if !c.is_control() && s.chars().count() < 40 => s.push(c),
                    _ => return,
                }
                t.go_tim(s);
                t.ve();
            });
        }
        WM_SIZE => {
            trang(|t| {
                t.doc_hay_nghi(wp.0 as u32 != SIZE_MINIMIZED);
                t.ve();
            });
        }
        WM_ACTIVATE => {
            let go = wp.0 as u32 & 0xFFFF != WA_INACTIVE;
            unsafe {
                if go {
                    SetTimer(Some(h), 1, GetCaretBlinkTime(), None);
                } else {
                    let _ = KillTimer(Some(h), 1);
                }
            }
            trang(|t| {
                (t.c, t.go, t.nhay) = (cai_dat_app(), go, true);
                t.ve();
            });
        }
        WM_TIMER => {
            trang(|t| {
                t.nhay = !t.nhay;
                if t.tab != Tab::LichSu {
                    t.ve();
                }
            });
        }
        WM_DPICHANGED => {
            trang(|t| {
                t.ti_le = (wp.0 & 0xFFFF) as f32 / 96.0;
                let r = unsafe { *(lp.0 as *const RECT) };
                let _ = unsafe { SetWindowPos(h, None, r.left, r.top, (t.co.0 * t.ti_le) as i32, (t.co.1 * t.ti_le) as i32, SWP_NOZORDER | SWP_NOACTIVATE) };
                t.ve();
            });
        }
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

/// Game đang ở trước thì Windows không cho cửa sổ mới ra trước; gửi một thao tác chuột rỗng để được phép.
fn ra_truoc(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SendInput(&[INPUT::default()], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(h);
    }
}

/// `thay`: bản quyền thường đang mở sẽ tự đóng, nên không nhường nó.
pub fn chay(thay: bool) -> Result<()> {
    unsafe {
        let _khoa = CreateMutexW(None, false, w!("ThanhRieng.MotTrang"));
        if !thay && let Ok(h) = FindWindowW(LOP, None) {
            ra_truoc(h);
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let admin = quyen::co_admin();
        if admin {
            quyen::bat_quyen_dong();
        }
        let may_nay: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: CS_DBLCLKS, lpfnWndProc: Some(tin_trang), hInstance: may_nay, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: LoadIconW(Some(may_nay), PCWSTR(1 as _)).unwrap_or_default(), lpszClassName: LOP, ..Default::default() });
        let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, LOP, w!("Quản lý máy"), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU, 0, 0, 1, 1, None, None, Some(may_nay), None)?;
        let ti_le = GetDpiForWindow(h) as f32 / 96.0;
        let mut r = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default());
        // Màn hình nhỏ thì trang nhỏ theo, chữ vẫn giữ cỡ.
        let vua = |muon: f32, co: i32| (muon * ti_le).min(co as f32 * 0.96).round() as i32;
        let (rong, cao) = (vua(RONG, r.right - r.left), vua(CAO, r.bottom - r.top));
        let _ = SetWindowPos(h, None, (r.left + r.right - rong) / 2, (r.top + r.bottom - cao) / 2, rong, cao, SWP_NOZORDER | SWP_NOACTIVATE);
        let co = (rong as f32 / ti_le, cao as f32 / ti_le);
        let t = Trang { v: Ve::mo()?, h, ti_le, co, c: cai_dat_app(), admin, thay: quyen::dang_thay(), tab: Tab::TienTrinh, nhom: Vec::new(), hang: Vec::new(), mo: HashSet::new(), chon: None, cot: (Cot::Cpu, true), tim: String::new(), go: false, nhay: false, cuon: 0.0, keo: None, nut: Vec::new(), re: None, phim: None, hoi: None, tin: None, muc: None, xem: Xem::default(), giu: None, doc: None };
        TRANG.set(Some(t));
        may::CAN_PID.store(true, std::sync::atomic::Ordering::Relaxed);
        may::chay(|| {});
        trang(|t| {
            t.doc_hay_nghi(true);
            t.ve();
        });
        let _ = ShowWindow(h, SW_SHOW);
        ra_truoc(h);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        drop(TRANG.take()); // như app chính: huỷ bộ vẽ trước khi thoát
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tien_trinh::TienTrinh;

    fn nhom(ten: &str, con: &[(u32, f32, u64)]) -> Nhom {
        let mut n = Nhom { khoa: ten.to_lowercase(), ten: ten.into(), file: format!("{ten}.exe"), ..Default::default() };
        for (pid, cpu, ram) in con {
            let so = SoDo { cpu: *cpu, ram: *ram << 20, ..Default::default() };
            n.so += so;
            n.con.push(TienTrinh { id: Id { pid: *pid, tao: 1 }, cha: 0, so });
        }
        n
    }

    fn mau() -> Vec<Nhom> {
        vec![nhom("Chrome", &[(10, 1.0, 100), (11, 5.0, 300)]), nhom("Zalo", &[(20, 0.0, 500)]), nhom("Âm nhạc", &[(30, 9.0, 50)]), nhom("svchost", &[(4, 0.0, 10), (5, 0.0, 20)])]
    }

    #[test]
    fn xep_tim_va_mo_nhom() {
        let ds = mau();
        let ten = |mo: &[&str], cot, tim: &str| xep(&ds, &mo.iter().map(|s| s.to_string()).collect(), cot, tim).iter().map(|h| h.con.map_or(ds[h.nhom].ten.clone(), |c| ds[h.nhom].con[c].id.pid.to_string())).collect::<Vec<_>>();
        assert_eq!(ten(&[], (Cot::Cpu, true), ""), ["Âm nhạc", "Chrome", "Zalo", "svchost"], "bang nhau thi theo RAM");
        assert_eq!(ten(&["chrome"], (Cot::Ram, true), ""), ["Zalo", "Chrome", "11", "10", "Âm nhạc", "svchost"]);
        assert_eq!(ten(&[], (Cot::Ten, false), ""), ["Chrome", "svchost", "Zalo", "Âm nhạc"]);
        assert_eq!((ten(&["zalo"], (Cot::Cpu, true), " ÂM "), ten(&[], (Cot::Cpu, true), "11"), ten(&[], (Cot::Cpu, true), "khong co")), (vec!["Âm nhạc".to_string()], vec!["Chrome".to_string()], vec![]));
    }

    #[test]
    fn ai_mo_va_go_duoc() {
        let mut ds = mau();
        (ds[2].con[0].cha, ds[1].con[0].cha, ds[1].con[0].id.tao) = (11, 10, 0);
        ds[2].duong = Some(r"D:\Nhạc\am.exe".into());
        ds[1].duong = Some(r"C:\WINDOWS\explorer.exe".into());
        assert_eq!(tt::ai_mo(&ds, &ds[2]).map(|n| n.ten.as_str()), Some("Chrome"));
        assert!(tt::ai_mo(&ds, &ds[1]).is_none(), "ra doi truoc thi khong phai con");
        assert_eq!([0, 1, 2].map(|i| go_duoc(&ds[i])), [false, false, true]);
    }

    fn thu(co: (f32, f32)) -> Trang {
        let mut t = Trang { v: Ve::mo().unwrap(), h: HWND::default(), ti_le: 1.0, co, c: CaiDat::default(), admin: false, thay: false, tab: Tab::TienTrinh, nhom: mau(), hang: Vec::new(), mo: HashSet::new(), chon: None, cot: (Cot::Cpu, true), tim: String::new(), go: false, nhay: false, cuon: 0.0, keo: None, nut: Vec::new(), re: None, phim: None, hoi: None, tin: None, muc: None, xem: Xem::default(), giu: None, doc: None };
        t.xep_lai();
        t
    }

    #[test]
    fn chon_va_hoi_truoc_khi_tat() {
        let mut t = thu((RONG, CAO));
        t.bam(Nut::KetThuc);
        assert!(t.hoi.is_none(), "chua chon gi");
        t.bam(Nut::Hang(1));
        assert_eq!(t.dang_chon(), Some(("Chrome".into(), vec![Id { pid: 10, tao: 1 }, Id { pid: 11, tao: 1 }], true)));
        t.bam(Nut::KetThuc);
        assert_eq!(t.hoi.as_ref().unwrap().1.len(), 2);
        t.bam(Nut::Thoi);
        assert!(t.hoi.is_none());
        t.go_phim(VK_RIGHT);
        t.go_phim(VK_DOWN);
        assert_eq!(t.dang_chon(), Some(("Chrome (PID 11)".into(), vec![Id { pid: 11, tao: 1 }], true)));
        t.go_phim(VK_END);
        t.bam(Nut::KetThuc);
        assert!(t.dang_chon().is_some_and(|c| !c.2) && t.hoi.is_none(), "phan loi cua Windows");
        // App đã chọn tự tắt thì không còn gì để kết thúc.
        t.nhom.retain(|n| n.ten != "svchost");
        t.xep_lai();
        t.bam(Nut::KetThuc);
        assert!(t.dang_chon().is_none() && t.hoi.is_none());
    }

    #[test]
    fn nut_du_lon_khong_de_nhau_va_cuon_dung() {
        for co in [(RONG, CAO), (900.0, 640.0)] {
            let mut t = thu(co);
            t.nhom = (0..60).map(|i| nhom(&format!("App có cái tên rất là dài để xem có bị cắt gọn {i}"), &[(i * 2, 100.0, 99999), (i * 2 + 1, 100.0, 99999)])).collect();
            t.nhom.iter_mut().for_each(|n| n.duong = Some(r"D:\Thư mục có tên rất dài\Để xem chữ có đè lên nút không\app.exe".into()));
            t.xep_lai();
            t.tim = "a".into();
            for buoc in 0..4 {
                match buoc {
                    1 => t.cuon_toi(1e9),
                    2 => t.bam(Nut::Hang(t.hang.len() - 1)),
                    3 => t.bam(Nut::KetThuc),
                    _ => {}
                }
                let v = Ve::mo().unwrap();
                let mut k = Khung::moi(&v, t.c.bang(), None, None);
                t.noi_dung(&mut k);
                for (i, (r, n)) in k.nut.iter().enumerate() {
                    assert!(r.left >= 0.0 && r.right <= co.0 && r.bottom <= co.1, "{n:?}");
                    if !matches!(n, Nut::Hang(_) | Nut::Mo(_) | Nut::Cuon) {
                        assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0, "{n:?}");
                    }
                    for (q, b) in &k.nut[i + 1..] {
                        let de = r.right > q.left && q.right > r.left && r.bottom > q.top && q.bottom > r.top;
                        assert!(!de || matches!((n, b), (Nut::Mo(a), Nut::Hang(b)) if a == b), "{n:?} de {b:?}");
                    }
                }
                assert_eq!(k.nut.iter().any(|n| n.1 == Nut::Hang(59)), buoc > 0);
            }
            assert_eq!(t.cuon, 60.0 * HANG - t.cao_ds());
            t.keo = Some(0.0);
            t.keo_toi(DAU);
            assert_eq!(t.cuon, 0.0);
        }
    }
}
