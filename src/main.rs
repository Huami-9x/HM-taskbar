#![windows_subsystem = "windows"]

mod am_lich;
mod anh_chup;
mod bang_cai_dat;
#[allow(dead_code)] // phần đọc chạy ở `thanh-rieng-may.exe`
mod bang_file;
mod bang_may;
mod bang_tin;
mod cai_dat;
mod che;
mod chup;
mod chup_che;
mod cuon;
mod dieu_khien;
mod doc_chu;
mod ghim_khay;
mod han_muc;
mod he_thong;
mod hinh;
mod keo_tha;
mod khay;
mod kho;
#[allow(dead_code)] // phần xem nằm ở trang quản lý máy
mod lich_su;
mod mau;
mod may;
mod menu_start;
mod ngoai_man;
mod nhac;
mod nhac_viec;
mod nhom_start;
mod o_go;
mod phim;
mod quay;
#[allow(dead_code)] // phần cài và gỡ chỉ chạy trong thanh-rieng-may.exe
mod quyen;
mod so_tay;
mod taskbar;
mod thanh;
mod thoi_tiet;
mod thong_bao;
mod tien_trinh;
mod tim_file;
mod ung_dung;
mod ve;
mod video_noi;
mod vien;
mod vung_video;
mod xem_truoc;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use bang_cai_dat::Chon;
use bang_may::BangMay;
use cai_dat::{Cach, CaiDat, PHAN_AI, Phan};
use che::{Che, TIN_CHO};
use chup::Chup;
use he_thong::Noi;
use kho::Kho;
use nhac::{Lenh, NHAC};
use phim::Moc;
use quay::Quay;
use quyen::TIN_NHIET;
use so_tay::SoTay;
use thanh::{AppHien, DuLieu, NhacHien, Nut};
use thong_bao::Bang;
use ung_dung::{DangMo, Nhom, Viec};
use ve::{Huong, Khung, O, Ve, tim};
use video_noi::VideoNoi;
use vien::{Bam, Vien};
use xem_truoc::Xem;

const LOP_THANH: PCWSTR = w!("ThanhRieng.Thanh");
const LOP_CAI_DAT: PCWSTR = w!("ThanhRieng.CaiDat");
const LOP_KHAY: PCWSTR = w!("ThanhRieng.Khay");
const LOP_GOI_Y: PCWSTR = w!("ThanhRieng.GoiY");
const LOP_THU: PCWSTR = w!("ThanhRieng.ThuNho");
const LOP_VIEN: PCWSTR = w!("ThanhRieng.Vien");
const LOP_PHU: PCWSTR = w!("ThanhRieng.Phu");
const LOP_THANH_CHUP: PCWSTR = w!("ThanhRieng.ThanhChup");
const LOP_BANG_MAY: PCWSTR = w!("ThanhRieng.BangMay");
const LOP_KHO: PCWSTR = w!("ThanhRieng.Kho");

/// Có số mới, hoặc một giây đã qua.
const TIN_SO: u32 = WM_APP + 1;
/// Màn hình, tỉ lệ hay màu Windows vừa đổi. Gửi lại bằng PostMessage để không chạy lồng trong lúc đang vẽ.
const TIN_DAT_LAI: u32 = WM_APP + 2;
const TIN_MO_CAI_DAT: u32 = WM_APP + 3;
/// Danh sách icon trong khay vừa đổi (WM_APP + 4 là của `che`).
const TIN_KHAY: u32 = WM_APP + 5;
/// Bảng thông báo của Windows vừa hiện hay đổi chỗ.
const TIN_BANG: u32 = WM_APP + 6;
/// Đọc xong thông báo mới.
const TIN_DOC: u32 = WM_APP + 7;
/// Vừa bấm PrtSc.
const TIN_CHUP: u32 = WM_APP + 8;
/// Vừa bấm Ctrl+Shift+Esc (WM_APP + 10 là của `quyen`, + 11 của `bang_may`).
const TIN_QUAN_LY: u32 = WM_APP + 12;
/// Windows hỏi quyền admin xong, kết quả ở `KQ_QUYEN`.
const TIN_QUYEN: u32 = WM_APP + 13;
/// Quay video xong, chụp cuộn xong. Lời nhắn đã nằm sẵn trong hàng của viên thuốc.
const TIN_QUAY: u32 = WM_APP + 14;
const TIN_CUON: u32 = WM_APP + 15;
/// Luồng khác vừa xếp lời nhắn cho viên thuốc (WM_APP + 16 là của `kho`).
const TIN_CHO_VIEN: u32 = WM_APP + 17;
static KQ_QUYEN: Mutex<Option<(CaiDat, std::result::Result<(), String>)>> = Mutex::new(None);
static DANG_XIN: AtomicBool = AtomicBool::new(false);
/// Đồng hồ chờ rê chuột đủ lâu mới hiện gợi ý.
const HEN_GOI_Y: usize = 1;
/// Chờ menu mờ hẳn rồi mới chụp.
const HEN_CHUP: usize = 2;
/// Nhịp vẽ animation thu nhỏ cửa sổ về nút trên thanh.
const NHIP_THU: usize = 3;
const THU: Duration = Duration::from_millis(180);
/// Dò để đóng lưới khay sau khi chuột phải mở menu của app (như taskbar Windows, lưới không tắt ngay).
const GIU_KHAY: usize = 4;

