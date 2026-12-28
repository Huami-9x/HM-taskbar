//! Mọi tiến trình đang chạy: CPU, RAM, ổ đĩa, mạng, gom theo app; và cách đóng chúng.
//! Đọc danh sách, tên app và cách đóng theo PixelPerch (MIT, Copyright Rover1218); ổ đĩa và mạng thêm mới.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Owned, PWSTR, w};

use crate::hinh::{Anh, tu_shell};

windows::core::link!("ntdll.dll" "system" fn NtQuerySystemInformation(lop: i32, o: *mut c_void, co: u32, can: *mut u32) -> i32);

/// Windows dùng lại số pid, nên phải kèm giờ tạo mới chắc là đúng tiến trình đó.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Id {
    pub pid: u32,
    pub tao: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoDo {
    /// Phần trăm cả máy.
    pub cpu: f32,
    pub gpu: f32,
    pub ram: u64,
    /// Byte mỗi giây, đọc cộng ghi.
    pub dia: f64,
    /// Byte mỗi giây, xuống cộng lên.
    pub mang: f64,
}

impl std::ops::AddAssign for SoDo {
    fn add_assign(&mut self, b: SoDo) {
        self.cpu += b.cpu;
        self.gpu = (self.gpu + b.gpu).min(100.0);
        self.ram += b.ram;
        self.dia += b.dia;
        self.mang += b.mang;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TienTrinh {
    pub id: Id,
    /// Tiến trình đã mở nó.
    pub cha: u32,
    pub so: SoDo,
}

/// Một app cùng mọi tiến trình của nó.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nhom {
    /// Đường dẫn file chạy viết thường; không đọc được thì là tên file.
    pub khoa: String,
    pub ten: String,
    pub file: String,
    pub duong: Option<String>,
    pub con: Vec<TienTrinh>,
    pub so: SoDo,
}

impl Nhom {
    pub fn id(&self) -> Vec<Id> {
        self.con.iter().map(|c| c.id).collect()
    }

    /// Phần lõi của Windows: đóng là treo máy hoặc văng ra màn hình khoá.
    pub fn giu(&self) -> bool {
        const LOI: [&str; 14] = ["system", "registry", "secure system", "memory compression", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe"];
        // Phần mềm lạ đặt tên giống Windows mà nằm chỗ khác thì vẫn tắt được.
        LOI.contains(&self.file.to_lowercase().as_str()) && self.duong.as_ref().is_none_or(|d| d.to_lowercase().contains(r"\windows\system32\"))
    }
}

/// App khác đã mở app này lên: "python" thì cần biết ai gọi nó.
#[allow(dead_code)] // chỉ trang quản lý máy dùng
pub fn ai_mo<'a>(ds: &'a [Nhom], n: &Nhom) -> Option<&'a Nhom> {
    n.con.iter().find_map(|c| {
        // Tiến trình mẹ tắt rồi thì số pid có thể đã sang tay kẻ khác, nên mẹ phải ra đời trước con.
        let me = ds.iter().find(|m| m.con.iter().any(|m| m.id.pid == c.cha && m.id.tao <= c.id.tao))?;
        (me.khoa != n.khoa).then_some(me)
    })
}

// ---- đọc ----

/// SYSTEM_PROCESS_INFORMATION. Sau nó là các luồng, rồi tới SYSTEM_PROCESS_INFORMATION_EXTENSION.
#[repr(C)]
struct Dau {
    ke: u32,
    luong: u32,
    ram_rieng: i64,
    _loi_trang: u64,
    _chu_ky: u64,
    tao: i64,
    nguoi: i64,
    nhan: i64,
    ten: UNICODE_STRING,
    _uu_tien: i64,
    pid: usize,
    cha: usize,
    _con_lai: [u64; 20],
}
const _: () = assert!(size_of::<Dau>() == 256 && std::mem::offset_of!(Dau, pid) == 80);
const CO_LUONG: usize = 80;
/// Vị trí trong phần nối thêm, tính theo số 8 byte: byte đã đọc, đã ghi, và byte mạng.
/// shortcut: số mạng của Windows ở đây thấp hơn thật chừng 1/5, đủ để biết app nào đang tải; muốn khớp từng byte phải theo dõi ETW bằng quyền admin.
const PHAN_THEM: [usize; 3] = [0, 1, 19];

struct Tho {
    id: Id,
    cha: u32,
    file: String,
    cpu: u64,
    ram: u64,
    dia: u64,
    mang: u64,
}

fn tach(o: &[u64], co: usize) -> Vec<Tho> {
    let goc = o.as_ptr() as *const u8;
    let (mut ds, mut cho) = (Vec::with_capacity(400), 0usize);
    while cho + size_of::<Dau>() <= co {
        let d = unsafe { &*(goc.add(cho) as *const Dau) };
        let them = cho + size_of::<Dau>() + d.luong as usize * CO_LUONG;
        let het = if d.ke == 0 { co } else { cho + d.ke as usize };
        // Bản Windows cũ không có phần nối thêm: ổ đĩa và mạng là 0.
        let doc = |i: usize| if them + (PHAN_THEM[2] + 1) * 8 <= het { unsafe { *(goc.add(them) as *const u64).add(PHAN_THEM[i]) } } else { 0 };
        if d.pid != 0 {
            let file = if d.ten.Buffer.is_null() { "System".into() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(d.ten.Buffer.0, d.ten.Length as usize / 2) }) };
            ds.push(Tho { id: Id { pid: d.pid as u32, tao: d.tao as u64 }, cha: d.cha as u32, file, cpu: (d.nguoi + d.nhan) as u64, ram: d.ram_rieng.max(0) as u64, dia: doc(0) + doc(1), mang: doc(2) });
        }
        if d.ke == 0 {
            break;
        }
        cho = het;
    }
    ds
}

