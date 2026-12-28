//! Khay icon: một cửa sổ `Shell_TrayWnd` đứng trước của Windows để nhận icon app gửi, giữ một bản
//! rồi chuyển tiếp nguyên vẹn, nên taskbar Windows luôn có đủ icon khi được trả về.
//! Theo PixelPerch (MIT, Copyright Rover1218), rút gọn.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::hinh::{self, Anh};
use crate::taskbar::cua_windows;
use crate::tien_trinh::exe_cua;
use crate::ung_dung::{la_admin, pid_cua};

const CHU_KY: u32 = 0x3475_3423;
/// Loại dữ liệu trong WM_COPYDATA: icon, và câu hỏi "icon của tôi nằm đâu".
const GUI_ICON: usize = 1;
const HOI_CHO: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ma {
    Guid(u128),
    CuaSo(u32, u32),
}

/// Một lệnh `Shell_NotifyIcon`, dạng 32 bit dù app là 64 bit.
#[derive(Clone, Debug, PartialEq)]
struct Lenh {
    viec: u32,
    co: u32,
    h: u32,
    uid: u32,
    tin: u32,
    icon: u32,
    ten: String,
    an: u32,
    an_mat_na: u32,
    ban: u32,
    ma: Ma,
}

#[derive(Clone, Debug)]
pub struct Icon {
    pub ma: Ma,
    pub ten: String,
    pub hinh: Option<Arc<Anh>>,
    h: u32,
    uid: u32,
    /// Tin mà app muốn nhận khi icon được bấm; 0 là chưa biết.
    tin: u32,
    ban: u32,
    an: bool,
    /// Lấy từ taskbar Windows, app chưa tự gửi.
    nhan: bool,
}

impl Icon {
    /// Dấu nhận ra icon này cả khi app mở lại: mã riêng app đặt cho nó, hoặc tên file chạy kèm số của icon.
    pub fn khoa(&self) -> String {
        match self.ma {
            Ma::Guid(g) => format!("{g:032x}"),
            Ma::CuaSo(h, uid) => format!("{}|{uid}", exe_cua(pid_cua(cua(h))).unwrap_or_default().rsplit('\\').next().unwrap_or_default().to_lowercase()),
        }
    }
}

static KHO: Mutex<Vec<Icon>> = Mutex::new(Vec::new());
/// Chỗ nút "^" trên màn hình: app hỏi icon nằm đâu thì trả lời chỗ này.
pub static NUT_KHAY: Mutex<RECT> = Mutex::new(RECT { left: 0, top: 0, right: 0, bottom: 0 });
/// Icon đã kéo ra thanh thì có chỗ riêng.
pub static CHO: Mutex<Vec<(Ma, RECT)>> = Mutex::new(Vec::new());
static BAO: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

fn bao() {
    if let Some(b) = BAO.get() {
        b();
    }
}

fn cua(h: u32) -> HWND {
    HWND(h as i32 as isize as *mut _)
}

// ---- đọc lệnh và giữ danh sách ----

fn so(o: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(o.get(i..i + 4)?.try_into().ok()?))
}

fn guid(o: &[u8], i: usize) -> Option<u128> {
    Some(u128::from_le_bytes(o.get(i..i + 16)?.try_into().ok()?)).filter(|g| *g != 0)
}

fn doc_lenh(o: &[u8]) -> Option<Lenh> {
    if so(o, 0)? != CHU_KY {
        return None;
    }
    let than = o.get(8..)?;
    // Chỉ tin phần mà cả kích thước app khai lẫn dữ liệu thật đều có.
    let than = &than[..than.len().min(so(than, 0)? as usize)];
    let muc = |i| so(than, i).unwrap_or(0);
    let (co, h, uid) = (muc(12), muc(4), muc(8));
    let ten: Vec<u16> = than.get(24..).unwrap_or_default().chunks_exact(2).take(128).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    let g = if co & 0x20 != 0 { guid(than, 936) } else { None };
    Some(Lenh { viec: so(o, 4)?, co, h, uid, tin: muc(16), icon: muc(20), ten: String::from_utf16_lossy(&ten), an: muc(280), an_mat_na: muc(284), ban: muc(800), ma: g.map_or(Ma::CuaSo(h, uid), Ma::Guid) })
}