struct App {
    v: Ve,
    c: CaiDat,
    d: DuLieu,
    thanh: HWND,
    cai_dat: HWND,
    vung: RECT,
    ti_le: f32,
    ti_le_cd: f32,
    nut: Vec<(O, Nut)>,
    /// Icon app đang kéo đổi chỗ: (vị trí trong `nhom`, x của con trỏ theo toạ độ logic). Để vẽ nó bay theo tay.
    keo_ve: Option<(usize, f32)>,
    re: Option<Nut>,
    nut_cd: Vec<(O, Chon)>,
    re_cd: Option<Chon>,
    phim: Option<Chon>,
    /// Đang ở trang nào của Cài đặt.
    trang_cd: usize,
    loi: Option<String>,
    /// Có app chiếm cả màn hình; có cửa sổ phóng to nằm dưới viên thuốc.
    an: bool,
    phong: bool,
    hoi_troi: Sender<Option<usize>>,
    che: Option<Che>,
    mo: DangMo,
    nhom: Vec<Nhom>,
    /// Cửa sổ đang gọi người dùng.
    goi: HashSet<isize>,
    /// Đã xin hình cho nút nào, lúc nào.
    xin_hinh: HashMap<String, Instant>,
    viec: Sender<Viec>,
    loa: Sender<he_thong::Tin>,
    ai: Sender<han_muc::Tin>,
    khay: HWND,
    icon: Vec<khay::Icon>,
    nut_khay: Vec<(O, usize)>,
    re_khay: Option<usize>,
    /// Lưới khay vừa chuyển một cú chuột phải cho app, nên giữ lưới mở khi app giành foreground.
    giu_khay: bool,
    /// Icon khay đã kéo ra thanh, kèm dấu nhận ra nó; và icon đang được kéo.
    ngoai: Vec<(String, khay::Icon)>,
    keo: Option<ghim_khay::Keo>,
    goi_y: HWND,
    /// Cửa sổ lớp phủ vẽ animation thu nhỏ; animation đang chạy (khung đầu, nút đích, lúc bắt đầu); và chỗ
    /// mỗi cửa sổ app lần gần nhất còn mở, để biết thu nhỏ từ đâu (lúc nhận tin thì cửa sổ có thể đã iconic).
    o_thu: HWND,
    thu: Option<(RECT, RECT, Instant)>,
    cho_cua: HashMap<isize, RECT>,
    vien: Vien,
    nhac: Sender<Lenh>,
    bang: Option<Bang>,
    doc_tb: Sender<thong_bao::Viec>,
    mo_luc: Instant,
    /// Lớp phủ và thanh công cụ lúc chụp màn hình.
    phu: HWND,
    thanh_chup: HWND,
    chup: Option<Chup>,
    quay: Option<Quay>,
    /// Đang chụp cuộn trang.
    cuon: bool,
    /// Đang giữ máy thức.
    thuc: bool,
    moc: Option<Moc>,
    bang_may: BangMay,
    kho: Kho,
    start: menu_start::Start,
    tin: bang_tin::Tin,
    xem: Xem,
    video: VideoNoi,
    so: SoTay,
    /// Nhiệt độ CPU và lúc nhận được.
    nhiet: Option<(u32, Instant)>,
    loi_nhiet: Option<&'static str>,
    /// Lúc mở app thì Explorer chưa có taskbar để che.
    cho_taskbar: bool,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    fn dat_lai(&mut self) {
        let mut r = RECT::default();
        let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()) };
        let ti_le = unsafe { GetDpiForWindow(self.thanh) } as f32 / 96.0;
        if ti_le != self.ti_le {
            // Hình cũ lấy theo tỉ lệ cũ.
            ung_dung::HINH.lock().unwrap().clear();
            self.xin_hinh.clear();
        }
        self.ti_le = ti_le;
        lich_su::BAT.store(self.c.hien(Phan::LichSu), Relaxed);
        tim_file::ADMIN.store(self.c.tim_admin, Relaxed);
        self.dat_che();
        if self.che.is_some() {
            r = man_hinh(self.thanh);
        }
        r.top = r.bottom - (thanh::cao(self.c.bo_cuc) * self.ti_le).round() as i32;
        self.vung = r;
        if let Some(c) = &mut self.che {
            c.giu_cho(r);
        }
        self.dong_xem();
        self.lam_moi();
        self.ve_thanh();
        self.ve_cai_dat();
        self.canh_bang();
        self.xem_vien();
        self.xem_lai_chup();
        self.ve_bang_may();
        self.dat_kho();
        self.ve_start();
        self.ve_tin();
        self.video.quen();
        self.xem_video();
        phim::dat(&mut self.moc, self.thanh, [if self.c.phim_chup { TIN_CHUP } else { 0 }, if self.c.phim_may { TIN_QUAN_LY } else { 0 }]);
    }

    /// Canh bảng thông báo của Windows khi được phép đọc thông báo. Đang xem phim hay chơi game thì vẫn canh: thông báo
    /// chờ ở viên thuốc tới khi thoát ra, chứ không để bảng của Windows bật lên giữa chừng.
    fn canh_bang(&mut self) {
        let muon = self.c.thong_bao && thong_bao::DUOC.load(Relaxed);
        if muon != self.bang.is_some() {
            self.bang = muon.then(|| Bang::moi(self.thanh, TIN_BANG));
        }
        if let Some(v) = self.bang.as_mut().and_then(Bang::moi_giay) {
            let _ = self.doc_tb.send(v);
        }
    }

    fn cho_explorer(&self) -> bool {
        self.c.che_taskbar && self.che.is_none() && taskbar::cua_windows().is_none()
    }

    /// Che hay trả taskbar Windows theo cài đặt. Không che được thì báo trong trang Cài đặt và thôi, không thử lại mãi.
    fn dat_che(&mut self) {
        if !self.c.che_taskbar {
            self.che = None;
            // Lần chạy trước tắt ngang mà chưa ai trả.
            if taskbar::dang_che() {
                taskbar::tra();
            }
        } else if self.cho_explorer() {
            // Tự chạy lúc đăng nhập có thể nhanh hơn cả Explorer: `moi_giay` thử lại khi có taskbar.
        } else if self.che.is_none() && self.loi.is_none() {
            let so = self.thanh.0 as isize;
            match Che::bat(self.thanh, move || gui(so, TIN_KHAY)) {
                Ok(c) => self.che = Some(c),
                Err(e) => {
                    self.loi = Some(e);
                    gui(so, TIN_MO_CAI_DAT);
                }
            }
        }
    }

    /// Nút app theo danh sách ghim và cửa sổ đang mở.
    fn xem_app(&mut self) -> Vec<AppHien> {
        self.mo.xem();
        self.nhom = ung_dung::gom(&ung_dung::GHIM.lock().unwrap(), &self.mo.ds);
        let truoc = cua_so_truoc();
        self.goi.remove(&truoc);
        let hinh = ung_dung::HINH.lock().unwrap();
        self.nhom
            .iter()
            .map(|n| {
                let h = hinh.get(&n.khoa).cloned();
                // App vừa mở có thể chưa có hình: lát nữa hỏi lại.
                if h.is_none() && self.xin_hinh.get(&n.khoa).is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                    self.xin_hinh.insert(n.khoa.clone(), Instant::now());
                    let _ = self.viec.send(Viec::Hinh { khoa: n.khoa.clone(), muc: n.muc.clone(), ghim: n.ghim, cua_so: n.cua_so.first().copied(), canh: (32.0 * self.ti_le).round() as i32 });
                }
                AppHien { hinh: h, mo: !n.cua_so.is_empty(), dang: n.cua_so.contains(&truoc), goi: n.cua_so.iter().any(|h| self.goi.contains(h)) }
            })
            .collect()
    }

    /// Lấy giờ và số mới nhất; trả về có gì đổi không.
    fn lam_moi(&mut self) -> bool {
        let t = gio_viet_nam(unsafe { GetSystemTimeAsFileTime() });
        let (ngay, thang, nam) = (t.wDay as i32, t.wMonth as i32, t.wYear as i32);
        let al = am_lich::am_lich(ngay, thang, nam);
        let mut d = DuLieu {
            gio: format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
            ngay: format!("{ngay:02}/{thang:02}/{nam}"),
            thu: ["CN", "T2", "T3", "T4", "T5", "T6", "T7"][t.wDayOfWeek as usize % 7],
            am: [format!("{}/{}", al.ngay, al.thang), if al.nhuan { "Âm, nhuận" } else { "Âm lịch" }.into()],
            troi: *thoi_tiet::TT.lock().unwrap(),
            co_noi: !self.c.noi.is_empty(),
            nhac: NHAC.lock().unwrap().as_ref().map(|n| NhacHien { ten: n.ten.clone(), nghe_si: n.nghe_si.clone(), bia: n.bia.clone(), dang: n.dang, tua: n.tua, cho: (n.dai > 0).then(|| ((n.vi_tri() / 1000) as u32, (n.dai / 1000) as u32)) }),
            // Tắt nút app thì vẫn phải theo dõi cửa sổ: bấm thông báo và nhạc cần tới.
            app: Some(self.xem_app()).filter(|_| self.c.hien(Phan::App)).unwrap_or_default(),
            ht: he_thong::HT.lock().unwrap().clone(),
            khay: self.che.is_some(),
            ai: cot_ai(&self.ds_ai()),
            an: self.c.an.clone(),
            trai: self.c.trai.clone(),
            icon: self.hinh_ngoai(),
            nhiet: self.nhiet.filter(|n| n.1.elapsed() < Duration::from_secs(5)).map(|n| n.0),
            ..Default::default()
        };
        if let Some(s) = *may::SO.lock().unwrap() {
            d.dat_so(&s);
        }
        let doi = d != self.d;
        self.d = d;
        doi
    }

    fn moi_giay(&mut self) {
        // Nhớ chỗ mỗi cửa sổ app đang mở, để lúc nó thu nhỏ còn biết vẽ animation bay đi từ đâu.
        self.cho_cua = self.nhom.iter().flat_map(|n| n.cua_so.iter().copied()).filter_map(|c| {
            let (w, mut r) = (HWND(c as *mut _), RECT::default());
            (!unsafe { IsIconic(w) }.as_bool() && unsafe { GetWindowRect(w, &mut r) }.is_ok()).then_some((c, r))
        }).collect();
        if let Some(c) = &mut self.che {
            c.moi_giay();
        }
        if self.cho_taskbar && !self.cho_explorer() {
            self.cho_taskbar = false;
            self.dat_lai();
        }
        let doi = self.lam_moi();
        // Lớp phủ lúc chụp cũng kín màn hình, nhưng đó là của app.
        let an = if self.chup.is_some() { self.an } else { toan_man_hinh(self.thanh) };
        self.phong = self.c.phong_to != Cach::Hien && ung_dung::phong_to(man_hinh(self.thanh));
        if an != self.an {
            self.an = an;
            // Ẩn thanh thì mất chuột ngay trong lúc này, tin báo mất chuột không vào được app.
            self.thoi_keo();
            let _ = unsafe { ShowWindow(self.thanh, if an { SW_HIDE } else { SW_SHOWNOACTIVATE }) };
            self.dong_xem();
        }
        self.nhac_viec();
        self.xem_hen_tat();
        if doi && !an {
            self.ve_thanh();
        }
        // Đang xem mức âm lượng hay tên bài thì phải chạy theo.
        if matches!(self.re, Some(Nut::Loa | Nut::Gio | Nut::Nhac | Nut::Ai)) && unsafe { IsWindowVisible(self.goi_y) }.as_bool() {
            self.hien_goi_y();
        }
        self.canh_bang();
        self.xem_vien();
        self.ve_start();
        self.ve_tin();
        self.ve_xem();
        self.xem_video();
    }

    /// Chỗ của một nút trên màn hình, theo điểm ảnh.
    fn cho_nut(&self, n: Nut) -> Option<RECT> {
        let r = self.nut.iter().find(|x| x.1 == n)?.0;
        let doi = |v: f32, goc: i32| goc + (v * self.ti_le) as i32;
        Some(RECT { left: doi(r.left, self.vung.left), top: doi(r.top, self.vung.top), right: doi(r.right, self.vung.left), bottom: doi(r.bottom, self.vung.top) })
    }

    /// Vẽ một cửa sổ nhỏ ngay trên thanh, giữa chỗ `tam`, không tràn ra ngoài màn hình.
    fn tren_thanh(&self, tam: i32, rong: f32, cao: f32) -> RECT {
        let (rong, cao, ho) = ((rong * self.ti_le).ceil() as i32, (cao * self.ti_le).ceil() as i32, (8.0 * self.ti_le) as i32);
        let x = (tam - rong / 2).min(self.vung.right - ho - rong).max(self.vung.left + ho);
        RECT { left: x, top: self.vung.top - ho - cao, right: x + rong, bottom: self.vung.top - ho }
    }

    fn hien_goi_y(&mut self) {
        let _ = unsafe { KillTimer(Some(self.thanh), HEN_GOI_Y) };
        let (t, tam) = if let Some(i) = self.re_khay {
            let (Some(k), Some(n)) = (self.icon.get(i), self.nut_khay.get(i)) else { return };
            let mut r = RECT::default();
            let _ = unsafe { GetWindowRect(self.khay, &mut r) };
            (k.ten.clone(), r.left + ((n.0.left + n.0.right) / 2.0 * self.ti_le) as i32)
        } else {
            let Some((n, r)) = self.re.and_then(|n| Some((n, self.cho_nut(n)?))) else {
                // Nút dưới chuột vừa biến mất.
                let _ = unsafe { ShowWindow(self.goi_y, SW_HIDE) };
                return;
            };
            if let Nut::App(i) = n && self.mo_xem(i as usize) {
                let _ = unsafe { ShowWindow(self.goi_y, SW_HIDE) };
                return;
            }
            let t = match n {
                Nut::Start => "Start".into(),
                Nut::Tim => "Tìm kiếm".into(),
                Nut::App(i) => self.nhom.get(i as usize).map(|n| self.ten_nhom(n)).unwrap_or_default(),
                Nut::Them => "App khác".into(),
                Nut::Khay => "Icon trong khay".into(),
                Nut::Icon(i) => self.ngoai.get(i as usize).map(|k| k.1.ten.clone()).unwrap_or_default(),
                Nut::Kho => "Clipboard và ảnh chụp".into(),
                Nut::Mang => match &self.d.ht.noi {
                    Noi::Mat => "Không có mạng".into(),
                    Noi::Day => "Mạng dây".into(),
                    Noi::Wifi(t, _) => format!("Wi-Fi: {t}"),
                },
                Nut::Nhac => self.d.nhac.as_ref().map(|n| format!("{}\n{}", n.ten, n.nghe_si)).unwrap_or_default(),
                Nut::Lui => "Bài trước".into(),
                Nut::Phat => if self.d.nhac.as_ref().is_some_and(|n| n.dang) { "Tạm dừng" } else { "Phát" }.into(),
                Nut::Toi => "Bài sau".into(),
                // Giờ chỉ có gợi ý khi vừa lăn chuột chỉnh âm lượng trên nó.
                Nut::Gio if self.vien.lan.is_none() => {
                    let _ = unsafe { ShowWindow(self.goi_y, SW_HIDE) };
                    return;
                }
                Nut::Loa | Nut::Gio => match self.d.ht.loa {
                    None => "Không có loa".into(),
                    Some((v, true)) => format!("Đang tắt tiếng ({v}%)"),
                    Some((v, false)) => format!("Âm lượng {v}%"),
                },
                Nut::ThongBao => "Thông báo".into(),
                Nut::Desktop => "Về màn hình desktop".into(),
                Nut::Cpu | Nut::Gpu => "Thông số máy".into(),
                Nut::Ai => {
                    let ds = self.ds_ai();
                    let (rong, cao) = thanh::co_goi_y_ai(&ds);
                    let r = self.tren_thanh((r.left + r.right) / 2, rong, cao);
                    let _ = self.v.len_cua_so(self.goi_y, r, self.ti_le, |v| thanh::ve_goi_y_ai(&Khung::moi(v, self.c.bang(), None, None), &ds, han_muc::DANG_HOI.load(Relaxed), unsafe { GetSystemTimeAsFileTime() }));
                    let _ = unsafe { SetWindowPos(self.goi_y, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
                    return;
                }
                Nut::ThoiTiet => return,
            };
            (t, (r.left + r.right) / 2)
        };
        let t = t.lines().filter(|d| !d.trim().is_empty()).map(|d| d.chars().take(90).collect::<String>()).collect::<Vec<_>>().join("\n");
        if t.is_empty() {
            return;
        }
        let rong = thanh::rong_goi_y(&self.v, &t);
        let mut r = self.tren_thanh(tam, rong, t.lines().count() as f32 * 18.0 + 14.0);
        if self.re_khay.is_some() {
            // Khay đang mở thì gợi ý nằm trên khay.
            let mut k = RECT::default();
            let _ = unsafe { GetWindowRect(self.khay, &mut k) };
            let len = self.vung.top - k.top;
            (r.top, r.bottom) = (r.top - len, r.bottom - len);
        }
        let _ = self.v.len_cua_so(self.goi_y, r, self.ti_le, |v| thanh::ve_goi_y(&Khung::moi(v, self.c.bang(), None, None), &t, rong));
        let _ = unsafe { SetWindowPos(self.goi_y, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    /// Chuột vừa sang nút khác: cất gợi ý cũ, hẹn giờ hiện cái mới.
    fn hen_goi_y(&self, co: bool) {
        unsafe {
            let _ = ShowWindow(self.goi_y, SW_HIDE);
            let _ = KillTimer(Some(self.thanh), HEN_GOI_Y);
            if co {
                SetTimer(Some(self.thanh), HEN_GOI_Y, 450, None);
            }
        }
    }

    /// Tên cửa sổ khi app có đúng một cửa sổ, còn lại là tên app.
    fn ten_nhom(&self, n: &Nhom) -> String {
        match n.cua_so[..] {
            [h] => self.ten_cua_so(h).filter(|t| !t.is_empty()).unwrap_or(n.ten.clone()),
            [] => n.ten.clone(),
            _ => format!("{} ({} cửa sổ)", n.ten, n.cua_so.len()),
        }
    }

    fn ten_cua_so(&self, h: isize) -> Option<String> {
        self.mo.ds.iter().find(|c| c.h == h).map(|c| c.ten.clone())
    }

    fn mo_khay(&mut self) {
        self.hen_goi_y(false);
        if unsafe { IsWindowVisible(self.khay) }.as_bool() {
            let _ = unsafe { ShowWindow(self.khay, SW_HIDE) };
            return;
        }
        self.re_khay = None;
        self.ve_khay();
        unsafe {
            let _ = SetWindowPos(self.khay, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(self.khay);
        }
    }

    fn ve_khay(&mut self) {
        let Some(nut) = self.cho_nut(Nut::Khay) else { return };
        self.icon = khay::hien().into_iter().filter(|k| !self.icon_tren_thanh().iter().any(|n| n.1.ma == k.ma)).collect();
        let (_, rong, cao) = thanh::co_khay(self.icon.len());
        let r = self.tren_thanh((nut.left + nut.right) / 2, rong, cao);
        let hinh: Vec<_> = self.icon.iter().map(|k| k.hinh.clone()).collect();
        let mut cho = Vec::new();
        let xong = self.v.len_cua_so(self.khay, r, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), self.re_khay, None);
            thanh::ve_khay(&mut k, &hinh);
            cho = k.nut;
        });
        self.nut_khay = cho;
        self.bo_ve_hong(xong);
    }

    fn ve_thanh(&mut self) {
        let rong = (self.vung.right - self.vung.left) as f32 / self.ti_le;
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(self.thanh, self.vung, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), self.re, None);
            thanh::ve(&mut k, self.c.bo_cuc, rong, &self.d, self.keo_ve);
            nut = k.nut;
        });
        self.nut = nut;
        self.bo_ve_hong(xong);
        if let Some(r) = self.cho_nut(Nut::Khay) {
            *khay::NUT_KHAY.lock().unwrap() = r;
        }
        *khay::CHO.lock().unwrap() = self.icon_tren_thanh().iter().enumerate().filter_map(|(i, k)| Some((k.1.ma, self.cho_nut(Nut::Icon(i as u16))?))).collect();
    }

    /// Bắt đầu animation thu nhỏ cửa sổ `h` về nút của nó trên thanh. Bỏ qua cửa sổ không có nút ở đây.
    fn bat_thu(&mut self, h: isize) {
        let Some(i) = self.nhom.iter().position(|n| n.cua_so.contains(&h)) else { return };
        let Some(den) = self.cho_nut(Nut::App(i as _)) else { return };
        // Khi nhận tin thì cửa sổ có thể đã iconic (GetWindowRect trả toạ độ rác), nên ưu tiên chỗ đã nhớ.
        let tu = self.cho_cua.get(&h).copied().or_else(|| {
            let (w, mut r) = (HWND(h as *mut _), RECT::default());
            (!unsafe { IsIconic(w) }.as_bool() && unsafe { GetWindowRect(w, &mut r) }.is_ok()).then_some(r)
        });
        let Some(tu) = tu else { return };
        self.thu = Some((tu, den, Instant::now()));
        unsafe {
            let _ = ShowWindow(self.o_thu, SW_SHOWNOACTIVATE);
            let _ = SetTimer(Some(self.thanh), NHIP_THU, 16, None);
        }
        self.ve_thu();
    }

    /// Vẽ một khung của animation thu nhỏ: khung bo góc màu nhấn, co dần từ cửa sổ về nút. Xong thì ẩn.
    fn ve_thu(&mut self) {
        let Some((tu, den, luc)) = self.thu else { return };
        let phan = (luc.elapsed().as_secs_f32() / THU.as_secs_f32()).min(1.0);
        if phan >= 1.0 {
            self.thu = None;
            unsafe {
                let _ = KillTimer(Some(self.thanh), NHIP_THU);
                let _ = ShowWindow(self.o_thu, SW_HIDE);
            }
            return;
        }
        let e = 1.0 - (1.0 - phan) * (1.0 - phan); // chậm dần về cuối
        let pha = |a: i32, b: i32| a + ((b - a) as f32 * e).round() as i32;
        let r = RECT { left: pha(tu.left, den.left), top: pha(tu.top, den.top), right: pha(tu.right, den.right), bottom: pha(tu.bottom, den.bottom) };
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let nhan = self.c.bang().nhan;
        let (w, cao) = ((r.right - r.left) as f32 / self.ti_le, (r.bottom - r.top) as f32 / self.ti_le);
        let bo = 8.0f32.min(w / 2.0).min(cao / 2.0);
        let xong = self.v.len_cua_so(self.o_thu, r, self.ti_le, |v| {
            v.trong_khung_bo(O { left: 0.0, top: 0.0, right: w, bottom: cao }, bo, 1.0 - phan * 0.7, || {
                v.dac(O { left: 0.0, top: 0.0, right: w, bottom: cao }, bo, nhan)
            });
        });
        self.bo_ve_hong(xong);
    }

    fn ve_cai_dat(&mut self) {
        if !unsafe { IsWindowVisible(self.cai_dat) }.as_bool() {
            return;
        }
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.cai_dat, &mut r) };
        r.right = r.left + (bang_cai_dat::RONG * self.ti_le_cd).round() as i32;
        r.bottom = r.top + (bang_cai_dat::CAO * self.ti_le_cd).round() as i32;
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(self.cai_dat, r, self.ti_le_cd, |v| {
            let mut k = Khung::moi(v, self.c.bang(), self.re_cd, self.phim);
            bang_cai_dat::ve(&mut k, &self.c, self.trang_cd, self.loi.as_deref().or(self.loi_nhiet));
            nut = k.nut;
        });
        self.nut_cd = nut;
        self.bo_ve_hong(xong);
    }

    /// Vẽ lỗi thì lần sau dùng bộ vẽ mới.
    fn bo_ve_hong(&mut self, xong: Result<()>) {
        if xong.is_err() && let Ok(v) = Ve::mo() {
            self.v = v;
        }
    }

    fn doi(&mut self, f: impl FnOnce(&mut CaiDat)) {
        let cu = self.c.clone();
        f(&mut self.c);
        if self.c == cu {
            return;
        }
        self.loi = self.c.ghi().err().map(|e| format!("Không lưu được cài đặt: {e}"));
        if self.c.noi != cu.noi {
            self.hoi_noi();
        }
        if chon_ai(&self.c) != chon_ai(&cu) {
            let _ = self.ai.send(han_muc::Tin::Chon(chon_ai(&self.c)));
        }
        self.dat_lai();
    }

    /// Sửa danh sách app ghim trên thanh. Lần đầu thì chép từ taskbar của Windows rồi mới sửa.
    fn sua_ghim(&mut self, f: impl FnOnce(&mut Vec<String>)) {
        let mut ds = self.c.ghim_thanh.clone().unwrap_or_else(|| ung_dung::doc_ghim().into_iter().map(|g| g.muc).collect());
        f(&mut ds);
        ung_dung::dat_ghim(&ds);
        self.doi(|c| c.ghim_thanh = Some(ds));
    }

    fn hoi_noi(&self) {
        let _ = self.hoi_troi.send(thoi_tiet::NOI.iter().position(|n| n.0 == self.c.noi));
    }

    /// Lọc ngay ở đây, vì luồng đọc số có thể đang chờ mạng lúc người dùng vừa tắt.
    fn ds_ai(&self) -> Vec<han_muc::Ai> {
        xep_ai(&han_muc::AI.lock().unwrap(), &self.c)
    }

    /// Hai công tắc này nằm ở Windows, app khác hay người dùng có thể đã đổi.
    fn xem_windows(&mut self) {
        (self.c.thay_win, self.c.tu_chay) = (quyen::dang_thay(), quyen::la_tu_chay());
    }

    fn mo_cai_dat(&mut self) {
        let mut r = RECT::default();
        let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()) };
        // Màn hình thấp thì thu nhỏ cả trang cho vừa.
        self.ti_le_cd = self.ti_le.min((r.bottom - r.top) as f32 * 0.96 / bang_cai_dat::CAO);
        let (rong, cao) = ((bang_cai_dat::RONG * self.ti_le_cd) as i32, (bang_cai_dat::CAO * self.ti_le_cd) as i32);
        unsafe {
            if !IsWindowVisible(self.cai_dat).as_bool() {
                self.xem_windows();
                let _ = SetWindowPos(self.cai_dat, None, (r.left + r.right - rong) / 2, (r.top + r.bottom - cao) / 2, rong, cao, SWP_NOZORDER | SWP_NOACTIVATE);
                (self.re_cd, self.phim) = (None, None);
                let _ = ShowWindow(self.cai_dat, SW_SHOW);
                self.ve_cai_dat();
            }
            let _ = SetForegroundWindow(self.cai_dat);
        }
    }
}

