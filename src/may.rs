//! Đọc CPU, RAM, GPU, VRAM, nhiệt độ GPU và tốc độ mạng trên một luồng riêng.
//! Cách đọc GPU và mạng chuyển từ PixelPerch (MIT, Copyright Rover1218), VRAM thêm mới.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{FILETIME, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gpu {
    pub dung: u32,
    pub vram: u32,
    pub nhiet: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct So {
    pub cpu: u32,
    pub ram: u32,
    pub gpu: Option<Gpu>,
    /// Byte mỗi giây.
    pub xuong: f64,
    pub len: f64,
}

pub static SO: Mutex<Option<So>> = Mutex::new(None);
/// 60 giây gần nhất, cũ trước mới sau. Chỉ nằm trong RAM.
pub static LICH_SU: Mutex<VecDeque<So>> = Mutex::new(VecDeque::new());
pub const SO_GIAY: usize = 60;

/// GPU của từng tiến trình, chỉ tính khi có người cần.
pub static CAN_PID: AtomicBool = AtomicBool::new(false);
pub static GPU_PID: LazyLock<Mutex<HashMap<u32, f32>>> = LazyLock::new(Default::default);

/// Đọc mỗi giây (GPU hai giây một lần), xong thì gọi `bao`.
pub fn chay(bao: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let gpu = MayGpu::mo();
        let (mut cpu, mut mang, mut luc) = (gio_cpu(), byte_mang(), Instant::now());
        let mut so = So::default();
        for lan in 0u32.. {
            std::thread::sleep(toi_giay_sau(SystemTime::now()));
            let (c, m, giay) = (gio_cpu(), byte_mang(), luc.elapsed().as_secs_f64());
            luc = Instant::now();
            so.cpu = phan_tram_cpu(cpu, c);
            so.xuong = moi_giay(mang.0, m.0, giay);
            so.len = moi_giay(mang.1, m.1, giay);
            so.ram = ram();
            (cpu, mang) = (c, m);
            if lan % 2 == 0 {
                so.gpu = gpu.as_ref().map(MayGpu::doc);
            }
            *SO.lock().unwrap() = Some(so);
            let mut ls = LICH_SU.lock().unwrap();
            ls.push_back(so);
            if ls.len() > SO_GIAY {
                ls.pop_front();
            }
            drop(ls);
            bao();
        }
    });
}

/// Thức dậy ngay sau khi sang giây mới, để đồng hồ trên thanh không nhảy cóc giây nào.
fn toi_giay_sau(nay: SystemTime) -> Duration {
    let le = nay.duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_millis() as u64);
    Duration::from_millis(1010 - le + if le > 700 { 1000 } else { 0 })
}

/// (rảnh, tổng) tính bằng 100 ns.
fn gio_cpu() -> (u64, u64) {
    let (mut r, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    let _ = unsafe { GetSystemTimes(Some(&mut r), Some(&mut k), Some(&mut u)) };
    let v = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (v(r), v(k) + v(u)) // thời gian nhân đã gồm cả lúc rảnh
}

fn phan_tram_cpu(truoc: (u64, u64), nay: (u64, u64)) -> u32 {
    let tong = nay.1.saturating_sub(truoc.1);
    let ranh = nay.0.saturating_sub(truoc.0).min(tong);
    if tong == 0 { 0 } else { ((tong - ranh) as f64 * 100.0 / tong as f64).round() as u32 }
}

fn moi_giay(truoc: u64, nay: u64, giay: f64) -> f64 {
    if giay <= 0.0 || nay < truoc { 0.0 } else { (nay - truoc) as f64 / giay }
}

fn bo_nho() -> MEMORYSTATUSEX {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    m
}

fn ram() -> u32 {
    bo_nho().dwMemoryLoad
}

/// Byte RAM của cả máy.
pub fn ram_tong() -> u64 {
    bo_nho().ullTotalPhys.max(1)
}

/// Tổng byte đã nhận và đã gửi qua các card mạng thật.
fn byte_mang() -> (u64, u64) {
    const PHAN_CUNG: u8 = 1;
    const BO_LOC: u8 = 2;
    let mut bang: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut bang) }.is_err() || bang.is_null() {
        return (0, 0);
    }
    unsafe {
        let t = &*bang;
        let tong = std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize)
            .iter()
            .filter(|r| {
                let f = r.InterfaceAndOperStatusFlags._bitfield;
                r.OperStatus == IfOperStatusUp && f & PHAN_CUNG != 0 && f & BO_LOC == 0
            })
            .fold((0, 0), |(x, l), r| (x + r.InOctets, l + r.OutOctets));
        FreeMibTable(bang as *const c_void);
        tong
    }
}

