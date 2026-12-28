//! Độ sáng màn hình, Wi-Fi, Bluetooth, ánh sáng đêm và Không làm phiền của Windows.
//! Chỉ đọc khi bảng mở ra. Cách làm theo PixelPerch (MIT, Copyright Rover1218), phần này viết mới.

use std::ffi::c_void;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{GUID, HRESULT, IUnknown, PCWSTR, PWSTR, interface, w};

/// Đọc hay đổi xong, xem lại `MAY`.
pub const TIN_DK: u32 = WM_APP + 22;

/// `None` là máy không có, hay chưa đọc (`xong` là đã đọc hết).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct May {
    pub xong: bool,
    /// Phần trăm.
    pub sang: Option<u32>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub dem: Option<bool>,
    pub phien: Option<bool>,
}

pub static MAY: Mutex<May> = Mutex::new(May { xong: false, sang: None, wifi: None, bluetooth: None, dem: None, phien: None });

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lenh {
    Xem,
    Sang(u32),
    Wifi(bool),
    Bluetooth(bool),
    Dem(bool),
    Phien(bool),
}

static LUONG: LazyLock<Sender<(Lenh, isize)>> = LazyLock::new(|| {
    let (gui, nhan) = channel();
    std::thread::spawn(move || chay(nhan));
    gui
});

/// Làm ở luồng riêng, xong thì báo `h` bằng `TIN_DK`.
pub fn lam(l: Lenh, h: HWND) {
    let _ = LUONG.send((l, h.0 as isize));
}

/// Kéo thanh độ sáng gửi tới liên tục, mà mỗi lần đổi qua dây màn hình mất vài chục mili giây: chỉ làm lần cuối.
fn gon(ds: Vec<Lenh>) -> Vec<Lenh> {
    let cuoi = ds.iter().rposition(|l| matches!(l, Lenh::Sang(_)));
    ds.into_iter().enumerate().filter(|(i, l)| !matches!(l, Lenh::Sang(_)) || Some(*i) == cuoi).map(|x| x.1).collect()
}

fn chay(nhan: Receiver<(Lenh, isize)>) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    while let Ok((dau, h)) = nhan.recv() {
        let bao = || _ = unsafe { PostMessageW(Some(HWND(h as *mut c_void)), TIN_DK, WPARAM(0), LPARAM(0)) };
        for l in gon(std::iter::once(dau).chain(nhan.try_iter().map(|x| x.0)).collect()) {
            let dat = |f: &dyn Fn(&mut May)| f(&mut MAY.lock().unwrap());
            match l {
                Lenh::Xem => {
                    let (wifi, bluetooth) = song(None);
                    let (dem, phien) = (doc_dem().and_then(|b| tach(&b)).map(|d| d.bat), phien(None));
                    dat(&|m| (m.wifi, m.bluetooth, m.dem, m.phien) = (wifi, bluetooth, dem, phien));
                    bao();
                    let (truoc, sang) = (MAY.lock().unwrap().sang, sang(None));
                    // Người dùng vừa kéo thanh độ sáng trong lúc đang hỏi màn hình thì giữ số của họ.
                    dat(&|m| (m.sang, m.xong) = (if m.sang == truoc { sang } else { m.sang }, true));
                }
                Lenh::Sang(v) => _ = sang(Some(v)),
                Lenh::Wifi(b) | Lenh::Bluetooth(b) => {
                    let (wifi, bluetooth) = song(Some((if matches!(l, Lenh::Wifi(_)) { RadioKind::WiFi } else { RadioKind::Bluetooth }, b)));
                    dat(&|m| (m.wifi, m.bluetooth) = (wifi.or(m.wifi), bluetooth.or(m.bluetooth)));
                }
                Lenh::Dem(b) => {
                    let dem = dat_dem(b);
                    dat(&|m| m.dem = dem);
                }
                Lenh::Phien(b) => {
                    let p = phien(Some(b));
                    dat(&|m| m.phien = p.or(m.phien));
                }
            }
            bao();
        }
    }
}

/// Độ sáng màn hình chính, qua dây tín hiệu (DDC/CI): mã 0x10 là độ sáng.
// shortcut: màn hình liền của laptop phải đi đường khác (WMI), máy của người dùng là máy bàn.
fn sang(dat: Option<u32>) -> Option<u32> {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut so = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut so).ok()?;
        let mut ds = vec![PHYSICAL_MONITOR::default(); so as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut ds).ok()?;
        let h = ds.first().map(|p| p.hPhysicalMonitor);
        // Màn hình hay lỡ nhịp một lần, nhất là vừa sáng lại.
        let thu = |f: &dyn Fn() -> i32| f() != 0 || { std::thread::sleep(Duration::from_millis(60)); f() != 0 };
        let kq = h.and_then(|h| {
            let (mut nay, mut het) = (0, 0);
            let (n, t) = (&raw mut nay, &raw mut het);
            if !thu(&|| GetVCPFeatureAndVCPFeatureReply(h, 0x10, None, n, Some(t))) || het == 0 {
                return None;
            }
            match dat {
                Some(v) => thu(&|| SetVCPFeature(h, 0x10, (v.min(100) * het + 50) / 100)).then_some(v),
                None => Some((nay * 100 + het / 2) / het),
            }
        });
        let _ = DestroyPhysicalMonitors(&ds);
        kq
    }
}