impl App {
    /// Mỗi nấc lăn chuột là 2%, như phím âm lượng của Windows.
    fn lan_am(&mut self, wp: WPARAM) {
        let _ = self.loa.send(he_thong::Tin::Chinh((wp.0 >> 16) as i16 as f32 / 120.0 * 0.02));
        self.vien.lan = Some(Instant::now());
        self.xem_vien();
    }
}

/// Đưa app có mã này lên trước, chưa mở thì mở.
fn toi_app(ma: &str) {
    let ds = app(|a| a.mo.ds.clone()).unwrap_or_default();
    ung_dung::toi_app(&ds, ma);
}

/// Luồng khác vừa xếp lời nhắn cho viên thuốc: gọi nó xem.
fn goi_vien() {
    if let Ok(h) = unsafe { FindWindowW(LOP_THANH, None) } {
        gui(h.0 as isize, TIN_CHO_VIEN);
    }
}

fn gui(h: isize, tin: u32) {
    let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), tin, WPARAM(0), LPARAM(0)) };
}

/// Cả màn hình đang có thanh.
fn man_hinh(h: HWND) -> RECT {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY), &mut m) };
    m.rcMonitor
}

/// Cửa sổ chính của app đang dùng: hộp thoại thì tính cho cửa sổ mở ra nó.
fn cua_so_truoc() -> isize {
    unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) }.0 as isize
}