/// Tính tốc độ từ hai lần đọc liền nhau.
#[derive(Default)]
pub struct Do {
    o: Vec<u64>,
    truoc: HashMap<Id, [u64; 3]>,
    luc: Option<Instant>,
    duong: HashMap<Id, Option<String>>,
    ten: HashMap<String, String>,
}

impl Do {
    fn tho(&mut self) -> Vec<Tho> {
        self.o.resize(self.o.len().max(128 * 1024), 0);
        loop {
            let mut can = 0u32;
            match unsafe { NtQuerySystemInformation(5, self.o.as_mut_ptr().cast(), (self.o.len() * 8) as u32, &mut can) } {
                0 => return tach(&self.o, can as usize),
                n if n == STATUS_INFO_LENGTH_MISMATCH.0 => self.o = vec![0; can as usize / 8 + 8192], // giữa hai lần hỏi có thể có tiến trình mới
                _ => return Vec::new(),
            }
        }
    }

    pub fn doc(&mut self, gpu: &HashMap<u32, f32>) -> Vec<Nhom> {
        let ds = self.tho();
        let giay = self.luc.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f64());
        let nhan = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64);
        let mut nhom: HashMap<String, Nhom> = HashMap::new();
        let mut nay = HashMap::with_capacity(ds.len());
        for t in ds {
            let so = [t.cpu, t.dia, t.mang];
            let cu = self.truoc.get(&t.id).copied().unwrap_or(so);
            let toc = |i: usize| if giay > 0.0 { so[i].saturating_sub(cu[i]) as f64 / giay } else { 0.0 };
            let so_do = SoDo { cpu: (toc(0) / 1e5 / nhan).min(100.0) as f32, gpu: gpu.get(&t.id.pid).copied().unwrap_or(0.0), ram: t.ram, dia: toc(1), mang: toc(2) };
            nay.insert(t.id, so);
            let duong = self.duong.entry(t.id).or_insert_with(|| exe_cua(t.id.pid)).clone();
            let khoa = duong.as_ref().unwrap_or(&t.file).to_lowercase();
            let n = nhom.entry(khoa.clone()).or_insert_with(|| {
                let ten = self.ten.entry(khoa.clone()).or_insert_with(|| duong.as_deref().and_then(mo_ta).unwrap_or_else(|| ten_gon(&t.file))).clone();
                Nhom { khoa, ten, file: t.file.clone(), duong, ..Default::default() }
            });
            n.so += so_do;
            n.con.push(TienTrinh { id: t.id, cha: t.cha, so: so_do });
        }
        self.duong.retain(|id, _| nay.contains_key(id));
        self.truoc = nay;
        nhom.into_values().collect()
    }
}