/// Bật tắt nếu có `dat`, rồi trả về Wi-Fi và Bluetooth đang bật hay không.
fn song(dat: Option<(RadioKind, bool)>) -> (Option<bool>, Option<bool>) {
    let doc = || -> windows::core::Result<_> {
        Radio::RequestAccessAsync()?.join()?;
        let mut kq = (None, None);
        for r in Radio::GetRadiosAsync()?.join()? {
            // Một cái hỏng thì cái kia vẫn phải dùng được.
            let Ok(loai) = r.Kind() else { continue };
            if let Some((_, bat)) = dat.filter(|d| d.0 == loai) {
                let _ = r.SetStateAsync(if bat { RadioState::On } else { RadioState::Off }).and_then(|v| v.join());
            }
            let Ok(nay) = r.State() else { continue };
            let o = match loai {
                RadioKind::WiFi => &mut kq.0,
                RadioKind::Bluetooth => &mut kq.1,
                _ => continue,
            };
            *o = Some(o.unwrap_or(false) || nay == RadioState::On);
        }
        Ok(kq)
    };
    doc().unwrap_or_default()
}

/// Bộ quản lý Không làm phiền của Windows, không có trong tài liệu.
#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait ICaiDatYen: IUnknown {
    fn doc(&self, p: *mut PWSTR) -> HRESULT;
    fn dat(&self, p: PCWSTR) -> HRESULT;
}

fn phien(dat: Option<bool>) -> Option<bool> {
    unsafe {
        let q: ICaiDatYen = CoCreateInstance(&GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf), None, CLSCTX_LOCAL_SERVER).ok()?;
        if let Some(b) = dat {
            q.dat(if b { w!("Microsoft.QuietHoursProfile.PriorityOnly") } else { w!("Microsoft.QuietHoursProfile.Unrestricted") }).ok().ok()?;
        }
        let mut p = PWSTR::null();
        q.doc(&mut p).ok().ok()?;
        let t = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        t.ok().filter(|t| !t.is_empty()).map(|t| !t.ends_with(".Unrestricted"))
    }
}

const DEM: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate");

fn doc_dem() -> Option<Vec<u8>> {
    let (mut b, mut n) = (vec![0u8; 512], 512u32);
    (unsafe { RegGetValueW(HKEY_CURRENT_USER, DEM, w!("Data"), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) } == ERROR_SUCCESS).then(|| {
        b.truncate(n as usize);
        b
    })
}

/// Trạng thái ánh sáng đêm Windows lưu trong registry, theo khuôn chưa có tài liệu nên phải khớp từng byte mới dám sửa.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dem {
    bat: bool,
    /// Giây tính từ 1970 của lần đổi cuối.
    giay: u64,
}

const DAU: &[u8] = &[0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A];
const TRONG: &[u8] = &[0x43, 0x42, 0x01, 0x00];
const NGUOI_DUNG: &[u8] = &[0xD0, 0x0A, 0x02];

/// Đọc một số viết kiểu mỗi byte 7 bit.
fn so7(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0;
    for i in 0..10 {
        let (d, con) = b.split_first()?;
        *b = con;
        v |= ((d & 0x7F) as u64) << (7 * i);
        if d & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn viet7(ra: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        ra.push(v as u8 | 0x80);
        v >>= 7;
    }
    ra.push(v as u8);
}

fn tach(b: &[u8]) -> Option<Dem> {
    let b = b.strip_prefix(DAU)?;
    // Chưa bật lần nào.
    if b == [0x2A, 0, 0, 0] {
        return Some(Dem { bat: false, giay: 0 });
    }
    let mut b = b.strip_prefix(&[0x06])?;
    let giay = so7(&mut b)?;
    b = b.strip_prefix(&[0x2A, 0x2B, 0x0E])?;
    let dai = so7(&mut b)? as usize;
    let (trong, duoi) = b.split_at_checked(dai)?;
    let mut t = trong.strip_prefix(TRONG)?;
    let bat = t.starts_with(&[0x10, 0x00]);
    if bat {
        t = &t[2..];
    }
    t = t.strip_prefix(NGUOI_DUNG).unwrap_or(t).strip_prefix(&[0xC6, 0x14])?;
    so7(&mut t)?;
    (t == [0] && duoi == [0, 0, 0]).then_some(Dem { bat, giay })
}

fn ghep(d: Dem) -> Vec<u8> {
    let mut t = TRONG.to_vec();
    if d.bat {
        t.extend([0x10, 0x00]);
    }
    t.extend(NGUOI_DUNG);
    t.extend([0xC6, 0x14]);
    viet7(&mut t, (d.giay + 11_644_473_600) * 10_000_000);
    t.push(0);
    let mut ra = [DAU, &[0x06]].concat();
    viet7(&mut ra, d.giay);
    ra.extend([0x2A, 0x2B, 0x0E]);
    viet7(&mut ra, t.len() as u64);
    ra.extend(t);
    ra.extend([0, 0, 0]);
    ra
}

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtUpdateWnfStateData(ten: *const u64, chu: *const c_void, dai: u32, loai: *const c_void, pham_vi: *const c_void, moc: u32, kiem: u32) -> i32;
}