/// Làm theo một lệnh như taskbar Windows: (có nhận không, danh sách có đổi không).
fn ap(kho: &mut Vec<Icon>, l: &Lenh, hinh: Option<Arc<Anh>>) -> (bool, bool) {
    let i = kho.iter().position(|k| k.ma == l.ma);
    match (l.viec, i) {
        (0, None) => {
            kho.push(sua(Icon { ma: l.ma, ten: String::new(), hinh: None, h: l.h, uid: l.uid, tin: 0, ban: 0, an: false, nhan: false }, l, hinh));
            (true, true)
        }
        // App gửi lại icon mà ta đã lấy từ Windows: từ giờ tin lời app.
        (0, Some(i)) if kho[i].nhan => {
            kho[i] = sua(Icon { nhan: false, ban: 0, ..kho[i].clone() }, l, hinh);
            (true, true)
        }
        (1, Some(i)) => {
            kho[i] = sua(kho[i].clone(), l, hinh);
            (true, true)
        }
        (2, Some(i)) => {
            kho.remove(i);
            (true, true)
        }
        (3, _) => (true, false),
        (4, Some(i)) => {
            kho[i].ban = l.ban;
            (true, false)
        }
        _ => (false, false),
    }
}

/// Chỉ đổi những phần mà lệnh có mang theo.
fn sua(mut k: Icon, l: &Lenh, hinh: Option<Arc<Anh>>) -> Icon {
    if matches!(l.ma, Ma::Guid(_)) && l.h != 0 {
        (k.h, k.uid) = (l.h, l.uid);
    }
    if l.co & 1 != 0 {
        k.tin = l.tin;
    }
    // Không chép được hình mới thì giữ hình cũ, còn hơn để trống.
    if l.co & 2 != 0 && (hinh.is_some() || l.icon == 0) {
        k.hinh = hinh;
    }
    if l.co & 4 != 0 {
        k.ten = l.ten.clone();
    }
    if l.co & 8 != 0 && l.an_mat_na & 1 != 0 {
        k.an = l.an & 1 != 0;
    }
    k
}

/// Loa, mạng và pin của chính Windows: thanh đã có nút riêng.
fn cua_he_thong(ma: Ma) -> bool {
    matches!(ma, Ma::Guid(g) if g >> 32 == 0x9c5b_7db6_1ce4_c182_4229_23e3 && matches!(g as u32, 0x7820_ae73 | 0x7820_ae74 | 0x7820_ae75 | 0x7820_ae83))
}

/// Những icon đang hiện.
pub fn hien() -> Vec<Icon> {
    KHO.lock().unwrap().iter().filter(|k| !k.an && !cua_he_thong(k.ma)).cloned().collect()
}

// ---- cửa sổ nhận icon ----

/// Buông ra thì cửa sổ nhận icon đóng lại, app lại gửi thẳng cho Windows.
pub struct Khay {
    h: HWND,
    dung: Arc<AtomicBool>,
    luong: Option<JoinHandle<()>>,
}

static DUNG: AtomicBool = AtomicBool::new(false);