/// Card đồ hoạ có bộ nhớ riêng lớn nhất, đọc cùng nguồn với Task Manager.
struct MayGpu {
    luid: LUID,
    ten_luid: String,
    vram_tong: f64,
    hoi: PDH_HQUERY,
    may: PDH_HCOUNTER,
    vram: PDH_HCOUNTER,
}

impl MayGpu {
    fn mo() -> Option<MayGpu> {
        let mut hoi = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut hoi) } != 0 {
            return None;
        }
        let them = |duong: PCWSTR| {
            let mut c = PDH_HCOUNTER::default();
            (unsafe { PdhAddEnglishCounterW(hoi, duong, 0, &mut c) } == 0).then_some(c)
        };
        let may = them(w!("\\GPU Engine(*)\\Utilization Percentage"))?;
        let vram = them(w!("\\GPU Adapter Memory(*)\\Dedicated Usage"))?;
        unsafe { PdhCollectQueryData(hoi) };
        // Màn hình ảo làm Windows liệt kê một card nhiều lần, chỉ một bản có số đo.
        let co_so = mang_dem(vram);
        let f: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        (0..16)
            .filter_map(|i| unsafe { f.EnumAdapters1(i).ok()?.GetDesc1().ok() })
            .map(|d| (d.DedicatedVideoMemory, d.AdapterLuid, format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart)))
            .filter(|(bo_nho, _, ten)| *bo_nho > 0 && co_so.iter().any(|(t, _)| t.contains(ten)))
            .max_by_key(|x| x.0)
            .map(|(bo_nho, luid, ten_luid)| MayGpu { luid, ten_luid, vram_tong: bo_nho as f64, hoi, may, vram })
    }

    fn doc(&self) -> Gpu {
        unsafe { PdhCollectQueryData(self.hoi) };
        let cua_card = |c| mang_dem(c).into_iter().filter(|(ten, _)| ten.contains(&self.ten_luid)).collect::<Vec<_>>();
        let vram: f64 = cua_card(self.vram).iter().map(|x| x.1).sum();
        let may = cua_card(self.may);
        if CAN_PID.load(Relaxed) {
            *GPU_PID.lock().unwrap() = theo_pid(&may);
        }
        Gpu { dung: may_ban_nhat(&may), vram: (vram * 100.0 / self.vram_tong).round().min(100.0) as u32, nhiet: nhiet_do_gpu(self.luid) }
    }
}

/// Như Task Manager: cộng mọi tiến trình theo từng bộ phận của card, lấy bộ phận bận nhất.
/// Tên có dạng `pid_1_luid_0x0_0x1_phys_0_eng_3_engtype_3D`.
fn may_ban_nhat(may: &[(String, f64)]) -> u32 {
    let mut tong: HashMap<&str, f64> = HashMap::new();
    for (ten, v) in may {
        if let Some(i) = ten.find("_phys_") {
            *tong.entry(&ten[i..]).or_default() += v;
        }
    }
    tong.into_values().fold(0.0, f64::max).round().min(100.0) as u32
}

/// Như Task Manager: mỗi tiến trình lấy bộ phận của card mà nó dùng nhiều nhất.
fn theo_pid(may: &[(String, f64)]) -> HashMap<u32, f32> {
    let mut ds: HashMap<u32, f32> = HashMap::new();
    for (ten, v) in may.iter().filter(|x| x.1 > 0.0) {
        if let Some(pid) = ten.strip_prefix("pid_").and_then(|t| t.split('_').next()?.parse().ok()) {
            let cu = ds.entry(pid).or_default();
            *cu = cu.max(*v as f32);
        }
    }
    ds
}

/// (tên, giá trị) của mọi mục trong một bộ đếm có dấu `*`.
fn mang_dem(c: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut co, mut so) = (0u32, 0u32);
    if unsafe { PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut co, &mut so, None) } != PDH_MORE_DATA || co == 0 {
        return Vec::new();
    }
    let mut o = vec![0u64; (co as usize).div_ceil(8)]; // u64 để mảng thẳng hàng 8 byte
    let muc = o.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if unsafe { PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut co, &mut so, Some(muc)) } != 0 {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(muc, so as usize) }
        .iter()
        .filter(|i| i.FmtValue.CStatus == 0)
        .map(|i| unsafe { (i.szName.to_string().unwrap_or_default().to_lowercase(), i.FmtValue.Anonymous.doubleValue) })
        .collect()
}