/// App khác đang chiếm hết màn hình có thanh (xem phim, chơi game).
fn toan_man_hinh(thanh: HWND) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        let mut ten = [0u16; 32];
        let n = GetClassNameW(h, &mut ten) as usize;
        if h.is_invalid() || ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&ten[..n]).as_str()) {
            return false;
        }
        let mut r = RECT::default();
        // Start, Tìm kiếm và các bảng khác của Windows cũng phủ kín màn hình nhưng trong suốt.
        if GetWindowRect(h, &mut r).is_err() || String::from_utf16_lossy(&ten[..n]) == "Windows.UI.Core.CoreWindow" {
            return false;
        }
        let g = man_hinh(thanh);
        r.left <= g.left && r.top <= g.top && r.right >= g.right && r.bottom >= g.bottom
    }
}

/// Bấm một tổ hợp phím thay người dùng.
fn bam_phim(phim: &[VIRTUAL_KEY]) {
    // App chạy quyền admin đang ở trước thì Windows bỏ phím do app thường gửi: đưa thanh lên trước đã.
    unsafe {
        if ung_dung::la_admin(ung_dung::pid_cua(GetForegroundWindow()))
            && let Ok(h) = FindWindowW(LOP_THANH, None)
        {
            let _ = SetForegroundWindow(h);
        }
    }
    let mot = |vk: VIRTUAL_KEY, co: KEYBD_EVENT_FLAGS| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: co, ..Default::default() } } };
    let ds: Vec<INPUT> = phim.iter().map(|p| mot(*p, Default::default())).chain(phim.iter().rev().map(|p| mot(*p, KEYEVENTF_KEYUP))).collect();
    unsafe { SendInput(&ds, size_of::<INPUT>() as i32) };
}

/// Hiện menu tại con trỏ (menu của thanh thì mở lên trên thanh), trả về mã mục đã chọn, 0 là không chọn.
/// Cho menu của Windows theo nền tối hay sáng của app. Hai hàm này của uxtheme không có tên, chỉ có số; bản Windows nào
/// không có thì menu giữ màu cũ.
fn mau_menu(toi: bool) {
    unsafe {
        let Ok(d) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        let ham = |so: usize| GetProcAddress(d, windows::core::PCSTR(so as *const u8));
        if let (Some(dat), Some(lam_moi)) = (ham(135), ham(136)) {
            let dat: extern "system" fn(i32) -> i32 = std::mem::transmute(dat);
            let lam_moi: extern "system" fn() = std::mem::transmute(lam_moi);
            // 2 là luôn tối, 3 là luôn sáng.
            dat(if toi { 2 } else { 3 });
            lam_moi();
        }
    }
}

