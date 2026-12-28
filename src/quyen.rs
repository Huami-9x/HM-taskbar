//! Phần cần quyền admin: hỏi Windows một lần lúc bật, chép `thanh-rieng-may.exe` vào Program Files
//! (nơi phần mềm thường không thay được), rồi tạo mục Task Scheduler để lần sau mở không phải hỏi lại.
//! Kèm hai công tắc với Windows: đứng thay Task Manager (cần admin) và tự chạy lúc đăng nhập (không cần).

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::{DebugActiveProcessStop, DebugSetProcessKillOnExit};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNORMAL, WM_APP};
use windows::core::{BSTR, HSTRING, Owned, PCWSTR, PWSTR, Result, w};

use crate::tien_trinh::{Do, ket_thuc, nang_quyen};

/// Tiến trình đo nhiệt độ gửi cho thanh: độ C, 0 là không đọc được.
pub const TIN_NHIET: u32 = WM_APP + 10;

const FILE: &str = "thanh-rieng-may.exe";
const THU_MUC_VIEC: &str = "ThanhRieng";
/// Tên mục trong Task Scheduler, cũng là chế độ chạy của file.
pub const NHIET: &str = "nhiet";
pub const TRANG: &str = "trang";
pub const TIM: &str = "tim";
/// Chế độ chạy khi Windows gọi file này thay cho Task Manager.
pub const THAY: &str = "thay-win";
/// Mục tự chạy nằm ngoài thư mục trên: người dùng tự tạo và xoá được, không cần quyền admin.
const TU_CHAY: &str = "ThanhRieng-tu-chay";
/// Windows mở file nào ghi ở đây thay cho Task Manager.
const MOC: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe");

/// Bản nằm cạnh app.
pub fn ban_goc() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(FILE)
}

/// Bản chạy quyền admin.
pub fn ban_cai() -> PathBuf {
    PathBuf::from(r"C:\Program Files\ThanhRieng").join(FILE)
}

/// App vừa cập nhật mà bản trong Program Files còn cũ.
pub fn ban_cu() -> bool {
    matches!((std::fs::read(ban_goc()), std::fs::read(ban_cai())), (Ok(a), Ok(b)) if a != b)
}

fn lich() -> Result<ITaskService> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let l: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_ALL)?;
        let v = VARIANT::default();
        l.Connect(&v, &v, &v, &v)?;
        Ok(l)
    }
}

/// Chạy một trong các mục đã tạo. Chưa bật quyền thì báo lỗi.
pub fn chay(viec: &str) -> Result<()> {
    unsafe {
        lich()?.GetFolder(&BSTR::from(format!(r"\{THU_MUC_VIEC}")))?.GetTask(&BSTR::from(viec))?.Run(&VARIANT::default())?;
    }
    Ok(())
}

/// Mở `thanh-rieng-may.exe` bằng quyền admin; `cho` là chờ nó xong việc. Lỗi là người dùng không đồng ý, hoặc file báo lỗi.
pub fn xin(viec: &str, cho: bool) -> std::result::Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let (file, viec) = (HSTRING::from(ban_goc().as_path()), HSTRING::from(viec));
        let mut t = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: windows::core::PCWSTR(file.as_ptr()), lpParameters: windows::core::PCWSTR(viec.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        if let Err(e) = ShellExecuteExW(&mut t) {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() { "Bạn chưa đồng ý cấp quyền admin".into() } else { format!("Không mở được {FILE}: {}", e.message()) });
        }
        let h = Owned::new(t.hProcess);
        if !cho {
            return Ok(());
        }
        WaitForSingleObject(*h, INFINITE);
        let mut ma = 1;
        let _ = GetExitCodeProcess(*h, &mut ma);
        if ma == 0 { Ok(()) } else { Err(format!("Windows báo lỗi 0x{ma:08X}")) }
    }
}

pub fn co_admin() -> bool {
    nang_quyen(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

/// Cho phép đóng tiến trình của tài khoản khác, như Task Manager. Không được thì thôi.
pub fn bat_quyen_dong() {
    unsafe {
        let Ok(t) = the() else { return };
        let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(None, SE_DEBUG_NAME, &mut p.Privileges[0].Luid).is_ok() {
            let _ = AdjustTokenPrivileges(*t, false, Some(&p), 0, None, None);
        }
    }
}

fn the() -> Result<Owned<HANDLE>> {
    let mut t = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &mut t)?;
        Ok(Owned::new(t))
    }
}