pub static NHOM: Mutex<Vec<Nhom>> = Mutex::new(Vec::new());

/// Đọc mỗi giây và gọi `bao` cho tới khi giá trị trả về bị bỏ đi. Mấy lần đầu nhanh hơn để bảng hiện số ngay.
pub fn theo_doi(bao: impl Fn() + Send + 'static) -> Sender<()> {
    let (gui, nhan) = channel::<()>();
    std::thread::spawn(move || {
        let mut d = Do::default();
        d.doc(&HashMap::new());
        for lan in 0u32.. {
            if nhan.recv_timeout(Duration::from_millis(if lan < 3 { 300 } else { 1000 })) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
            let ds = d.doc(&crate::may::GPU_PID.lock().unwrap());
            *NHOM.lock().unwrap() = ds;
            bao();
        }
    });
    gui
}

pub fn exe_cua(pid: u32) -> Option<String> {
    unsafe {
        let t = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let (mut o, mut n) = ([0u16; 1024], 1024u32);
        QueryFullProcessImageNameW(*t, PROCESS_NAME_WIN32, PWSTR(o.as_mut_ptr()), &mut n).ok()?;
        Some(String::from_utf16_lossy(&o[..n as usize]))
    }
}

fn ten_gon(file: &str) -> String {
    file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file).into()
}

/// Tên app ghi trong file chạy ("Google Chrome").
pub fn mo_ta(duong: &str) -> Option<String> {
    let p = HSTRING::from(duong);
    unsafe {
        let co = GetFileVersionInfoSizeW(&p, None);
        if co == 0 {
            return None;
        }
        let mut o = vec![0u8; co as usize];
        GetFileVersionInfoW(&p, None, co, o.as_mut_ptr().cast()).ok()?;
        let (khoi, mut cho, mut n) = (o.as_ptr() as *const c_void, std::ptr::null_mut(), 0u32);
        let tieng = if VerQueryValueW(khoi, w!("\\VarFileInfo\\Translation"), &mut cho, &mut n).as_bool() && n >= 4 {
            let c = std::slice::from_raw_parts(cho as *const u16, 2);
            format!("{:04x}{:04x}", c[0], c[1])
        } else {
            "040904b0".into()
        };
        if !VerQueryValueW(khoi, &HSTRING::from(format!("\\StringFileInfo\\{tieng}\\FileDescription")), &mut cho, &mut n).as_bool() || n == 0 {
            return None;
        }
        // Có app ghi sai độ dài, phần sau số 0 là rác.
        let chu = std::slice::from_raw_parts(cho as *const u16, n as usize).split(|c| *c == 0).next()?;
        Some(String::from_utf16_lossy(chu).trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// Biểu tượng của một file chạy. Lần đầu hỏi thì chưa có, một luồng riêng đi lấy và lần vẽ sau sẽ thấy.
pub fn hinh(duong: &str, canh: i32) -> Option<Arc<Anh>> {
    static HINH: LazyLock<Mutex<HashMap<String, Option<Arc<Anh>>>>> = LazyLock::new(Default::default);
    static XIN: LazyLock<Mutex<Sender<(String, i32)>>> = LazyLock::new(|| {
        let (gui, nhan) = channel::<(String, i32)>();
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            for (d, canh) in nhan {
                let a = tu_shell(&d, canh);
                HINH.lock().unwrap().insert(d, a);
            }
        });
        Mutex::new(gui)
    });
    let mut h = HINH.lock().unwrap();
    if let Some(a) = h.get(duong) {
        return a.clone();
    }
    h.insert(duong.into(), None);
    let _ = XIN.lock().unwrap().send((duong.into(), canh));
    None
}

/// "1,8 GB", "420 MB".
pub fn dung_luong(b: u64) -> String {
    let mb = b as f64 / 1048576.0;
    if mb < 999.5 { format!("{mb:.0} MB") } else { format!("{:.1} GB", mb / 1024.0).replace('.', ",") }
}

pub fn phan_tram(v: f32) -> String {
    if v < 0.05 { "0%".into() } else if v < 9.95 { format!("{v:.1}%").replace('.', ",") } else { format!("{v:.0}%") }
}

// ---- đóng ----

pub fn pid_cua(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}

/// Tiến trình chạy quyền admin: Windows không cho app thường gửi phím hay lệnh cho nó.
/// Có máy vẫn cho app thường tắt tiến trình admin, nên phải hỏi thẳng chứ không suy ra từ quyền tắt.
pub fn la_admin(pid: u32) -> bool {
    let tu_choi = |e: windows::core::Error| e.code() == ERROR_ACCESS_DENIED.to_hresult();
    match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => nang_quyen(*unsafe { Owned::new(h) }).unwrap_or_else(tu_choi),
        Err(e) => tu_choi(e),
    }
}

