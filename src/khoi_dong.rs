//! App chạy cùng Windows: khoá `Run`, thư mục Startup và app của Store. Bật tắt bằng đúng chỗ Task Manager dùng,
//! nên hai bên thấy như nhau và không mục nào bị xoá.

use std::collections::HashMap;
use std::path::Path;

use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
use windows::core::{GUID, HSTRING, PWSTR};

use crate::tien_trinh::mo_ta;

const CHAY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CHAY_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const DUYET: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

#[derive(Clone, Debug, PartialEq)]
pub struct Muc {
    pub ten: String,
    /// Dòng lệnh, hoặc nói rõ từ đâu ra.
    pub nguon: String,
    /// File để lấy biểu tượng.
    pub hinh: Option<String>,
    pub bat: bool,
    /// Mục của cả máy, đổi phải có quyền admin.
    pub ca_may: bool,
    /// Khoá registry giữ trạng thái và tên giá trị trong đó.
    khoa: String,
    gia_tri: String,
}

pub fn doc() -> Vec<Muc> {
    let mut ds = Vec::new();
    for (goc, khoa, nhanh) in [(HKEY_CURRENT_USER, CHAY, "Run"), (HKEY_LOCAL_MACHINE, CHAY, "Run"), (HKEY_LOCAL_MACHINE, CHAY_32, "Run32")] {
        let duyet = format!(r"{DUYET}\{nhanh}");
        for ten in liet_ke(goc, khoa, false) {
            let lenh = chuoi(goc, khoa, &ten).unwrap_or_default();
            let file = file_cua(&lenh);
            ds.push(Muc { ten: file.as_deref().and_then(mo_ta).unwrap_or(ten.clone()), nguon: lenh, hinh: file, bat: dang_bat(goc, &duyet, &ten), ca_may: goc == HKEY_LOCAL_MACHINE, khoa: duyet.clone(), gia_tri: ten });
        }
    }
    for (goc, thu_muc) in [(HKEY_CURRENT_USER, &FOLDERID_Startup), (HKEY_LOCAL_MACHINE, &FOLDERID_CommonStartup)] {
        let duyet = format!(r"{DUYET}\StartupFolder");
        for f in thu_muc_cua(thu_muc).and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let ten = f.file_name().to_string_lossy().into_owned();
            if ten.to_lowercase() != "desktop.ini" {
                ds.push(Muc { ten: Path::new(&ten).file_stem().unwrap_or_default().to_string_lossy().into(), nguon: "Thư mục Startup".into(), hinh: Some(f.path().to_string_lossy().into()), bat: dang_bat(goc, &duyet, &ten), ca_may: goc == HKEY_LOCAL_MACHINE, khoa: duyet.clone(), gia_tri: ten });
            }
        }
    }
    let kho = PackageManager::new();
    let mut app: HashMap<String, Option<(String, String)>> = HashMap::new();
    for ho in liet_ke(HKEY_CURRENT_USER, STORE, true) {
        for viec in liet_ke(HKEY_CURRENT_USER, &format!(r"{STORE}\{ho}"), true) {
            let khoa = format!(r"{STORE}\{ho}\{viec}");
            let Some(v) = so(HKEY_CURRENT_USER, &khoa, "State") else { continue };
            // App đã gỡ thì Windows vẫn còn giữ khoá này.
            let Some((ten, ma)) = app.entry(ho.clone()).or_insert_with(|| kho.as_ref().ok().and_then(|k| app_store(k, &ho))).clone() else { continue };
            ds.push(Muc { ten, nguon: "App từ Microsoft Store".into(), hinh: Some(format!(r"shell:AppsFolder\{ma}")), bat: v == 2 || v == 4, ca_may: false, khoa, gia_tri: "State".into() });
        }
    }
    ds.sort_by_key(|m| (!m.bat, m.ten.to_lowercase()));
    ds
}

/// Lỗi thường gặp là mục của cả máy cần quyền admin.
pub fn dat(m: &Muc, bat: bool) -> windows::core::Result<()> {
    let ghi = |ten: &str, loai: REG_VALUE_TYPE, o: &[u8]| unsafe { RegSetKeyValueW(if m.ca_may { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }, &HSTRING::from(&m.khoa), &HSTRING::from(ten), loai.0, Some(o.as_ptr().cast()), o.len() as u32) }.ok();
    if m.gia_tri == "State" {
        ghi("UserEnabledStartupOnce", REG_DWORD, &1u32.to_le_bytes())?;
        return ghi("State", REG_DWORD, &if bat { 2u32 } else { 1 }.to_le_bytes());
    }
    ghi(&m.gia_tri, REG_BINARY, &gia_tri_duyet(bat, unsafe { GetSystemTimeAsFileTime() }))
}

/// 12 byte Task Manager ghi: 2 là bật; 3 là tắt, kèm giờ tắt.
fn gia_tri_duyet(bat: bool, luc: FILETIME) -> [u8; 12] {
    let mut o = [0u8; 12];
    o[0] = if bat { 2 } else { 3 };
    if !bat {
        o[4..8].copy_from_slice(&luc.dwLowDateTime.to_le_bytes());
        o[8..].copy_from_slice(&luc.dwHighDateTime.to_le_bytes());
    }
    o
}