/// shortcut: mục được tạo cho tài khoản vừa bấm đồng ý; tài khoản thường nhờ mật khẩu admin của người khác thì chưa dùng được, làm khi có người cần.
pub fn ma_nguoi_dung() -> Result<String> {
    unsafe {
        let t = the()?;
        let mut o = [0u64; 32];
        let mut n = 0u32;
        GetTokenInformation(*t, TokenUser, Some(o.as_mut_ptr().cast()), size_of_val(&o) as u32, &mut n)?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*(o.as_ptr() as *const TOKEN_USER)).User.Sid, &mut s)?;
        let ma = s.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(s.0.cast())));
        Ok(ma)
    }
}

/// `viec` trống là mục tự chạy: mở app lúc đăng nhập, quyền thường, ưu tiên như app người dùng tự mở.
fn mo_ta_viec(viec: &str, nguoi: &str, file: &Path) -> String {
    let (luc, quyen, uu_tien) = if viec.is_empty() { (format!("<Triggers><LogonTrigger><UserId>{nguoi}</UserId></LogonTrigger></Triggers>"), "LeastPrivilege", 4) } else { (String::new(), "HighestAvailable", 5) };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">{luc}<Principals><Principal id="A"><UserId>{nguoi}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>{quyen}</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>{uu_tien}</Priority></Settings><Actions Context="A"><Exec><Command>"{}"</Command><Arguments>{viec}</Arguments></Exec></Actions></Task>"#,
        trong_xml(&file.to_string_lossy())
    )
}

fn trong_xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;")
}

/// Windows có đang tự mở đúng file đang chạy này lúc đăng nhập không.
pub fn la_tu_chay() -> bool {
    let doc = || unsafe { lich()?.GetFolder(&BSTR::from(r"\"))?.GetTask(&BSTR::from(TU_CHAY))?.Xml() };
    let exe = std::env::current_exe().unwrap_or_default();
    doc().is_ok_and(|x| String::from_utf16_lossy(&x).contains(&trong_xml(&exe.to_string_lossy())))
}

pub fn dat_tu_chay(bat: bool) -> Result<()> {
    unsafe {
        let goc = lich()?.GetFolder(&BSTR::from(r"\"))?;
        let trong = VARIANT::default();
        if bat {
            let mo_ta = mo_ta_viec("", &ma_nguoi_dung()?, &std::env::current_exe()?);
            goc.RegisterTask(&BSTR::from(TU_CHAY), &BSTR::from(mo_ta), TASK_CREATE_OR_UPDATE.0, &trong, &trong, TASK_LOGON_INTERACTIVE_TOKEN, &trong)?;
        } else if goc.GetTask(&BSTR::from(TU_CHAY)).is_ok() {
            goc.DeleteTask(&BSTR::from(TU_CHAY), 0)?;
        }
    }
    Ok(())
}

fn lenh_thay() -> String {
    format!("\"{}\" {THAY}", ban_cai().display())
}

/// Windows có đang gọi app này thay cho Task Manager không.
pub fn dang_thay() -> bool {
    let mut o = [0u16; 512];
    let mut n = size_of_val(&o) as u32;
    let kq = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, MOC, w!("Debugger"), RRF_RT_REG_SZ, None, Some(o.as_mut_ptr().cast()), Some(&mut n)) };
    kq.is_ok() && String::from_utf16_lossy(&o[..(n as usize / 2).saturating_sub(1)]).eq_ignore_ascii_case(&lenh_thay())
}

/// Chạy bằng quyền admin. Tắt thì chỉ gỡ móc của app này, không đụng móc của app khác.
fn dat_thay(bat: bool) -> Result<()> {
    unsafe {
        if bat {
            let l = HSTRING::from(lenh_thay());
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, MOC, w!("Debugger"), REG_SZ.0, Some(l.as_ptr().cast()), (l.len() as u32 + 1) * 2).ok()
        } else if dang_thay() {
            RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, MOC, w!("Debugger")).ok()
        } else {
            Ok(())
        }
    }
}

/// Mở đúng Task Manager của Windows cả khi app này đang đứng thay: tiến trình mở ra để gỡ lỗi thì Windows không gọi thay nữa.
pub fn task_manager_goc() -> Result<()> {
    unsafe {
        let mut o = [0u16; 260];
        let n = GetSystemDirectoryW(Some(&mut o)) as usize;
        let file = HSTRING::from(format!(r"{}\taskmgr.exe", String::from_utf16_lossy(&o[..n])));
        let (si, mut pi) = (STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() }, PROCESS_INFORMATION::default());
        CreateProcessW(&file, None, None, None, false, DEBUG_ONLY_THIS_PROCESS, None, None, &si, &mut pi)?;
        let _ho = (Owned::new(pi.hProcess), Owned::new(pi.hThread));
        let _ = DebugSetProcessKillOnExit(false);
        DebugActiveProcessStop(pi.dwProcessId)
    }
}