impl Khay {
    pub fn mo(b: impl Fn() + Send + Sync + 'static) -> Option<Khay> {
        let _ = BAO.set(Box::new(b));
        DUNG.store(false, Ordering::SeqCst);
        let (gui, nhan) = channel();
        let luong = std::thread::spawn(move || {
            let h = tao_cua_so();
            let _ = gui.send(h.as_ref().map_or(0, |h| h.0 as isize));
            if h.is_none() {
                return;
            }
            let mut m = MSG::default();
            while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
                unsafe { DispatchMessageW(&m) };
            }
        });
        let h = nhan.recv().ok().filter(|h| *h != 0)?;
        let k = Khay { h: HWND(h as *mut _), dung: Default::default(), luong: Some(luong) };
        k.dung_truoc();
        // App nghe tin này thì gửi lại icon, như lúc Explorer khởi động lại.
        let _ = unsafe { PostMessageW(Some(HWND_BROADCAST), tao_lai(), WPARAM(0), LPARAM(0)) };
        let dung = k.dung.clone();
        std::thread::spawn(move || tim_icon_thieu(&dung));
        Some(k)
    }

    /// App gửi icon cho `Shell_TrayWnd` đứng đầu, nên cửa sổ này phải đứng trước của Windows.
    pub fn dung_truoc(&self) {
        unsafe {
            if FindWindowW(w!("Shell_TrayWnd"), None).ok() != Some(self.h) {
                let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            // App bỏ hoặc trả cửa sổ của nó khỏi taskbar thì dò theo dấu này để tới Windows.
            let ten = w!("TaskbandHWND");
            if let Some(w) = cua_windows()
                && let day = GetPropW(w, ten)
                && !day.is_invalid()
                && GetPropW(self.h, ten) != day
            {
                let _ = SetPropW(self.h, ten, Some(day));
            }
        }
    }

    /// Lùi ra sau taskbar Windows trong lúc chạy `f`, để `f` hỏi thẳng Explorer.
    pub fn nhuong<R>(&self, f: impl FnOnce() -> R) -> R {
        let _ = unsafe { SetWindowPos(self.h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        let r = f();
        self.dung_truoc();
        r
    }

    /// App khác tìm `Shell_TrayWnd` để biết taskbar nằm đâu.
    pub fn dat_cho(&self, r: RECT) {
        let _ = unsafe { SetWindowPos(self.h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}

impl Drop for Khay {
    fn drop(&mut self) {
        self.dung.store(true, Ordering::SeqCst);
        DUNG.store(true, Ordering::SeqCst);
        let _ = unsafe { PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(l) = self.luong.take() {
            let _ = l.join();
        }
        KHO.lock().unwrap().clear();
    }
}

fn tao_lai() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

fn tao_cua_so() -> Option<HWND> {
    extern "system" fn tron(h: HWND, t: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, t, wp, lp) }
    }
    unsafe {
        let may: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let lop = |ten: PCWSTR, tin: WNDPROC| RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: tin, hInstance: may, lpszClassName: ten, ..Default::default() });
        lop(w!("Shell_TrayWnd"), Some(tin_khay));
        lop(w!("TrayNotifyWnd"), Some(tron));
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(may), None).ok()?;
        // Vài app tìm khung con này bên trong.
        let _ = CreateWindowExW(Default::default(), w!("TrayNotifyWnd"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(may), None);
        Some(h)
    }
}

extern "system" fn tin_khay(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match tin {
        WM_COPYDATA if lp.0 != 0 => nhan_du_lieu(wp, lp),
        // Chỉ đóng khi chính app này bảo đóng.
        WM_CLOSE => {
            if DUNG.load(Ordering::SeqCst) {
                let _ = unsafe { DestroyWindow(h) };
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = unsafe { RemovePropW(h, w!("TaskbandHWND")) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // Tin riêng của Explorer thì chuyển cho nó. Từ 0xC000 là tin phát chung, tự tới Explorer.
        t if t == WM_COMMAND || (WM_USER..0xC000).contains(&t) => {
            if unsafe { InSendMessage() }.as_bool() {
                return chuyen(t, wp, lp);
            }
            if let Some(w) = cua_windows() {
                let _ = unsafe { PostMessageW(Some(w), t, wp, lp) };
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
}

fn chuyen(tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut dap = 0usize;
    if let Some(w) = cua_windows() {
        unsafe { SendMessageTimeoutW(w, tin, wp, lp, SMTO_ABORTIFHUNG, 2000, Some(&mut dap)) };
    }
    LRESULT(dap as isize)
}

fn nhan_du_lieu(wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Windows bảo đảm con trỏ này sống trong suốt lúc xử lý WM_COPYDATA.
    let goi = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    let o = if goi.lpData.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(goi.lpData as *const u8, goi.cbData as usize) } };
    match goi.dwData {
        GUI_ICON => {
            let Some(l) = doc_lenh(o) else { return chuyen(WM_COPYDATA, wp, lp) };
            // Chép hình ngay: app có thể huỷ icon của nó liền sau đó.
            let hinh = if l.co & 2 != 0 && l.icon != 0 { hinh::tu_icon_nguyen(HICON(l.icon as i32 as isize as *mut _)) } else { None };
            let (mut nhan, mut doi) = ap(&mut KHO.lock().unwrap(), &l, hinh.clone());
            let dap = chuyen(WM_COPYDATA, wp, lp);
            if !nhan && l.viec == 1 && dap.0 != 0 {
                // Windows biết icon này mà ta chưa: app chỉ gửi phần thay đổi, coi như mới thêm.
                (nhan, doi) = ap(&mut KHO.lock().unwrap(), &Lenh { viec: 0, ..l }, hinh);
            }
            if doi {
                bao();
            }
            LRESULT(nhan as isize)
        }
        HOI_CHO => {
            let (Some(hoi), Some(h), Some(uid)) = (so(o, 4), so(o, 16), so(o, 20)) else { return LRESULT(0) };
            let ma = guid(o, 24).map_or(Ma::CuaSo(h, uid), Ma::Guid);
            if !KHO.lock().unwrap().iter().any(|k| k.ma == ma) {
                return LRESULT(0);
            }
            let r = CHO.lock().unwrap().iter().find(|c| c.0 == ma).map_or(*NUT_KHAY.lock().unwrap(), |c| c.1);
            let (x, y) = if hoi == 1 { (r.left, r.top) } else { (r.right - r.left, r.bottom - r.top) };
            LRESULT((x & 0xFFFF | y << 16) as isize)
        }
        _ => chuyen(WM_COPYDATA, wp, lp),
    }
}

// ---- icon mà chỉ taskbar Windows đang giữ ----

/// App chạy quyền admin không nghe được lời gọi gửi lại icon, nên hỏi Explorer từng icon một.
fn tim_icon_thieu(dung: &AtomicBool) {
    for cho in [3u64, 5, 15].into_iter().chain(std::iter::repeat(30)) {
        for _ in 0..cho * 4 {
            std::thread::sleep(Duration::from_millis(250));
            if dung.load(Ordering::SeqCst) {
                return;
            }
        }
        let Some(ex) = cua_windows() else { continue };
        let truoc = KHO.lock().unwrap().iter().map(|k| (k.ma, k.h, k.uid, k.nhan)).collect::<Vec<_>>();
        // Bỏ icon của app đã tắt ngang, và icon Explorer đã tự bỏ.
        let bo: Vec<Ma> = truoc.iter().filter(|(ma, h, uid, nhan)| *h != 0 && !unsafe { IsWindow(Some(cua(*h))) }.as_bool() || *nhan && con_giu(ex, *ma, *h, *uid) == Some(false)).map(|k| k.0).collect();
        let them = con_thieu(ex, &truoc.iter().map(|k| k.0).collect::<Vec<_>>());
        if dung.load(Ordering::SeqCst) || bo.is_empty() && them.is_empty() {
            continue;
        }
        let cam: Vec<u32> = them.iter().filter(|k| k.tin == 0).map(|k| k.h).collect();
        {
            let mut kho = KHO.lock().unwrap();
            kho.retain(|k| !bo.contains(&k.ma));
            for k in them {
                if !kho.iter().any(|c| c.ma == k.ma) {
                    kho.push(k);
                }
            }
        }
        goi_lai(&cam);
        bao();
    }
}

/// Explorer có đang giữ icon này không; None là nó không trả lời.
fn con_giu(ex: HWND, ma: Ma, h: u32, uid: u32) -> Option<bool> {
    let (dau, g) = match ma {
        Ma::Guid(g) => ([CHU_KY, 2, 32, 0, 0, 0], g),
        Ma::CuaSo(..) => ([CHU_KY, 2, 32, 0, h, uid], 0),
    };
    let mut o: Vec<u8> = dau.iter().flat_map(|v| v.to_le_bytes()).collect();
    o.extend(g.to_le_bytes());
    let goi = COPYDATASTRUCT { dwData: HOI_CHO, cbData: o.len() as u32, lpData: o.as_ptr() as *mut _ };
    let mut dap = 0usize;
    let gui = unsafe { SendMessageTimeoutW(ex, WM_COPYDATA, WPARAM(h as usize), LPARAM(&raw const goi as isize), SMTO_ABORTIFHUNG, 500, Some(&mut dap)) };
    (gui.0 != 0).then_some(dap != 0)
}

fn con_thieu(ex: HWND, co: &[Ma]) -> Vec<Icon> {
    let ten = ten_tien_trinh();
    let cs: Vec<(u32, u32)> = moi_cua_so();
    let mut ra: Vec<Icon> = Vec::new();
    for s in nho_cua_windows() {
        let dung = |ma: Ma, ra: &[Icon]| !co.contains(&ma) && !ra.iter().any(|k| k.ma == ma) && !cua_he_thong(ma);
        let Some(uid) = s.uid else {
            if let Some(ma) = s.guid.map(Ma::Guid).filter(|m| dung(*m, &ra))
                && con_giu(ex, ma, 0, 0) == Some(true)
            {
                ra.push(s.icon(ma, 0, 0, 0));
            }
            continue;
        };
        for (h, pid) in cs.iter().filter(|(_, p)| ten.get(p).is_some_and(|t| *t == s.exe)) {
            let ma = Ma::CuaSo(*h, uid);
            if dung(ma, &ra) && con_giu(ex, ma, *h, uid) == Some(true) {
                let tin = if la_admin(*pid) { tin_admin_cho_qua(*h, uid) } else { 0 };
                ra.push(s.icon(ma, *h, uid, tin));
            }
        }
    }
    ra
}

/// App admin chỉ mở đúng một tin cho app thường gửi vào: tin bấm icon của nó.
fn tin_admin_cho_qua(h: u32, uid: u32) -> u32 {
    let mut mo = (WM_USER..0xC000).filter(|t| unsafe { PostMessageW(Some(cua(h)), *t, WPARAM(uid as usize), LPARAM(WM_MOUSEMOVE as isize)) }.is_ok());
    match (mo.next(), mo.next()) {
        (Some(t), None) => t,
        _ => 0,
    }
}

/// Bảo các app này gửi lại icon. Cửa sổ nghe tin thường không phải cửa sổ giữ icon, nên gửi cho mọi cửa sổ của app.
fn goi_lai(hs: &[u32]) {
    let ex = cua_windows().map_or(0, pid_cua);
    let pid: Vec<u32> = hs.iter().map(|h| pid_cua(cua(*h))).filter(|p| *p != 0 && *p != ex).collect();
    if !pid.is_empty() {
        for (h, _) in moi_cua_so().into_iter().filter(|(_, p)| pid.contains(p)) {
            let _ = unsafe { PostMessageW(Some(cua(h)), tao_lai(), WPARAM(0), LPARAM(0)) };
        }
    }
}

fn moi_cua_so() -> Vec<(u32, u32)> {
    let mut ra = Vec::new();
    for cha in [None, Some(HWND_MESSAGE)] {
        let mut sau = None;
        while let Ok(h) = unsafe { FindWindowExW(cha, sau, None, None) } {
            ra.push((h.0 as usize as u32, pid_cua(h)));
            sau = Some(h);
        }
    }
    ra
}

/// Tên file chạy viết thường của mọi tiến trình, kể cả của app admin.
fn ten_tien_trinh() -> HashMap<u32, String> {
    let mut ra = HashMap::new();
    unsafe {
        let Ok(a) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return ra };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut con = Process32FirstW(a, &mut p).is_ok();
        while con {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            ra.insert(p.th32ProcessID, String::from_utf16_lossy(&p.szExeFile[..n]).to_lowercase());
            con = Process32NextW(a, &mut p).is_ok();
        }
        let _ = CloseHandle(a);
    }
    ra
}

/// Một icon mà Windows nhớ trong `HKCU\Control Panel\NotifyIconSettings`.
struct Nho {
    khoa: HSTRING,
    guid: Option<u128>,
    uid: Option<u32>,
    exe: String,
}

impl Nho {
    fn icon(&self, ma: Ma, h: u32, uid: u32, tin: u32) -> Icon {
        let hinh = doc_reg(&self.khoa, w!("IconSnapshot"), RRF_RT_REG_BINARY).and_then(|p| hinh::tu_png(&p, 32));
        let ten = chu_reg(&self.khoa, w!("InitialTooltip")).unwrap_or_default();
        // Không biết app dùng bản mấy; bản 3 thì app nhận đủ mọi tin nó có thể chờ.
        Icon { ma, ten, hinh, h, uid, tin, ban: 3, an: false, nhan: true }
    }
}

fn nho_cua_windows() -> Vec<Nho> {
    const GOC: PCWSTR = w!(r"Control Panel\NotifyIconSettings");
    let mut ra = Vec::new();
    unsafe {
        let mut goc = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, GOC, None, KEY_READ, &mut goc).is_err() {
            return ra;
        }
        for i in 0.. {
            let (mut o, mut n) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(goc, i, Some(PWSTR(o.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let khoa = HSTRING::from(format!("{}\\{}", GOC.display(), String::from_utf16_lossy(&o[..n as usize])));
            let exe = chu_reg(&khoa, w!("ExecutablePath")).unwrap_or_default().rsplit('\\').next().unwrap_or_default().to_lowercase();
            let uid = doc_reg(&khoa, w!("UID"), RRF_RT_REG_DWORD).and_then(|b| so(&b, 0));
            let guid = chu_reg(&khoa, w!("IconGuid")).and_then(|t| guid_tu_chu(&t)).or_else(|| guid(&doc_reg(&khoa, w!("IconGuid"), RRF_RT_REG_BINARY)?, 0));
            ra.push(Nho { khoa, guid, uid, exe });
        }
        let _ = RegCloseKey(goc);
    }
    ra
}

fn doc_reg(khoa: &HSTRING, ten: PCWSTR, loai: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut n = 0u32;
    let doc = |o: Option<*mut core::ffi::c_void>, n: &mut u32| unsafe { RegGetValueW(HKEY_CURRENT_USER, khoa, ten, loai, None, o, Some(n)) }.is_ok();
    if !doc(None, &mut n) || n == 0 {
        return None;
    }
    let mut o = vec![0u8; n as usize];
    doc(Some(o.as_mut_ptr().cast()), &mut n).then(|| {
        o.truncate(n as usize);
        o
    })
}

fn chu_reg(khoa: &HSTRING, ten: PCWSTR) -> Option<String> {
    let o: Vec<u16> = doc_reg(khoa, ten, RRF_RT_REG_SZ)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    Some(String::from_utf16_lossy(&o)).filter(|s| !s.is_empty())
}

/// `{xxxxxxxx-xxxx-…}` thành 16 byte theo thứ tự trong bộ nhớ, như lệnh của app mang theo.
fn guid_tu_chu(t: &str) -> Option<u128> {
    let hex: String = t.trim_matches(['{', '}', ' ']).split('-').collect();
    let mut b = u128::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 32)?.to_be_bytes();
    b[0..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    Some(u128::from_le_bytes(b)).filter(|g| *g != 0)
}

// ---- bấm icon ----

/// Tin gửi cho app khi có một tin chuột trên icon, theo đúng cách taskbar Windows gửi.
fn tin_bam(ban: u32, uid: u32, chuot: u32, x: i32, y: i32) -> Vec<(usize, isize)> {
    let them = match chuot {
        WM_LBUTTONUP if ban >= 3 => Some(0x400), // NIN_SELECT
        WM_RBUTTONUP if ban >= 3 => Some(WM_CONTEXTMENU),
        _ => None,
    };
    let diem = (x as u16 as usize) | (y as u16 as usize) << 16;
    std::iter::once(chuot).chain(them).map(|t| if ban >= 4 { (diem, (t | (uid & 0xFFFF) << 16) as i32 as isize) } else { (uid as usize, t as isize) }).collect()
}

/// Chuyển tin chuột trên một icon cho app của nó. Trả về false khi chưa biết gửi vào đâu.
pub fn bam(ma: Ma, chuot: u32, x: i32, y: i32) -> bool {
    let Some(k) = KHO.lock().unwrap().iter().find(|k| k.ma == ma).cloned() else { return false };
    if k.tin == 0 || k.h == 0 {
        return false;
    }
    // Để app đưa được menu hay cửa sổ của nó lên trước.
    let _ = unsafe { AllowSetForegroundWindow(pid_cua(cua(k.h))) };
    tin_bam(k.ban, k.uid, chuot, x, y).into_iter().all(|(w, l)| unsafe { PostMessageW(Some(cua(k.h)), k.tin, WPARAM(w), LPARAM(l)) }.is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goi(viec: u32, co: u32, h: u32, uid: u32, sua: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        let mut o = vec![0u8; 8 + 956];
        for (i, v) in [(0, CHU_KY), (4, viec), (8, 956), (12, h), (16, uid), (20, co), (24, 0x500 + uid), (28, 0)] {
            o[i..i + 4].copy_from_slice(&v.to_le_bytes());
        }
        sua(&mut o);
        o
    }

    #[test]
    fn doc_dung_lenh_va_khong_doc_qua_cuoi() {
        let o = goi(0, 0x25, 7, 9, |o| {
            for (i, c) in "Đang chạy".encode_utf16().enumerate() {
                o[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
            }
            o[944..960].copy_from_slice(&5u128.to_le_bytes());
        });
        let l = doc_lenh(&o).unwrap();
        assert_eq!((l.h, l.uid, l.tin, l.ten.as_str(), l.ma), (7, 9, 0x509, "Đang chạy", Ma::Guid(5)));
        // App cũ khai cấu trúc ngắn: không có GUID.
        assert_eq!(doc_lenh(&o[..200]).unwrap().ma, Ma::CuaSo(7, 9));
        for n in 0..o.len() {
            let _ = doc_lenh(&o[..n]);
        }
        assert!(doc_lenh(&[1; 400]).is_none());
        let doi: Vec<u8> = goi(0, 1, 1, 1, |o| o[8..12].copy_from_slice(&u32::MAX.to_le_bytes()));
        assert!(doc_lenh(&doi).is_some());
    }

    #[test]
    fn giu_icon_nhu_windows() {
        let l = |viec, co, uid| doc_lenh(&goi(viec, co, 1, uid, |_| {})).unwrap();
        let mut k = Vec::new();
        assert_eq!(ap(&mut k, &l(1, 1, 1), None), (false, false), "chua them thi chua sua duoc");
        assert_eq!(ap(&mut k, &l(0, 1, 1), None), (true, true));
        assert_eq!(ap(&mut k, &l(0, 1, 1), None), (false, false), "them hai lan");
        assert_eq!(ap(&mut k, &l(0, 1, 2), None), (true, true));
        assert_eq!(ap(&mut k, &Lenh { ban: 4, ..l(4, 0, 1) }, None), (true, false));
        ap(&mut k, &Lenh { an: 1, an_mat_na: 1, ..l(1, 8, 2) }, None);
        assert_eq!((k[0].ban, k[0].tin, k[1].an, k[1].tin), (4, 0x501, true, 0x502));
        assert_eq!(ap(&mut k, &l(2, 0, 1), None), (true, true));
        assert_eq!(k.len(), 1);
        k[0].nhan = true;
        assert_eq!(ap(&mut k, &l(0, 1, 2), None), (true, true), "app gui lai icon da nhan ho");
        assert!(!k[0].nhan);
    }

    #[test]
    fn tin_bam_theo_ban() {
        assert_eq!(tin_bam(0, 5, WM_LBUTTONUP, 10, 20), [(5, WM_LBUTTONUP as isize)]);
        assert_eq!(tin_bam(3, 5, WM_RBUTTONUP, 10, 20), [(5, WM_RBUTTONUP as isize), (5, WM_CONTEXTMENU as isize)]);
        assert_eq!(tin_bam(4, 5, WM_LBUTTONUP, -3, 20), [(20 << 16 | 0xFFFD, 5 << 16 | WM_LBUTTONUP as isize), (20 << 16 | 0xFFFD, 5 << 16 | 0x400)]);
        assert_eq!(tin_bam(4, 5, WM_MOUSEMOVE, 0, 0).len(), 1);
    }

    #[test]
    fn guid_dang_chu() {
        assert_eq!(guid_tu_chu("{7820ae73-23e3-4229-82c1-e41cb67d5b9c}"), Some(0x9c5b_7db6_1ce4_c182_4229_23e3_7820_ae73));
        assert!(cua_he_thong(Ma::Guid(guid_tu_chu("{7820ae73-23e3-4229-82c1-e41cb67d5b9c}").unwrap())));
        assert_eq!((guid_tu_chu("{x}"), guid_tu_chu("")), (None, None));
    }

    /// In ra icon mà Explorer đang giữ: cargo test khay_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn khay_that() {
        let t = std::time::Instant::now();
        let ds = con_thieu(cua_windows().unwrap(), &[]);
        println!("{} icon trong khay, tim het {:?}; Windows nho {} icon", ds.len(), t.elapsed(), nho_cua_windows().len());
        for k in ds {
            println!("khay: hinh={:?} tin={:#x} admin={} {:?} {:?}", k.hinh.map(|h| h.canh), k.tin, k.h != 0 && la_admin(pid_cua(cua(k.h))), k.ma, k.ten);
        }
    }
}