/// Nhiệt độ mà Task Manager hiện (d3dkmthk.h). Card không báo được thì trả về 0.
fn nhiet_do_gpu(luid: LUID) -> Option<u32> {
    #[repr(C)]
    struct Mo {
        luid: LUID,
        card: u32,
    }
    #[repr(C)]
    struct Hoi {
        card: u32,
        loai: u32,
        du_lieu: *mut c_void,
        co: u32,
    }
    /// D3DKMT_ADAPTER_PERFDATA
    #[repr(C)]
    #[derive(Default)]
    struct HieuNang {
        thu_tu: u32,
        bo_nho: [u64; 5],
        quat: u32,
        dien: u32,
        /// Phần mười độ C.
        nhiet: u32,
        trang_thai: u8,
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn D3DKMTOpenAdapterFromLuid(mo: *mut Mo) -> i32;
        fn D3DKMTQueryAdapterInfo(hoi: *const Hoi) -> i32;
        fn D3DKMTCloseAdapter(card: *const u32) -> i32;
    }
    const ADAPTER_PERF_DATA: u32 = 62;
    let mut mo = Mo { luid, card: 0 };
    let mut hn = HieuNang::default();
    let duoc = unsafe {
        if D3DKMTOpenAdapterFromLuid(&mut mo) < 0 {
            return None;
        }
        let hoi = Hoi { card: mo.card, loai: ADAPTER_PERF_DATA, du_lieu: (&raw mut hn).cast(), co: size_of::<HieuNang>() as u32 };
        let duoc = D3DKMTQueryAdapterInfo(&hoi) >= 0;
        D3DKMTCloseAdapter(&mo.card);
        duoc
    };
    (duoc && hn.nhiet > 0).then_some((hn.nhiet + 5) / 10)
}

/// "53 KB/s", "1,2 MB/s".
pub fn toc_do(b: f64) -> String {
    let kb = b / 1024.0;
    if kb < 999.5 { format!("{kb:.0} KB/s") } else if kb < 99.95 * 1024.0 { format!("{:.1} MB/s", kb / 1024.0).replace('.', ",") } else { format!("{:.0} MB/s", kb / 1024.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thuc_day_dung_nhip_giay() {
        for (le, cho) in [(0, 1010), (15, 995), (700, 310), (701, 1309), (999, 1011)] {
            assert_eq!(toi_giay_sau(UNIX_EPOCH + Duration::from_millis(5000 + le)).as_millis(), cho);
        }
    }

    #[test]
    fn toc_do_mang() {
        for (b, chu) in [(0.0, "0 KB/s"), (54_300.0, "53 KB/s"), (1_023_000.0, "999 KB/s"), (1_024_000.0, "1,0 MB/s"), (1_258_291.0, "1,2 MB/s"), (131_072_000.0, "125 MB/s")] {
            assert_eq!(toc_do(b), chu);
        }
        assert_eq!((moi_giay(100, 300, 2.0), moi_giay(300, 100, 1.0), moi_giay(0, 9, 0.0)), (100.0, 0.0, 0.0));
    }

    /// Máy có card rời đang nối màn hình thì VRAM không thể là 0.
    #[test]
    fn chon_dung_card_co_so_do() {
        if let Some(g) = MayGpu::mo() {
            assert!(g.doc().vram > 0, "{}", g.ten_luid);
        }
    }

    #[test]
    fn cpu_va_gpu() {
        assert_eq!((phan_tram_cpu((0, 0), (75, 100)), phan_tram_cpu((5, 5), (5, 5)), phan_tram_cpu((0, 0), (200, 100))), (25, 0, 0));
        let m = |t: &str, v| (t.to_string(), v);
        assert_eq!(may_ban_nhat(&[m("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3d", 10.0), m("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3d", 15.4), m("pid_2_luid_0x0_0x1_phys_0_eng_5_engtype_copy", 20.0)]), 25);
        assert_eq!(may_ban_nhat(&[]), 0);
        assert_eq!(theo_pid(&[m("pid_12_luid_0x0_phys_0_eng_0", 3.0), m("pid_12_luid_0x0_phys_0_eng_1", 9.0), m("pid_7_luid", 0.0), m("la", 5.0)]), HashMap::from([(12, 9.0)]));
    }
}