fn menu(h: HWND, muc: &[(usize, &str, bool)]) -> usize {
    if let Some(nen) = app(|a| a.c.bang().nen) {
        mau_menu(mau::chu_tren(nen) == mau::Mau(0xFFFFFF));
    }
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        for (ma, ten, chon) in muc {
            let co = if ten.is_empty() { MF_SEPARATOR } else if *chon { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(m, co, *ma, &HSTRING::from(*ten));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if let Some(y) = app(|a| (a.thanh == h && p.y >= a.vung.top).then(|| { a.hen_goi_y(false); a.dong_xem(); a.vung.top })).flatten() {
            p.y = y;
        }
        let _ = SetForegroundWindow(h); // không có dòng này thì bấm ra ngoài menu không đóng
        let ma = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        ma.0 as usize
    }
}

fn chon_noi(h: HWND) {
    let Some(dang) = app(|a| a.c.noi.clone()) else { return };
    let mut ds: Vec<_> = thoi_tiet::NOI.iter().enumerate().map(|(i, n)| (i + 2, n.0, n.0 == dang)).collect();
    ds.extend([(0, "", false), (1, "Tắt thời tiết", dang.is_empty())]);
    match menu(h, &ds) {
        0 => {}
        ma => {
            app(|a| a.doi(|c| c.noi = if ma == 1 { String::new() } else { thoi_tiet::NOI[ma - 2].0.into() }));
        }
    }
}

/// Bấm một nút app: chưa mở thì mở, đang dùng thì thu nhỏ, còn lại thì đưa lên trước.
fn bam_app(h: HWND, i: usize) {
    let Some(n) = app(|a| a.nhom.get(i).cloned()).flatten() else { return };
    let truoc = cua_so_truoc();
    match n.cua_so[..] {
        [] => ung_dung::mo_app(n.muc),
        [c] if c == truoc && !unsafe { IsIconic(HWND(c as *mut _)) }.as_bool() => ung_dung::thu_nho(c),
        [c] => ung_dung::dua_len(c),
        _ => {
            let ten: Vec<String> = n.cua_so.iter().map(|c| app(|a| a.ten_cua_so(*c)).flatten().unwrap_or_default()).collect();
            let ds: Vec<_> = ten.iter().enumerate().map(|(i, t)| (i + 1, if t.is_empty() { "(không tên)" } else { t }, n.cua_so[i] == truoc)).collect();
            if let Some(c) = menu(h, &ds).checked_sub(1) {
                ung_dung::dua_len(n.cua_so[c]);
            }
        }
    }
}

fn menu_app(h: HWND, i: usize) {
    let Some((n, exe, trai, phai)) = app(|a| {
        let n = a.nhom.get(i)?.clone();
        let exe = a.mo.ds.iter().find(|c| n.cua_so.first() == Some(&c.h)).map(|c| c.exe.clone()).unwrap_or_default();
        let ke = |k: Option<usize>| k.and_then(|k| a.nhom.get(k)).filter(|k| n.ghim && k.ghim).map(|k| k.muc.clone());
        let (trai, phai) = (ke(i.checked_sub(1)), ke(Some(i + 1)));
        Some((n, exe, trai, phai))
    })
    .flatten() else {
        return;
    };
    let muc = if n.ghim { Some(n.muc.clone()) } else { ung_dung::mo_lai(&n.muc, &exe) };
    let dong = if n.cua_so.len() > 1 { format!("Đóng {} cửa sổ", n.cua_so.len()) } else { "Đóng".into() };
    let mut ds = Vec::new();
    if muc.is_some() {
        ds.push((1, if n.cua_so.is_empty() { "Mở" } else { "Mở cửa sổ mới" }, false));
    }
    if !n.cua_so.is_empty() {
        ds.push((2, &dong, false));
    }
    if muc.is_some() {
        ds.extend([(0, "", false), (3, if n.ghim { "Bỏ ghim khỏi taskbar" } else { "Ghim vào taskbar" }, false)]);
    }
    if trai.is_some() {
        ds.push((4, "Dời sang trái", false));
    }
    if phai.is_some() {
        ds.push((5, "Dời sang phải", false));
    }
    let muc = muc.unwrap_or(n.muc);
    match menu(h, &ds) {
        1 => ung_dung::mo_app(muc),
        2 => n.cua_so.into_iter().for_each(ung_dung::dong),
        3 => _ = app(|a| a.sua_ghim(|ds| menu_start::doi_ghim(ds, muc))),
        k @ (4 | 5) => {
            if let Some(ke) = if k == 4 { trai } else { phai } {
                app(|a| a.sua_ghim(|ds| ung_dung::doi_cho(ds, &muc, &ke)));
            }
        }
        _ => {}
    }
}

/// Danh sách app không đủ chỗ hiện trên thanh.
fn menu_them(h: HWND) {
    let Some((dau, ten)) = app(|a| {
        let dau = a.nut.iter().filter(|n| matches!(n.1, Nut::App(_))).count();
        (dau, a.nhom[dau..].iter().map(|n| a.ten_nhom(n)).collect::<Vec<_>>())
    }) else {
        return;
    };
    let ds: Vec<_> = ten.iter().enumerate().map(|(i, t)| (i + 1, t.as_str(), false)).collect();
    if let Some(i) = menu(h, &ds).checked_sub(1) {
        bam_app(h, dau + i);
    }
}

fn menu_thanh(h: HWND) {
    let Some((che, thuc, hen, quay)) = app(|a| (a.c.che_taskbar, a.thuc, a.vien.hen.is_some(), a.quay.is_some())) else { return };
    let mic = he_thong::mic(None);
    let mut ds = vec![(1, "Cài đặt", false), (5, "Chụp màn hình, quay video", false), (2, "Quản lý máy", false), (0, "", false)];
    if quay {
        ds.insert(0, (9, "Dừng quay video", false));
    }
    if let Some(tat) = mic {
        ds.push((6, "Tắt mic", tat));
    }
    ds.extend([(7, "Giữ máy thức", thuc), (8, "Tập trung 25 phút", hen), (0, "", false), (3, "Ẩn taskbar Windows", che), (4, "Thoát", false)]);
    match menu(h, &ds) {
        1 => _ = app(App::mo_cai_dat),
        2 => mo_quan_ly(),
        3 => _ = app(|a| a.doi(|c| c.che_taskbar = !c.che_taskbar)),
        4 => _ = unsafe { DestroyWindow(h) },
        5 => _ = unsafe { SetTimer(Some(h), HEN_CHUP, 300, None) },
        6 => _ = doi_mic(),
        7 => _ = app(App::doi_thuc),
        8 => _ = app(App::doi_hen),
        9 => {
            app(|a| {
                if let Some(q) = &a.quay {
                    q.dung();
                }
                a.xem_vien();
            });
        }
        _ => {}
    }
}

/// Đảo mic, trả về trạng thái mới: `Some(true)` là đang tắt.
fn doi_mic() -> Option<bool> {
    let tat = he_thong::mic(None).and_then(|t| he_thong::mic(Some(!t)));
    app(|a| match tat {
        Some(true) => a.nhan("Đã tắt mic", "Không app nào nghe được bạn", ""),
        Some(false) => a.nhan("Đã bật mic", "Các app nghe được bạn rồi", ""),
        None => a.nhan("Không đổi được mic", "Windows không cho đổi", ""),
    });
    tat
}

impl App {
    fn doi_thuc(&mut self) {
        let thuc = self.thuc;
        let co = if thuc { ES_CONTINUOUS } else { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED };
        if unsafe { SetThreadExecutionState(co) }.0 != 0 {
            self.thuc = !thuc;
            self.nhan(if thuc { "Máy sẽ ngủ như bình thường" } else { "Máy sẽ không tự ngủ" }, if thuc { "Theo cài đặt của Windows" } else { "Màn hình cũng luôn sáng" }, "");
        }
    }

    fn doi_hen(&mut self) {
        self.vien.hen = self.vien.hen.is_none().then(|| Instant::now() + Duration::from_secs(25 * 60));
        self.xem_vien();
    }
}

const CHUA_CHAY: isize = 1;
const BAN_CU: isize = 2;

/// Chạy tiến trình đo nhiệt độ. Có trục trặc thì báo bằng chính tin nhiệt độ, kèm mã.
fn do_nhiet(thanh: HWND) {
    let so = thanh.0 as isize;
    std::thread::spawn(move || {
        let bao = |ma| _ = unsafe { PostMessageW(Some(HWND(so as *mut _)), TIN_NHIET, WPARAM(0), LPARAM(ma)) };
        if quyen::chay(quyen::NHIET).is_err() {
            bao(CHUA_CHAY);
        } else if quyen::ban_cu() {
            bao(BAN_CU);
        }
    });
}

/// Bật hay tắt phần quyền admin. Windows hỏi ở luồng riêng, app không bị đứng.
fn doi_quyen(n: Chon) {
    if DANG_XIN.swap(true, Relaxed) {
        return;
    }
    let Some((thanh, c)) = app(|a| {
        a.loi = Some("Đang xin quyền admin…".into());
        a.ve_cai_dat();
        let mut c = a.c.clone();
        n.ap(&mut c);
        (a.thanh.0 as isize, c)
    }) else {
        return;
    };
    std::thread::spawn(move || {
        let kq = quyen::xin(&format!("dat {} {} {}", c.nhiet as u8, c.thay_win as u8, c.tim_admin as u8), true);
        *KQ_QUYEN.lock().unwrap() = Some((c, kq));
        DANG_XIN.store(false, Relaxed);
        gui(thanh, TIN_QUYEN);
    });
}

/// Trang quản lý máy: đã bật quyền admin thì mở bản đó, chưa thì mở bản thường.
fn mo_quan_ly() {
    unsafe {
        // Cho trang mới được ra trước, kể cả khi game đang ở trước.
        SendInput(&[INPUT::default()], size_of::<INPUT>() as i32);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    std::thread::spawn(|| {
        if quyen::ban_cai().exists() && quyen::chay(quyen::TRANG).is_ok() {
            return;
        }
        if let Err(e) = std::process::Command::new(quyen::ban_goc()).arg(quyen::TRANG).spawn() {
            unsafe { MessageBoxW(None, &HSTRING::from(format!("Không mở được thanh-rieng-may.exe: {e}")), w!("HM-taskbar"), MB_ICONWARNING) };
        }
    });
}

/// Giây tính từ 1970 ra giờ Việt Nam: chỉ giờ nếu trong hôm nay, còn không thì kèm ngày.
fn gio_ngay(giay: i64, nay: FILETIME) -> String {
    let v = (giay + 11_644_473_600) as u64 * 10_000_000;
    let (t, n) = (gio_viet_nam(FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 }), gio_viet_nam(nay));
    let gio = format!("{:02}:{:02}", t.wHour, t.wMinute);
    if (t.wDay, t.wMonth, t.wYear) == (n.wDay, n.wMonth, n.wYear) { gio } else { format!("{gio} ngày {:02}/{:02}", t.wDay, t.wMonth) }
}

fn chon_ai(c: &CaiDat) -> [bool; 4] {
    PHAN_AI.map(|p| c.hien(p))
}

/// Những AI đang bật, theo thứ tự trong cài đặt.
fn xep_ai(ds: &[han_muc::Ai], c: &CaiDat) -> Vec<han_muc::Ai> {
    c.ai.iter().filter(|p| c.hien(**p)).filter_map(|p| ds.iter().find(|a| PHAN_AI.iter().zip(han_muc::TEN).any(|(q, t)| q == p && t == a.ten)).cloned()).collect()
}

/// Tên và phần trăm còn lại để hiện trên thanh.
fn cot_ai(ds: &[han_muc::Ai]) -> Vec<thanh::Cot> {
    let cot = |a: &han_muc::Ai| {
        if a.muc.is_empty() {
            return ("DSeek", tien_gon(&a.tien), None, false);
        }
        let (ten, so, con, _) = thanh::cot_thanh((if a.ten == "Antigravity" { "Agy" } else { a.ten }, a.con_lai()));
        (ten, so, con, a.tuan_do())
    };
    ds.iter().map(cot).collect()
}

#[test]
fn ai_xep_theo_cai_dat() {
    let ai = |ten, dung: &[u32]| han_muc::Ai { ten, muc: dung.iter().map(|d| han_muc::Muc { ten: String::new(), dung: *d, lam_moi: 0 }).collect(), tien: "còn 1.44 CNY".into(), luc: 0 };
    let ds = vec![ai("Claude", &[75, 42]), ai("Antigravity", &[36, 41]), ai("DeepSeek", &[])];
    let xem = |c: &CaiDat| cot_ai(&xep_ai(&ds, c)).into_iter().map(|c| (c.0, c.2)).collect::<Vec<_>>();
    let mut c = CaiDat::default();
    assert_eq!(xem(&c), [("Claude", Some(25)), ("Agy", Some(59)), ("DSeek", None)], "Codex chua co so thi bo qua");
    c.bat_tat(Phan::Claude);
    assert_eq!(xem(&c), [("Agy", Some(59)), ("DSeek", None)]);
    c.bat_tat(Phan::Claude);
    assert_eq!(xem(&c), [("Agy", Some(59)), ("DSeek", None), ("Claude", Some(25))]);
}

/// "còn 8.15 CNY, 1.00 USD" thành "¥8.15" cho vừa thanh; đủ số thì xem ở gợi ý.
fn tien_gon(t: &str) -> String {
    let dau = t.trim_start_matches("còn ").split(", ").next().unwrap_or_default();
    match dau.split_once(' ') {
        Some((so, "CNY")) => format!("¥{so}"),
        Some((so, "USD")) => format!("${so}"),
        _ => dau.into(),
    }
}

#[test]
fn tien_vua_thanh() {
    assert_eq!(["còn 8.15 CNY, 1.00 USD", "còn 0.00 USD", "còn 5 VND"].map(tien_gon), ["¥8.15", "$0.00", "5 VND"]);
}

/// Giờ Việt Nam (UTC+7), dù Windows đang để múi giờ nào.
fn gio_viet_nam(f: FILETIME) -> SYSTEMTIME {
    let v = ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) + 7 * 3600 * 10_000_000;
    let mut t = SYSTEMTIME::default();
    let _ = unsafe { FileTimeToSystemTime(&FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 }, &mut t) };
    t
}