/// Tiến trình đã được nâng lên quyền admin chưa.
pub fn nang_quyen(h: HANDLE) -> windows::core::Result<bool> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(h, TOKEN_QUERY, &mut t)?;
        let t = Owned::new(t);
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0u32);
        GetTokenInformation(*t, TokenElevation, Some((&raw mut e).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut n)?;
        Ok(e.TokenIsElevated != 0)
    }
}

/// Chỉ mở nếu vẫn đúng là tiến trình đã thấy và nó còn chạy.
fn mo(id: Id, quyen: PROCESS_ACCESS_RIGHTS) -> Option<Owned<HANDLE>> {
    const CON_CHAY: u32 = 259;
    unsafe {
        let h = Owned::new(OpenProcess(quyen | PROCESS_QUERY_LIMITED_INFORMATION, false, id.pid).ok()?);
        let (mut tao, mut b, mut c, mut d, mut ma) = Default::default();
        GetProcessTimes(*h, &mut tao, &mut b, &mut c, &mut d).ok()?;
        GetExitCodeProcess(*h, &mut ma).ok()?;
        (((tao.dwHighDateTime as u64) << 32 | tao.dwLowDateTime as u64) == id.tao && ma == CON_CHAY).then_some(h)
    }
}

pub fn con_chay(ds: &[Id]) -> bool {
    ds.iter().any(|id| mo(*id, Default::default()).is_some())
}

/// Như bấm nút X trên mọi cửa sổ của app: app vẫn hỏi lưu được. Trả về số cửa sổ đã gửi.
pub fn xin_dong(ds: &[Id]) -> usize {
    extern "system" fn xem(h: HWND, l: LPARAM) -> BOOL {
        let (pid, n) = unsafe { &mut *(l.0 as *mut (HashSet<u32>, usize)) };
        if unsafe { IsWindowVisible(h) }.as_bool() && pid.contains(&pid_cua(h)) && unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok() {
            *n += 1;
        }
        BOOL(1)
    }
    let mut t = (ds.iter().filter(|id| mo(**id, Default::default()).is_some()).map(|id| id.pid).collect::<HashSet<_>>(), 0usize);
    let _ = unsafe { EnumWindows(Some(xem), LPARAM(&raw mut t as isize)) };
    t.1
}