/// Chưa có giá trị nào nghĩa là đang bật; số lẻ là đã tắt.
fn dang_bat(goc: HKEY, khoa: &str, ten: &str) -> bool {
    let (mut o, mut n) = ([0u8; 64], 64u32);
    let r = unsafe { RegGetValueW(goc, &HSTRING::from(khoa), &HSTRING::from(ten), RRF_RT_REG_BINARY, None, Some(o.as_mut_ptr().cast()), Some(&mut n)) };
    r.is_err() || n == 0 || o[0] & 1 == 0
}

fn app_store(k: &PackageManager, ho: &str) -> Option<(String, String)> {
    let goi = k.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(ho)).ok()?.into_iter().next()?;
    let a = goi.GetAppListEntries().ok()?.GetAt(0).ok()?;
    Some((a.DisplayInfo().ok()?.DisplayName().ok()?.to_string_lossy(), a.AppUserModelId().ok()?.to_string_lossy()))
}

fn thu_muc_cua(ma: &GUID) -> Option<String> {
    unsafe {
        let p = SHGetKnownFolderPath(ma, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

/// `"C:\a b\c.exe" /x` hay `C:\a b\c.exe /x` đều ra `C:\a b\c.exe`.
fn file_cua(lenh: &str) -> Option<String> {
    let l = lenh.trim();
    if let Some(t) = l.strip_prefix('"') {
        return t.split('"').next().map(Into::into);
    }
    // Không viết thường cả chuỗi: chữ có dấu có thể đổi độ dài.
    let i = l.char_indices().map(|(i, _)| i).find(|i| l.get(*i..*i + 4).is_some_and(|d| d.eq_ignore_ascii_case(".exe")))?;
    Some(l[..i + 4].into())
}

/// Tên các giá trị, hoặc các khoá con, của một khoá registry.
fn liet_ke(goc: HKEY, khoa: &str, con: bool) -> Vec<String> {
    let mut ds = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(goc, &HSTRING::from(khoa), None, KEY_READ, &mut k).is_err() {
            return ds;
        }
        for i in 0.. {
            let (mut o, mut n) = ([0u16; 16384], 16384u32);
            let ten = Some(PWSTR(o.as_mut_ptr()));
            let r = if con { RegEnumKeyExW(k, i, ten, &mut n, None, None, None, None) } else { RegEnumValueW(k, i, ten, &mut n, None, None, None, None) };
            if r.is_err() {
                break;
            }
            ds.push(String::from_utf16_lossy(&o[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    ds
}

/// `%windir%` và các biến khác được thay sẵn.
fn chuoi(goc: HKEY, khoa: &str, ten: &str) -> Option<String> {
    let mut o = vec![0u16; 4096];
    let mut n = o.len() as u32 * 2;
    unsafe { RegGetValueW(goc, &HSTRING::from(khoa), &HSTRING::from(ten), RRF_RT_REG_SZ, None, Some(o.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&o[..(n as usize / 2).saturating_sub(1)]))
}

fn so(goc: HKEY, khoa: &str, ten: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(goc, &HSTRING::from(khoa), &HSTRING::from(ten), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)) }.is_ok().then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_trong_dong_lenh() {
        for (l, f) in [(r#""C:\a b\c.exe" --x"#, Some(r"C:\a b\c.exe")), (r"C:\Đường dẫn\c.EXE /y", Some(r"C:\Đường dẫn\c.EXE")), ("rundll32 x", None), ("", None)] {
            assert_eq!(file_cua(l).as_deref(), f, "{l}");
        }
    }

    /// Bật tắt trên một khoá riêng của test, không đụng mục nào của máy.
    #[test]
    fn bat_tat_nhu_task_manager() {
        const THU: &str = r"Software\ThanhRieng.Test";
        let m = Muc { ten: "x".into(), nguon: String::new(), hinh: None, bat: true, ca_may: false, khoa: THU.into(), gia_tri: "Mục thử".into() };
        assert!(dang_bat(HKEY_CURRENT_USER, THU, &m.gia_tri), "chua co gi la dang bat");
        dat(&m, false).unwrap();
        assert!(!dang_bat(HKEY_CURRENT_USER, THU, &m.gia_tri));
        dat(&m, true).unwrap();
        assert!(dang_bat(HKEY_CURRENT_USER, THU, &m.gia_tri));
        let s = Muc { gia_tri: "State".into(), ..m };
        dat(&s, false).unwrap();
        assert_eq!(so(HKEY_CURRENT_USER, THU, "State"), Some(1));
        dat(&s, true).unwrap();
        assert_eq!(so(HKEY_CURRENT_USER, THU, "State"), Some(2));
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(THU)) }.ok().unwrap();
        let o = gia_tri_duyet(false, FILETIME { dwLowDateTime: 0x04030201, dwHighDateTime: 0x08070605 });
        assert_eq!((o, gia_tri_duyet(true, Default::default())[0]), ([3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8], 2));
    }

    #[test]
    #[ignore]
    fn khoi_dong_that() {
        for m in doc() {
            println!("{} {} | {}", if m.bat { "BAT" } else { "tat" }, m.ten, m.hinh.unwrap_or_default().rsplit('\\').next().unwrap());
        }
    }
}