#[test]
fn gio_viet_nam_qua_ngay_moi() {
    // 31/12/2026 17:00:05 giờ quốc tế là 00:00:05 ngày 01/01/2027 ở Việt Nam.
    let v = (1_798_736_405u64 + 11_644_473_600) * 10_000_000;
    let t = gio_viet_nam(FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 });
    assert_eq!((t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond), (2027, 1, 1, 0, 0, 5));
    let nay = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
    assert_eq!([1_798_736_405 + 9 * 3600, 1_798_736_405 - 60].map(|g| gio_ngay(g, nay)), ["09:00", "23:59 ngày 31/12"]);
}

fn diem(l: LPARAM, ti_le: f32) -> (f32, f32) {
    (l.0 as i16 as f32 / ti_le, (l.0 >> 16) as i16 as f32 / ti_le)
}

/// Người dùng sang cửa sổ khác thì đóng bảng `h`. Nếu là vì chính app đang mở bảng khác thì lúc này chưa đóng được:
/// gửi lại tin cho mình để làm ngay sau đó, kẻo bảng cũ nằm lại bên cạnh bảng mới.
fn roi_di(h: HWND, wp: WPARAM, lp: LPARAM, dong: impl FnOnce(&mut App)) {
    // Dấu của tin gửi lại, để biết bảng này vừa được mở lên trước lần nữa thì thôi.
    const LAI: usize = 1 << 20;
    if wp.0 & LAI != 0 && unsafe { GetForegroundWindow() } == h {
        return;
    }
    if app(dong).is_none() {
        let _ = unsafe { PostMessageW(Some(h), WM_ACTIVATE, WPARAM(wp.0 | LAI), lp) };
    }
}

fn theo_doi_chuot(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    let _ = unsafe { TrackMouseEvent(&mut t) };
}