/// Tắt ngay, trả về số tiến trình không tắt được. Tiến trình mà Windows coi là sống còn thì không đụng tới.
pub fn ket_thuc(ds: &[Id]) -> usize {
    ds.iter()
        .filter(|id| {
            let Some(h) = mo(**id, PROCESS_TERMINATE) else { return con_chay(&[**id]) };
            let mut song_con = BOOL(1);
            unsafe { IsProcessCritical(*h, &mut song_con).is_err() || song_con.as_bool() || TerminateProcess(*h, 1).is_err() }
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn id_cua(d: &mut Do, pid: u32) -> Option<Id> {
        d.tho().into_iter().find(|t| t.id.pid == pid).map(|t| t.id)
    }

    /// Chính tiến trình test này phải có mặt, đúng tên, và một luồng chạy hết sức là một nhân.
    #[test]
    fn thay_chinh_minh() {
        let mut d = Do::default();
        assert!(d.doc(&HashMap::new()).iter().all(|n| n.so.cpu == 0.0 && n.so.dia == 0.0), "lan dau chua co toc do");
        let t = Instant::now();
        let mut x = 1u64;
        while t.elapsed() < Duration::from_millis(400) {
            x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
        }
        let pid = std::process::id();
        let ds = d.doc(&HashMap::from([(pid, 7.0)]));
        let toi = ds.iter().find(|n| n.con.iter().any(|c| c.id.pid == pid)).unwrap();
        let mot = 100.0 / std::thread::available_parallelism().unwrap().get() as f32;
        let so = toi.con.iter().find(|c| c.id.pid == pid).unwrap().so;
        assert!(so.cpu > mot * 0.5 && so.cpu < mot * 8.0, "{so:?}, mot nhan la {mot}%");
        assert!(so.ram > 1 << 20 && so.gpu == 7.0, "{so:?}");
        assert!(ai_mo(&ds, toi).is_some_and(|m| m.khoa != toi.khoa), "co app mo test nay len");
        assert_eq!(toi.duong.as_ref().unwrap().to_lowercase(), std::env::current_exe().unwrap().to_string_lossy().to_lowercase());
        assert!(!toi.giu() && ds.iter().filter(|n| n.giu()).count() >= 5, "phai nhan ra phan loi cua Windows");
        assert!(ds.iter().map(|n| n.so.cpu).sum::<f32>() <= 105.0);
        assert!(ds.iter().any(|n| n.so.mang > 0.0) || ds.iter().any(|n| n.so.dia > 0.0) || ds.len() > 20);
    }

    /// Chỉ tắt đúng tiến trình đã thấy: cùng pid mà khác giờ tạo thì không đụng.
    #[test]
    fn dong_dung_tien_trinh() {
        let mut p = Command::new("ping.exe").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let id = id_cua(&mut Do::default(), p.id()).unwrap();
        let khac = Id { tao: id.tao + 1, ..id };
        assert!(con_chay(&[id]) && !con_chay(&[khac]) && !la_admin(id.pid));
        assert!(la_admin(4), "System thi app thuong khong hoi duoc");
        assert_eq!((ket_thuc(&[khac]), xin_dong(&[id])), (0, 0));
        assert!(con_chay(&[id]), "khac gio tao thi khong duoc tat");
        assert_eq!(ket_thuc(&[id]), 0);
        p.wait().unwrap();
        assert!(!con_chay(&[id]) && ket_thuc(&[id]) == 0);
    }

    #[test]
    fn dung_luong_va_ten() {
        assert_eq!([0, 440_401_920, 1_047_000_000, 1_932_735_283].map(dung_luong), ["0 MB", "420 MB", "998 MB", "1,8 GB"]);
        assert_eq!([0.0, 0.04, 0.3, 9.94, 9.96, 13.4].map(phan_tram), ["0%", "0%", "0,3%", "9,9%", "10%", "13%"]);
        assert_eq!([ten_gon("a.exe"), ten_gon("Registry")], ["a", "Registry"]);
        assert!(mo_ta(r"C:\Windows\explorer.exe").is_some() && mo_ta(r"C:\khong-co.exe").is_none());
    }

    /// Đọc một lượt mất bao lâu trên máy này.
    #[test]
    #[ignore]
    fn do_thoi_gian() {
        let mut d = Do::default();
        for _ in 0..4 {
            let t = Instant::now();
            let ds = d.doc(&HashMap::new());
            println!("{} app, {} tien trinh, {:?}", ds.len(), ds.iter().map(|n| n.con.len()).sum::<usize>(), t.elapsed());
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}