/// Chạy bằng quyền admin: đưa máy về đúng trạng thái ba công tắc cần quyền này. Tắt cả ba thì gỡ sạch.
pub fn dat(nhiet: bool, thay: bool, tim: bool) -> Result<()> {
    if !nhiet && !thay && !tim {
        return go();
    }
    // Đang thay file thì đừng để Windows gọi vào đó.
    dat_thay(false)?;
    cai(tim)?;
    dat_thay(thay)
}

fn cai(tim: bool) -> Result<()> {
    tat_ban_cai();
    let file = ban_cai();
    std::fs::create_dir_all(file.parent().unwrap())?;
    std::fs::copy(std::env::current_exe()?, &file)?;
    let nguoi = ma_nguoi_dung()?;
    unsafe {
        let l = lich()?;
        let trong = VARIANT::default();
        let thu_muc = l.GetFolder(&BSTR::from(format!(r"\{THU_MUC_VIEC}"))).or_else(|_| l.GetFolder(&BSTR::from(r"\"))?.CreateFolder(&BSTR::from(THU_MUC_VIEC), &trong))?;
        // Người dùng chỉ được xem và chạy; sửa mục này phải có quyền admin.
        let luat = VARIANT::from(BSTR::from(format!("D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;FRFX;;;{nguoi})")));
        if !tim {
            let _ = thu_muc.DeleteTask(&BSTR::from(TIM), 0);
        }
        for viec in [NHIET, TRANG].into_iter().chain(tim.then_some(TIM)) {
            thu_muc.RegisterTask(&BSTR::from(viec), &BSTR::from(mo_ta_viec(viec, &nguoi, &file)), TASK_CREATE_OR_UPDATE.0, &trong, &trong, TASK_LOGON_INTERACTIVE_TOKEN, &luat)?;
        }
    }
    Ok(())
}

/// Chạy bằng quyền admin: trả máy về như trước khi bật.
pub fn go() -> Result<()> {
    dat_thay(false)?; // trước tiên, kẻo Task Manager trỏ vào file không còn
    unsafe {
        let l = lich()?;
        if let Ok(t) = l.GetFolder(&BSTR::from(format!(r"\{THU_MUC_VIEC}"))) {
            for viec in [NHIET, TRANG, TIM] {
                let _ = t.DeleteTask(&BSTR::from(viec), 0);
            }
            l.GetFolder(&BSTR::from(r"\"))?.DeleteFolder(&BSTR::from(THU_MUC_VIEC), 0)?;
        }
    }
    tat_ban_cai();
    let file = ban_cai();
    if file.exists() {
        std::fs::remove_file(&file)?;
    }
    let _ = std::fs::remove_dir(file.parent().unwrap()); // còn file khác thì để nguyên
    Ok(())
}

/// File đang chạy thì không thay hay xoá được.
fn tat_ban_cai() {
    let file = ban_cai().to_string_lossy().to_lowercase();
    if let Some(n) = Do::default().doc(&Default::default()).iter().find(|n| n.khoa == file) {
        ket_thuc(&n.id());
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muc_chua_bat_thi_bao_loi_va_nguoi_dung_doc_duoc() {
        assert!(chay("khong-co-muc-nay").is_err());
        assert!(!co_admin(), "test chay quyen thuong");
        assert!(ma_nguoi_dung().unwrap().starts_with("S-1-5-21-"));
        let x = mo_ta_viec(NHIET, "S-1", Path::new(r"C:\a b\c.exe"));
        assert!(x.contains(r#"<Command>"C:\a b\c.exe"</Command><Arguments>nhiet</Arguments>"#) && x.contains("PT0S") && x.contains("Highest") && !x.contains("Logon>"));
        let x = mo_ta_viec("", "S-1", Path::new(r"C:\a & b\c.exe"));
        assert!(x.contains(r"C:\a &amp; b\c.exe") && x.contains("<LogonTrigger><UserId>S-1<") && x.contains("LeastPrivilege") && !x.contains("Highest"));
        assert!(dat_thay(true).is_err(), "quyen thuong khong duoc dat moc");
    }
}