extern "system" fn tin_thanh(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let re = |a: &mut App, n: Option<Nut>| {
        if a.re != n {
            a.re = n;
            a.ve_thanh();
            a.hen_goi_y(n.is_some());
            a.chuyen_xem(matches!(n, Some(Nut::App(_))));
        }
    };
    match tin {
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_CAPTURECHANGED if ghim_khay::chuot(h, tin, lp) => {}
        TIN_SO | TIN_CHO => _ = app(App::moi_giay),
        TIN_KHAY => {
            app(|a| {
                let ma = |a: &App| a.ngoai.iter().map(|k| k.1.ma).collect::<Vec<_>>();
                let cu = ma(a);
                let moi = a.hinh_ngoai();
                // App vừa mở lại thì hình như cũ nhưng mã khác, vẽ lại để nhớ chỗ của mã mới.
                if moi != a.d.icon || ma(a) != cu {
                    a.d.icon = moi;
                    a.ve_thanh();
                }
                if unsafe { IsWindowVisible(a.khay) }.as_bool() {
                    a.ve_khay();
                }
            });
        }
        t if t == tin_vo() => {
            app(|a| a.mo.bao_luc = Some(Instant::now()));
            // Mở, đóng, sang cửa sổ khác, hay cửa sổ đang gọi. Các tin còn lại (đổi tên…) thì chờ nhịp mỗi giây.
            if [HSHELL_WINDOWCREATED, HSHELL_WINDOWDESTROYED, HSHELL_WINDOWACTIVATED, HSHELL_WINDOWACTIVATED | CO_CAO, GOI].contains(&(wp.0 as u32)) {
                app(|a| {
                    if wp.0 as u32 == GOI {
                        a.goi.insert(lp.0);
                    }
                    a.moi_giay();
                });
            }
        }
        TIN_BANG => {
            app(|a| {
                if a.bang.as_mut().is_some_and(Bang::vua_dong) {
                    let _ = a.doc_tb.send(thong_bao::Viec::Doc);
                }
            });
        }
        TIN_DOC => {
            app(|a| {
                if let Some(b) = &mut a.bang {
                    b.doc_xong(wp.0 as u32);
                }
                a.xem_vien();
                a.doc_lai_tin();
            });
        }
        TIN_CHUP => _ = app(App::mo_chup),
        TIN_QUAY => _ = app(App::quay_xong),
        TIN_CHO_VIEN => _ = app(App::xem_vien),
        TIN_CUON => {
            app(|a| {
                a.cuon = false;
                a.xem_vien();
            });
        }
        TIN_QUAN_LY => mo_quan_ly(),
        TIN_NHIET => {
            app(|a| match (wp.0, lp.0) {
                (0, ma) => {
                    a.loi_nhiet = Some(match ma {
                        0 => "Không đọc được nhiệt độ CPU: cần CPU Intel và driver PawnIO.",
                        CHUA_CHAY => "Chưa đo được nhiệt độ CPU. Hãy tắt rồi bật lại công tắc đo nhiệt độ.",
                        _ => "Phần đo nhiệt độ là bản cũ. Hãy tắt rồi bật lại công tắc để cập nhật.",
                    });
                    a.ve_cai_dat();
                }
                (t, _) => {
                    a.nhiet = Some((t as u32, Instant::now()));
                    lich_su::NHIET.store(t as u32, Relaxed);
                }
            });
        }
        TIN_QUYEN => {
            app(|a| {
                let Some((moi, kq)) = KQ_QUYEN.lock().unwrap().take() else { return };
                match kq {
                    Ok(()) => {
                        a.loi_nhiet = None;
                        a.doi(|c| (c.nhiet, c.thay_win, c.tim_admin) = (moi.nhiet, moi.thay_win, moi.tim_admin));
                        if moi.nhiet {
                            do_nhiet(h);
                        }
                    }
                    Err(e) => {
                        a.loi = Some(e);
                        a.ve_cai_dat();
                    }
                }
            });
        }
        WM_TIMER if wp.0 == HEN_CHUP => {
            let _ = unsafe { KillTimer(Some(h), HEN_CHUP) };
            app(App::mo_chup);
        }
        WM_TIMER if wp.0 == NHIP_THU => _ = app(App::ve_thu),
        WM_TIMER => _ = app(App::hien_goi_y),
        WM_MOUSEWHEEL => {
            // Tin này mang toạ độ màn hình.
            app(|a| {
                let (x, y) = diem(lp, 1.0);
                let n = tim(&a.nut, (x - a.vung.left as f32) / a.ti_le, (y - a.vung.top as f32) / a.ti_le);
                if matches!(n, Some(Nut::Loa | Nut::Gio)) {
                    re(a, n);
                    a.lan_am(wp);
                    a.hien_goi_y();
                }
            });
        }
        // Đang tắt máy: trả taskbar ngay để Windows nhớ đúng trạng thái cũ, và ghi nốt video đang quay.
        WM_ENDSESSION if wp.0 != 0 => {
            app(|a| {
                (a.che, a.bang, a.quay) = (None, None, None);
                a.cat_so();
            });
            ngoai_man::tra_het();
            lich_su::ghi_ra();
        }
        lich_su::TIN_GHI => lich_su::ghi_ra(),
        TIN_DAT_LAI => _ = app(App::dat_lai),
        TIN_MO_CAI_DAT => _ = app(App::mo_cai_dat),
        // Đổi độ phân giải thì vùng đang quay không còn đúng chỗ: dừng, giữ phần đã quay.
        WM_DISPLAYCHANGE if app(|a| a.quay.as_ref().map(Quay::dung)).flatten().is_some() => gui(h.0 as isize, TIN_DAT_LAI),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => _ = unsafe { PostMessageW(Some(h), TIN_DAT_LAI, WPARAM(0), LPARAM(0)) },
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                let (x, y) = diem(lp, a.ti_le);
                re(a, tim(&a.nut, x, y))
            });
            bam_icon(h, tin, lp);
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_RBUTTONDOWN | WM_LBUTTONDBLCLK => bam_icon(h, tin, lp),
        WM_LBUTTONUP => match app(|a| {
            let (x, y) = diem(lp, a.ti_le);
            tim(&a.nut, x, y)
        })
        .flatten()
        {
            Some(Nut::Icon(_)) => bam_icon(h, tin, lp),
            Some(Nut::App(i)) => {
                app(|a| {
                    a.hen_goi_y(false);
                    a.dong_xem();
                });
                bam_app(h, i as usize);
            }
            Some(Nut::Them) => menu_them(h),
            Some(Nut::Khay) => _ = app(App::mo_khay),
            Some(Nut::Kho) => _ = app(App::mo_kho),
            Some(n @ (Nut::Cpu | Nut::Gpu)) => _ = app(|a| a.mo_bang_may(n)),
            Some(Nut::Ai) => _ = app(|a| a.ai.send(han_muc::Tin::Hoi)),
            Some(Nut::Mang | Nut::Loa) => bam_phim(&[VK_LWIN, VK_A]),
            Some(Nut::Start) => {
                if app(|a| a.c.menu_start && { a.mo_start(); true }) != Some(true) {
                    bam_phim(&[VK_LWIN]);
                }
            }
            Some(Nut::Tim) => {
                if app(|a| a.c.menu_start && { a.mo_tim(); true }) != Some(true) {
                    bam_phim(&[VK_LWIN, VK_S]);
                }
            }
            Some(Nut::Gio | Nut::ThongBao) => bang_tin::mo(false),
            Some(Nut::Desktop) => bam_phim(&[VK_LWIN, VK_D]),
            Some(Nut::ThoiTiet) => chon_noi(h),
            Some(Nut::Nhac) => _ = app(App::bam_video),
            Some(n @ (Nut::Lui | Nut::Phat | Nut::Toi)) => _ = app(|a| a.nhac.send(match n { Nut::Lui => Lenh::Lui, Nut::Phat => Lenh::Phat, _ => Lenh::Toi })),
            None => {}
        },
        WM_RBUTTONUP => match app(|a| {
            let (x, y) = diem(lp, a.ti_le);
            tim(&a.nut, x, y)
        })
        .flatten()
        {
            Some(Nut::Icon(_)) => {
                app(|a| a.hen_goi_y(false));
                bam_icon(h, tin, lp);
            }
            Some(Nut::App(i)) => menu_app(h, i as usize),
            Some(Nut::Start) => bam_phim(&[VK_LWIN, VK_X]),
            _ => menu_thanh(h),
        },
        WM_DESTROY => {
            app(|a| {
                (a.che, a.bang) = (None, None);
                a.cat_so();
            });
            ngoai_man::tra_het();
            lich_su::ghi_ra();
            unsafe { PostQuitMessage(0) };
        }
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

/// Tin đổi cửa sổ có kèm bit này khi cửa sổ phủ kín màn hình; kèm với HSHELL_REDRAW là cửa sổ đang gọi.
const CO_CAO: u32 = 0x8000;
const GOI: u32 = HSHELL_REDRAW | CO_CAO;