fn dat_dem(bat: bool) -> Option<bool> {
    let cu = tach(&doc_dem()?)?;
    if cu.bat != bat {
        let nay = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        // Windows bỏ qua trạng thái không mới hơn cái đang có.
        let b = ghep(Dem { bat, giay: nay.max(cu.giay + 1) });
        if unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, DEM, w!("Data"), REG_BINARY.0, Some(b.as_ptr().cast()), b.len() as u32) } != ERROR_SUCCESS {
            return Some(cu.bat);
        }
        // Gọi Windows xem lại chỗ vừa ghi.
        unsafe { NtUpdateWnfStateData(&0x1282_0D3A_A3BC_0875, std::ptr::null(), 0, std::ptr::null(), std::ptr::null(), 0, 0) };
    }
    Some(tach(&doc_dem()?)?.bat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn khuon_anh_sang_dem() {
        let doi = |t: &str| (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).unwrap()).collect::<Vec<_>>();
        // Lấy từ máy thật, lúc đang tắt.
        let that = doi("434201000A0201002A06B8AEB2D9062A2B0E1343420100D00A02C614A6F795A6A5EBE4EE0100000000");
        let d = tach(&that).unwrap();
        assert!(!d.bat && d.giay > 1_700_000_000, "{d:?}");
        assert_eq!(ghep(d).len(), that.len());
        for d in [Dem { bat: true, giay: 1_798_430_000 }, Dem { bat: false, giay: 1 }] {
            assert_eq!(tach(&ghep(d)), Some(d));
        }
        assert_eq!(tach(&doi("434201000A0201002A2A000000")), Some(Dem { bat: false, giay: 0 }));
        for i in [3, 12, 20, that.len() - 1] {
            assert_eq!(tach(&that[..i]), None, "thieu duoi");
        }
        let mut la = that.clone();
        la[19] = 0x99;
        assert_eq!(tach(&la), None, "khuon la thi khong dung toi");
    }

    #[test]
    fn keo_do_sang_chi_lam_lan_cuoi() {
        use Lenh::*;
        assert_eq!(gon(vec![Sang(1), Wifi(true), Sang(2), Sang(3), Xem]), [Wifi(true), Sang(3), Xem]);
    }

    /// Chỉ đọc trên máy thật: cargo test dieu_khien::tests::doc_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn doc_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        println!("sang {:?}, song {:?}, dem {:?}, phien {:?}", sang(None), song(None), doc_dem().and_then(|b| tach(&b)), phien(None));
    }

    /// Đổi thật rồi trả lại như cũ, mỗi thứ chừng một giây: cargo test dieu_khien::tests::doi_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn doi_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let nghi = || std::thread::sleep(Duration::from_millis(1200));
        if let Some(v) = sang(None) {
            let kq = (sang(Some(v.saturating_sub(20))), { nghi(); sang(None) }, sang(Some(v)), { nghi(); sang(None) });
            println!("sang {v}: {kq:?}");
        }
        if let Some(b) = phien(None) {
            println!("phien {b}: {:?} {:?}", phien(Some(!b)), { nghi(); phien(Some(b)) });
        }
        if let Some(b) = doc_dem().and_then(|b| tach(&b)).map(|d| d.bat) {
            println!("dem {b}: {:?} {:?}", dat_dem(!b), { nghi(); dat_dem(b) });
        }
        // Wi-Fi thì được, Bluetooth thì không: có thể đang dùng tai nghe hay chuột không dây.
        if let Some(false) = song(None).0 {
            println!("wifi dang tat: {:?} {:?}", song(Some((RadioKind::WiFi, true))).0, { nghi(); song(Some((RadioKind::WiFi, false))).0 });
        }
    }
}