/// Tin của Windows về cửa sổ mở, đóng, đổi (shell hook).
fn tin_vo() -> u32 {
    static MA: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MA.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

/// Chuyển tin chuột trên một icon khay, ở thanh hay trong khay, cho app của nó.
fn bam_icon(h: HWND, tin: u32, lp: LPARAM) {
    if let Some(k) = app(|a| a.icon_o(h, lp)).flatten() {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        khay::bam(k.ma, tin, p.x, p.y);
    }
}

extern "system" fn tin_bang_khay(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let re = |a: &mut App, n: Option<usize>| {
        if a.re_khay != n {
            a.re_khay = n;
            a.ve_khay();
            a.hen_goi_y(n.is_some());
        }
    };
    match tin {
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_CAPTURECHANGED if ghim_khay::chuot(h, tin, lp) => {}
        WM_MOUSEMOVE | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP => {
            theo_doi_chuot(h);
            app(|a| {
                let (x, y) = diem(lp, a.ti_le);
                re(a, tim(&a.nut_khay, x, y))
            });
            if tin == WM_RBUTTONUP {
                _ = app(|a| a.giu_khay = a.icon_o(h, lp).is_some());
            }
            bam_icon(h, tin, lp);
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => _ = unsafe { ShowWindow(h, SW_HIDE) },
        // Bấm ra ngoài thì đóng.
        // Lưới đang giữ mở sau khi chuột phải: đóng khi người dùng bấm ra ngoài lưới.
        // shortcut: dò nút chuột mỗi 120ms; nếu thấy trễ hay sót thì đổi sang hook chuột cấp thấp.
        WM_TIMER if wp.0 == GIU_KHAY => {
            if !unsafe { IsWindowVisible(h) }.as_bool() {
                let _ = unsafe { KillTimer(Some(h), GIU_KHAY) };
            } else {
                let xuong = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 };
                let (mut p, mut r) = (POINT::default(), RECT::default());
                unsafe {
                    let _ = GetCursorPos(&mut p);
                    let _ = GetWindowRect(h, &mut r);
                }
                if xuong && (p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom) {
                    unsafe {
                        let _ = KillTimer(Some(h), GIU_KHAY);
                        let _ = ShowWindow(h, SW_HIDE);
                    }
                    app(|a| {
                        a.re_khay = None;
                        a.hen_goi_y(false);
                    });
                }
            }
        }
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF != WA_INACTIVE => {
            let _ = unsafe { KillTimer(Some(h), GIU_KHAY) };
            _ = app(|a| a.giu_khay = false);
        }
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => {
            // Chuột phải vừa mở menu của app, app giành foreground: giữ lưới mở như taskbar Windows.
            if app(|a| std::mem::take(&mut a.giu_khay)) == Some(true) {
                let _ = unsafe { SetTimer(Some(h), GIU_KHAY, 120, None) };
            } else {
                let _ = unsafe { ShowWindow(h, SW_HIDE) };
                roi_di(h, wp, lp, |a| {
                    a.re_khay = None;
                    a.hen_goi_y(false);
                });
            }
        }
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn tin_vien(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let re = |a: &mut App, n: Option<vien::Nut>| {
        if a.vien.re != n {
            a.vien.re = n;
            a.xem_vien();
        }
    };
    let cho = |a: &mut App| {
        let (x, y) = diem(lp, a.ti_le);
        let x = x - a.vien.lech;
        tim(&a.vien.nut, x, y).map(|n| (n, x))
    };
    match tin {
        WM_TIMER => _ = app(App::xem_vien),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                let n = cho(a).map(|n| n.0);
                re(a, n)
            });
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_MOUSEWHEEL => _ = app(|a| a.lan_am(wp)),
        WM_LBUTTONUP => match app(|a| cho(a).map(|(n, x)| a.bam_vien(n, x))).flatten() {
            Some(Bam::App(ma)) => toi_app(&ma),
            Some(Bam::Tep(t)) => ung_dung::mo_app(t),
            Some(Bam::Lich) => bang_tin::mo(true),
            Some(Bam::Thoi) | None => {}
        },
        WM_RBUTTONUP => {
            if let Some(thanh) = app(|a| a.thanh) {
                menu_thanh(thanh);
            }
        }
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn tin_goi_y(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, tin, wp, lp) }
}

/// Một cửa sổ bất kỳ bắt đầu thu nhỏ: tự vẽ animation bay về nút của nó trên thanh.
extern "system" fn moc_thu_nho(_: HWINEVENTHOOK, su: u32, h: HWND, vat: i32, con: i32, _: u32, _: u32) {
    if su == EVENT_SYSTEM_MINIMIZESTART && vat == OBJID_WINDOW.0 && con == 0 {
        let _ = app(|a| a.bat_thu(h.0 as isize));
    }
}

fn dung(h: HWND, n: Chon) {
    match n {
        Chon::Dong => _ = unsafe { ShowWindow(h, SW_HIDE) },
        Chon::Noi => chon_noi(h),
        Chon::Trang(i) => {
            app(|a| {
                a.trang_cd = i;
                a.ve_cai_dat();
            });
        }
        Chon::Nhiet | Chon::ThayWin | Chon::TimAdmin => doi_quyen(n),
        Chon::TuChay => {
            app(|a| {
                let bat = !a.c.tu_chay;
                match quyen::dat_tu_chay(bat) {
                    Ok(()) => a.doi(|c| c.tu_chay = bat),
                    Err(e) => {
                        a.loi = Some(format!("Không đổi được mục khởi động cùng Windows: {}", e.message()));
                        a.ve_cai_dat();
                    }
                }
            });
        }
        _ => _ = app(|a| a.doi(|c| n.ap(c))),
    }
}

extern "system" fn tin_cai_dat(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let re = |a: &mut App, n: Option<Chon>| {
        if a.re_cd != n {
            a.re_cd = n;
            a.ve_cai_dat();
        }
    };
    match tin {
        WM_NCHITTEST => {
            let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p) };
            let nam = app(|a| {
                let (x, y) = (p.x as f32 / a.ti_le_cd, p.y as f32 / a.ti_le_cd);
                y < bang_cai_dat::DAU && tim(&a.nut_cd, x, y).is_none()
            });
            return LRESULT(if nam == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                let (x, y) = diem(lp, a.ti_le_cd);
                re(a, tim(&a.nut_cd, x, y))
            });
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_LBUTTONUP => {
            let n = app(|a| {
                a.phim = None;
                let (x, y) = diem(lp, a.ti_le_cd);
                tim(&a.nut_cd, x, y)
            });
            if let Some(n) = n.flatten() {
                dung(h, n);
            }
        }
        WM_KEYDOWN => {
            let lui = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let huong = match VIRTUAL_KEY(wp.0 as u16) {
                VK_TAB if lui => Huong::Truoc,
                VK_TAB | VK_RIGHT => Huong::Sau,
                VK_LEFT => Huong::Truoc,
                VK_UP => Huong::Len,
                VK_DOWN => Huong::Xuong,
                VK_ESCAPE => {
                    dung(h, Chon::Dong);
                    return LRESULT(0);
                }
                VK_RETURN | VK_SPACE => {
                    if let Some(n) = app(|a| a.phim).flatten() {
                        dung(h, n);
                    }
                    return LRESULT(0);
                }
                _ => return LRESULT(0),
            };
            app(|a| {
                a.phim = ve::di(&a.nut_cd, a.phim, huong);
                a.ve_cai_dat();
            });
        }
        WM_CLOSE => dung(h, Chon::Dong),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    unsafe {
        // Chỉ chạy một bản; mở lần nữa thì hiện trang Cài đặt của bản đang chạy.
        let _khoa = CreateMutexW(None, false, w!("ThanhRieng.MotBan"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            return PostMessageW(Some(FindWindowW(LOP_THANH, None)?), TIN_MO_CAI_DAT, WPARAM(0), LPARAM(0));
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None); // tắt mic và kéo thả file cần tới
        let may_nay: HINSTANCE = GetModuleHandleW(None)?.into();
        let khai = |lop: PCWSTR, tin: WNDPROC| RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: if [LOP_THANH, LOP_KHAY, LOP_PHU].contains(&lop) { CS_DBLCLKS } else { Default::default() }, lpfnWndProc: tin, hInstance: may_nay, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: LoadIconW(Some(may_nay), PCWSTR(1 as _)).unwrap_or_default(), lpszClassName: lop, ..Default::default() });
        let tao = |lop: PCWSTR, ten: PCWSTR, tin: WNDPROC, co: WINDOW_EX_STYLE| {
            khai(lop, tin);
            CreateWindowExW(WS_EX_LAYERED | co, lop, ten, WS_POPUP, 0, 0, 1, 1, None, None, Some(may_nay), None)
        };
        let thanh = tao(LOP_THANH, w!("HM-taskbar"), Some(tin_thanh), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;
        let cai_dat = tao(LOP_CAI_DAT, w!("Cài đặt HM-taskbar"), Some(tin_cai_dat), WS_EX_APPWINDOW)?;
        let bang_khay = tao(LOP_KHAY, w!("Icon trong khay"), Some(tin_bang_khay), WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;
        let goi_y = tao(LOP_GOI_Y, w!(""), Some(tin_goi_y), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
        let o_thu = tao(LOP_THU, w!(""), Some(tin_goi_y), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;

        let o_vien = tao(LOP_VIEN, w!("Viên thuốc"), Some(tin_vien), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;

        let phu = tao(LOP_PHU, w!("Chụp màn hình"), Some(chup::tin_phu), WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;
        let thanh_chup = tao(LOP_THANH_CHUP, w!("Thanh chụp"), Some(chup::tin_thanh_chup), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;
        khai(chup::LOP_GHIM, Some(chup::tin_ghim));
        let bang_may = tao(LOP_BANG_MAY, w!("Thông số máy"), Some(bang_may::tin_bang_may), WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;
        let o_kho = tao(LOP_KHO, w!("Clipboard và ảnh đã chụp"), Some(kho::tin_kho), WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;

        let o_start = tao(w!("ThanhRieng.Start"), w!("Menu Start"), Some(menu_start::tin_start), WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;
        let o_tin = tao(w!("ThanhRieng.Tin"), w!("Thông báo và lịch"), Some(bang_tin::tin_bang_tin), WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;
        let o_xem = tao(w!("ThanhRieng.Xem"), w!("Xem trước cửa sổ"), Some(xem_truoc::tin_xem), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;
        let o_video = tao(video_noi::LOP, w!("Video nổi"), Some(video_noi::tin_video), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;
        let nut_video = tao(w!("ThanhRieng.NutVideo"), w!("Tắt video nổi"), Some(video_noi::tin_nut_video), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;
        [thanh, o_vien, o_tin].into_iter().for_each(keo_tha::nhan_tep);

        ngoai_man::tra_het();
        let so = thanh.0 as isize;
        let bao = move || gui(so, TIN_SO);
        let c = CaiDat::doc();
        *ung_dung::RIENG.lock().unwrap() = c.ghim_thanh.clone();
        let mut a = App {
            v: Ve::mo()?,
            c,
            d: DuLieu::default(),
            thanh,
            cai_dat,
            vung: RECT::default(),
            ti_le: 1.0,
            ti_le_cd: 1.0,
            nut: Vec::new(),
            keo_ve: None,
            re: None,
            nut_cd: Vec::new(),
            re_cd: None,
            phim: None,
            trang_cd: 0,
            loi: None,
            an: false,
            phong: false,
            hoi_troi: thoi_tiet::chay(bao),
            che: None,
            mo: DangMo::default(),
            nhom: Vec::new(),
            goi: HashSet::new(),
            xin_hinh: HashMap::new(),
            viec: ung_dung::chay(bao),
            loa: he_thong::chay(bao),
            ai: han_muc::chay(bao),
            khay: bang_khay,
            icon: Vec::new(),
            nut_khay: Vec::new(),
            re_khay: None,
            giu_khay: false,
            ngoai: Vec::new(),
            keo: None,
            goi_y,
            o_thu,
            thu: None,
            cho_cua: HashMap::new(),
            vien: Vien::moi(o_vien),
            nhac: nhac::chay(bao),
            bang: None,
            doc_tb: thong_bao::chay(move |n| _ = PostMessageW(Some(HWND(so as *mut _)), TIN_DOC, WPARAM(n), LPARAM(0))),
            mo_luc: Instant::now(),
            phu,
            thanh_chup,
            chup: None,
            quay: None,
            cuon: false,
            thuc: false,
            moc: None,
            bang_may: BangMay::moi(bang_may),
            kho: Kho::moi(o_kho, thanh),
            start: menu_start::Start::moi(o_start),
            tin: bang_tin::Tin::moi(o_tin),
            xem: Xem::moi(o_xem),
            video: VideoNoi::moi(o_video, nut_video, vung_video::chay(bao)),
            so: SoTay::mo(std::env::current_exe().unwrap_or_default().with_file_name("so-tay.toml")),
            nhiet: None,
            loi_nhiet: None,
            cho_taskbar: false,
        };
        a.cho_taskbar = a.cho_explorer();
        a.dat_lai();
        a.hoi_noi();
        let _ = a.ai.send(han_muc::Tin::Chon(chon_ai(&a.c)));
        if a.c.nhiet {
            do_nhiet(thanh);
        }
        APP.set(Some(a));
        let _ = ShowWindow(thanh, SW_SHOWNOACTIVATE);
        let _ = RegisterShellHookWindow(thanh);
        // Nghe mọi cửa sổ bắt đầu thu nhỏ, để tự vẽ animation bay về nút (animation gốc đã tắt ở che.rs).
        let _ = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, None, Some(moc_thu_nho), 0, 0, WINEVENT_OUTOFCONTEXT);
        may::chay(bao);
        lich_su::chay();

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // Huỷ bộ vẽ ngay bây giờ. Để tới lúc Windows dọn luồng thì d3d10warp sập (0xC000000D).
        drop(APP.take());
        Ok(())
    }
}
