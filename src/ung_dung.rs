//! App ghim và app đang mở. Luật cửa sổ nào có nút, cách gom và cách đọc danh sách ghim
//! theo PixelPerch (MIT, Copyright Rover1218), rút gọn.

use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, HWND, LPARAM, POINT, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, GUID, HSTRING, Interface, PCWSTR, PWSTR, w};

use crate::hinh::{self, Anh};
pub use crate::tien_trinh::{exe_cua, la_admin, pid_cua};

const APPS: &str = "shell:AppsFolder\\";
const APPS_DAI: &str = "::{4234D49B-0245-4DF3-B780-3893943456E1}\\";
const EXPLORER_DAI: &str = "::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}";
const TASKBAND: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband");
const MA_APP: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
/// File chạy mà một app trong thư mục Applications mở ra.
const DICH: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ghim {
    /// Đường dẫn hoặc `shell:AppsFolder\<mã app>`.
    pub muc: String,
    pub ten: String,
    pub ma: Option<String>,
    pub exe: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CuaSo {
    pub h: isize,
    pub ten: String,
    pub ma: Option<String>,
    pub exe: String,
}

/// Một nút trên thanh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nhom {
    pub khoa: String,
    pub ten: String,
    /// Mở app bằng gì; app không ghim thì là mã app hoặc file chạy.
    pub muc: String,
    pub ghim: bool,
    pub cua_so: Vec<isize>,
}

// ---- gom cửa sổ thành nút ----

fn giong(a: &str, b: &str) -> bool {
    !a.is_empty() && a.to_lowercase() == b.to_lowercase()
}

/// `<gốc>\app-1.2\x.exe` hoặc `<gốc>\Zalo-1.2\Zalo.exe`: app tự cập nhật vào thư mục theo phiên bản.
fn theo_ban(exe: &str) -> Option<(String, String)> {
    let thuong = exe.to_lowercase();
    let mut p = thuong.rsplitn(3, '\\');
    let (ten, muc, goc) = (p.next()?, p.next()?, p.next()?);
    let ban = muc.strip_prefix("app-").or_else(|| muc.strip_prefix(ten.strip_suffix(".exe")?)?.strip_prefix('-'))?;
    ban.starts_with(|c: char| c.is_ascii_digit()).then(|| (goc.to_string(), ten.to_string()))
}

fn cung_file(a: &str, b: &str) -> bool {
    let ngoai = |(goc, ten): (String, String), p: &str| p.to_lowercase().rsplit_once('\\').is_some_and(|(g, f)| g == goc && (f == ten || f == "update.exe"));
    giong(a, b)
        || match (theo_ban(a), theo_ban(b)) {
            (Some(x), Some(y)) => x == y,
            (Some(x), None) => ngoai(x, b),
            (None, Some(y)) => ngoai(y, a),
            _ => false,
        }
}

fn thuoc(c: &CuaSo, g: &Ghim) -> bool {
    match (&g.ma, &c.ma) {
        (Some(a), Some(b)) => giong(a, b),
        // Trang web cài thành app chạy bằng file của trình duyệt nhưng là app riêng.
        (None, Some(m)) | (Some(m), None) if m.contains("_crx_") => false,
        _ => g.exe.as_deref().is_some_and(|e| cung_file(e, &c.exe)),
    }
}

/// App ghim trước, theo thứ tự ghim; rồi app khác theo thứ tự mở.
pub fn gom(ghim: &[Ghim], cs: &[CuaSo]) -> Vec<Nhom> {
    let mut ds: Vec<Nhom> = ghim.iter().map(|g| Nhom { khoa: g.muc.to_lowercase(), ten: g.ten.clone(), muc: g.muc.clone(), ghim: true, cua_so: Vec::new() }).collect();
    for c in cs {
        let dung_ma = ghim.iter().position(|g| matches!((&g.ma, &c.ma), (Some(a), Some(b)) if giong(a, b)));
        if let Some(i) = dung_ma.or_else(|| ghim.iter().position(|g| thuoc(c, g))) {
            ds[i].cua_so.push(c.h);
            continue;
        }
        let khoa = c.ma.as_deref().filter(|m| !m.is_empty()).unwrap_or(&c.exe).to_lowercase();
        let khoa = if khoa.is_empty() { format!("cua-so-{}", c.h) } else { khoa };
        match ds.iter_mut().find(|n| !n.ghim && n.khoa == khoa) {
            Some(n) => n.cua_so.push(c.h),
            None => {
                let muc = c.ma.as_deref().filter(|m| ma_sach(m)).map_or(c.exe.clone(), |m| format!("{APPS}{m}"));
                let ten = c.exe.rsplit('\\').next().unwrap_or_default().rsplit_once('.').map_or(&*c.ten, |t| t.0).to_string();
                ds.push(Nhom { khoa, ten, muc, ghim: false, cua_so: vec![c.h] });
            }
        }
    }
    ds
}

/// App nào cũng tự đặt được mã cho cửa sổ của nó, nên mã lạ thì không đem đi mở.
fn ma_sach(ma: &str) -> bool {
    !ma.is_empty() && ma.len() <= 512 && ma.trim() == ma && !ma.chars().any(|c| c.is_control() || "\"<>|*?/%".contains(c))
}

// ---- cửa sổ đang mở ----

fn lop(h: HWND) -> String {
    let mut o = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut o) };
    String::from_utf16_lossy(&o[..n.max(0) as usize])
}

/// Như Alt+Tab: thấy được, không bị Windows giấu, và là cửa sổ chính của app.
fn co_nut(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let kieu = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let phu = kieu.contains(WS_EX_TOOLWINDOW) || kieu.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if phu && !kieu.contains(WS_EX_APPWINDOW) {
            return false;
        }
        let mut giau = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut giau).cast(), 4);
        giau == 0 && GetPropW(h, w!("ITaskList_Deleted")).is_invalid() && !["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW", "Windows.UI.Core.CoreWindow"].contains(&lop(h).as_str())
    }
}

/// Cửa sổ app nằm trên cùng ở giữa mép trên màn hình `m` có đang phóng to không.
pub fn phong_to(m: RECT) -> bool {
    struct Tim(POINT, bool);
    extern "system" fn moi(h: HWND, l: LPARAM) -> BOOL {
        let t = unsafe { &mut *(l.0 as *mut Tim) };
        let mut r = RECT::default();
        // Windows đưa cửa sổ theo thứ tự từ trên xuống, nên gặp cái đầu tiên là dừng.
        let trung = co_nut(h) && !unsafe { IsIconic(h) }.as_bool() && unsafe { GetWindowRect(h, &mut r) }.is_ok() && (r.left..r.right).contains(&t.0.x) && (r.top..r.bottom).contains(&t.0.y);
        if trung {
            t.1 = unsafe { IsZoomed(h) }.as_bool();
        }
        BOOL::from(!trung)
    }
    let mut t = Tim(POINT { x: (m.left + m.right) / 2, y: m.top + 20 }, false);
    let _ = unsafe { EnumWindows(Some(moi), LPARAM(&raw mut t as isize)) };
    t.1
}

fn ma_tien_trinh(pid: u32) -> Option<String> {
    unsafe {
        let t = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut o, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(t, &mut n, Some(PWSTR(o.as_mut_ptr())));
        let _ = CloseHandle(t);
        (r.is_ok() && n > 1).then(|| String::from_utf16_lossy(&o[..n as usize - 1]))
    }
}

/// Mã app và file chạy của một cửa sổ. App của Store nằm trong khung ApplicationFrameHost nên phải nhìn vào trong.
fn la_ai(h: HWND) -> (Option<String>, String) {
    let mut pid = pid_cua(h);
    let mut exe = exe_cua(pid).unwrap_or_default();
    if exe.to_lowercase().ends_with(r"\applicationframehost.exe")
        && let Ok(trong) = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) }
    {
        pid = pid_cua(trong);
        exe = exe_cua(pid).unwrap_or(exe);
    }
    let ma = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h).and_then(|s| s.GetValue(&MA_APP)) }.ok().map(|v| v.to_string()).filter(|s| !s.is_empty());
    (ma.or_else(|| ma_tien_trinh(pid)), exe)
}

fn ten_cua_so(h: HWND) -> String {
    let mut o = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut o) };
    String::from_utf16_lossy(&o[..n.max(0) as usize])
}

/// Danh sách cửa sổ theo thứ tự mở, chỉ hỏi kỹ những cửa sổ mới.
#[derive(Default)]
pub struct DangMo {
    pub ds: Vec<CuaSo>,
    thay: HashMap<isize, Instant>,
    /// Lần cuối Windows báo có cửa sổ mở, đóng, đổi tên hay đổi app.
    pub bao_luc: Option<Instant>,
    xem_luc: Option<Instant>,
}

impl DangMo {
    /// Xem lại trong hai giây sau khi Windows báo (tin đóng tới trước lúc cửa sổ biến mất), khi có cửa sổ
    /// vừa mở, và mỗi năm giây: ẩn hiện theo desktop ảo hay Windows treo app Store thì không có tin nào.
    pub fn xem(&mut self) {
        let lau = |t: &Instant| t.elapsed() > Duration::from_secs(5);
        if self.bao_luc.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) || !self.thay.values().all(lau) || self.xem_luc.as_ref().is_none_or(lau) {
            self.cap_nhat();
            self.xem_luc = Some(Instant::now());
        }
    }

    fn cap_nhat(&mut self) {
        extern "system" fn moi(h: HWND, l: LPARAM) -> BOOL {
            if co_nut(h) {
                unsafe { &mut *(l.0 as *mut Vec<isize>) }.push(h.0 as isize);
            }
            BOOL(1)
        }
        let mut nay: Vec<isize> = Vec::new();
        let _ = unsafe { EnumWindows(Some(moi), LPARAM(&raw mut nay as isize)) };
        self.ds.retain(|c| nay.contains(&c.h));
        self.thay.retain(|h, _| nay.contains(h));
        for h in nay {
            let cua = HWND(h as *mut _);
            let luc = *self.thay.entry(h).or_insert_with(Instant::now);
            // App có thể đặt mã một lúc sau khi mở cửa sổ, nên hỏi lại trong vài giây đầu.
            let hoi_ky = luc.elapsed() < Duration::from_secs(5);
            match self.ds.iter_mut().find(|c| c.h == h) {
                Some(c) => {
                    c.ten = ten_cua_so(cua);
                    if hoi_ky {
                        (c.ma, c.exe) = la_ai(cua);
                    }
                }
                None => {
                    let (ma, exe) = la_ai(cua);
                    self.ds.push(CuaSo { h, ten: ten_cua_so(cua), ma, exe });
                }
            }
        }
    }
}

/// Đưa cửa sổ lên trước. Start hay Tìm kiếm đang mở thì phải đóng nó trước, không thì Windows chỉ nháy nút.
pub fn dua_len(h: isize) {
    let h = HWND(h as *mut _);
    crate::ngoai_man::tra(h, false);
    unsafe {
        let truoc = GetForegroundWindow();
        let ten = exe_cua(pid_cua(truoc)).unwrap_or_default().to_lowercase();
        if ten.ends_with("startmenuexperiencehost.exe") || ten.ends_with("searchhost.exe") {
            crate::bam_phim(&[VK_ESCAPE]);
            for _ in 0..20 {
                if GetForegroundWindow() != truoc {
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        if IsIconic(h).as_bool() || !SetForegroundWindow(h).as_bool() {
            SwitchToThisWindow(h, true);
        }
    }
}

/// Mục mở được app có mã `ma`.
pub fn muc_cua_ma(ma: &str) -> Option<String> {
    ma_sach(ma).then(|| format!("{APPS}{ma}"))
}

fn ten_file(t: &str) -> String {
    t.rsplit('\\').next().unwrap_or_default().to_lowercase().trim_end_matches(".exe").to_string()
}

/// Trình duyệt và vài app báo tên file chạy thay cho mã.
fn cung_ten(c: &CuaSo, ma: &str) -> bool {
    !c.exe.is_empty() && ten_file(&c.exe) == ten_file(ma)
}

fn dung_ma(c: &CuaSo, ma: &str) -> bool {
    c.ma.as_deref().is_some_and(|m| giong(m, ma))
}

/// Cửa sổ đang mở của app có mã `ma`.
fn cua_so_cua(ds: &[CuaSo], ma: &str) -> Option<isize> {
    ds.iter().find(|c| dung_ma(c, ma)).or_else(|| ds.iter().find(|c| cung_ten(c, ma))).map(|c| c.h)
}

/// Tên cửa sổ có mang tên bài không: 2 là mở đầu bằng tên bài, 1 là có ở trong, 0 là không.
fn khop_bai(cua_so: &str, bai: &str) -> u8 {
    let gon = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let (t, bai) = (gon(cua_so), gon(bai).chars().take(100).collect::<String>());
    // YouTube thêm số thông báo ở đầu: "(3) Tên bài".
    let t = t.strip_prefix('(').and_then(|s| s.split_once(") ")).filter(|s| s.0.chars().all(|c| c.is_ascii_digit() || c == '+')).map_or(&*t, |s| s.1);
    if bai.is_empty() { 0 } else if t.starts_with(&bai) { 2 } else { t.contains(&bai) as u8 }
}

/// Cửa sổ của app `ma` đang phát `bai`, và tên cửa sổ có đúng là tên bài không. Không cái nào trùng tên thì ưu tiên
/// cửa sổ `cu` đã biết trước đó.
pub fn cua_so_phat<'a>(ds: &'a [CuaSo], ma: &str, bai: &str, cu: isize) -> Option<(&'a CuaSo, bool)> {
    let hop = ds.iter().filter(|c| dung_ma(c, ma) || cung_ten(c, ma));
    // `max_by_key` lấy cái cuối khi bằng nhau, nên đi ngược để được cái mở trước.
    hop.rev().max_by_key(|c| (khop_bai(&c.ten, bai), c.h == cu, dung_ma(c, ma))).map(|c| (c, khop_bai(&c.ten, bai) > 0))
}

/// Trình duyệt có nhiều thẻ. Trang web cài thành app thì chỉ có một, không tính.
pub fn la_trinh_duyet(c: &CuaSo) -> bool {
    ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "browser"].contains(&&*ten_file(&c.exe)) && !c.ma.as_deref().is_some_and(|m| m.contains("_crx_"))
}

/// Đưa app có mã `ma` lên trước, chưa mở thì mở. Không mở được (thông báo của chính Windows) thì hiện danh sách thông báo.
pub fn toi_app(ds: &[CuaSo], ma: &str) {
    if let Some(h) = cua_so_cua(ds, ma) {
        return dua_len(h);
    }
    let muc = muc_cua_ma(ma);
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if !muc.is_some_and(|m| mo(&m)) {
            crate::chup::bao_vien("Không mở được app này", "Bạn thử mở từ menu Start nhé", "");
            crate::goi_vien();
        }
    });
}

pub fn thu_nho(h: isize) {
    let _ = unsafe { ShowWindowAsync(HWND(h as *mut _), SW_MINIMIZE) };
}

/// Như bấm nút X của cửa sổ, app vẫn hỏi lưu được. Cửa sổ chạy quyền admin thì Windows không cho.
pub fn dong(h: isize) {
    let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) };
}

// ---- app ghim ----

/// `Favorites` là chuỗi các khối `0x00, độ dài 4 byte, mục`, kết thúc bằng 0xFF.
fn tach_ghim(o: &[u8]) -> Vec<&[u8]> {
    let (mut ds, mut i) = (Vec::new(), 0);
    while o.get(i) == Some(&0) {
        let Some(n) = o.get(i + 1..i + 5) else { break };
        let n = u32::from_le_bytes(n.try_into().unwrap()) as usize;
        let Some(muc) = (i + 5).checked_add(n).and_then(|cuoi| o.get(i + 5..cuoi)) else { break };
        ds.push(muc);
        i += 5 + n;
    }
    ds
}

fn chuoi_shell(p: windows::core::Result<PWSTR>) -> Option<String> {
    let p = p.ok()?;
    let s = unsafe { p.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s.filter(|s| !s.is_empty())
}

fn ten_dai(m: &IShellItem) -> Option<String> {
    chuoi_shell(unsafe { m.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) })
}

fn muc_ghim(khoi: &[u8]) -> Option<Ghim> {
    // Chép sang vùng nhớ thẳng hàng, thêm số 0 ở cuối để danh sách chắc chắn có điểm dừng.
    let mut o = vec![0u16; khoi.len() / 2 + 2];
    unsafe { std::ptr::copy_nonoverlapping(khoi.as_ptr(), o.as_mut_ptr().cast::<u8>(), khoi.len()) };
    let m: IShellItem = unsafe { SHCreateItemFromIDList(o.as_ptr().cast()) }.ok()?;
    let dai = ten_dai(&m)?;
    let trong_apps = || unsafe { m.GetParent() }.ok().and_then(|c| ten_dai(&c)).is_some_and(|c| c.trim_end_matches('\\').eq_ignore_ascii_case(APPS_DAI.trim_end_matches('\\')));
    let ma = match dai.get(..APPS_DAI.len()) {
        Some(d) if d.eq_ignore_ascii_case(APPS_DAI) => Some(dai[APPS_DAI.len()..].to_string()),
        _ => trong_apps().then(|| dai.clone()),
    };
    tu_muc(&ma.map_or(dai, |ma| format!("{APPS}{ma}")))
}

/// App đã gỡ thì không có, Windows cũng không hiện nút ghim.
fn tu_muc(muc: &str) -> Option<Ghim> {
    let m: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(muc), None) }.ok()?;
    let ten = chuoi_shell(unsafe { m.GetDisplayName(SIGDN_NORMALDISPLAY) }).unwrap_or_default();
    let (ma, exe) = nhan_dien(muc);
    Some(Ghim { muc: muc.into(), ten: ten.trim_end_matches(".lnk").trim_end_matches(".exe").into(), ma, exe })
}

/// Mục mở lại được app của một cửa sổ đang chạy: mã của nó nếu Windows biết mã đó, không thì file chạy.
pub fn mo_lai(muc: &str, exe: &str) -> Option<String> {
    let co = |m: &String| !m.is_empty() && unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(m), None) }.is_ok();
    // Trang web cài thành app mà mở bằng file chạy thì ra trình duyệt.
    let web = muc.contains("_crx_");
    // App tự cập nhật thì thư mục theo phiên bản sẽ mất, nên lấy file cùng tên ở ngoài nếu có.
    let ngoai = theo_ban(exe).map(|(goc, ten)| format!(r"{goc}\{ten}"));
    [Some(muc.to_string()).filter(|m| m.starts_with(APPS)), ngoai.filter(|_| !web), Some(exe.to_string()).filter(|_| !web)].into_iter().flatten().find(co)
}

/// Mục đang ghim trên thanh của cùng app với `muc`, có thể ghi khác cách: lối tắt, mã app hay file chạy.
pub fn ghim_cua(muc: &str) -> Option<String> {
    let (ma, exe) = nhan_dien(muc);
    let c = CuaSo { ma, exe: exe.unwrap_or_default(), ..Default::default() };
    GHIM.lock().unwrap().iter().find(|g| giong(&g.muc, muc) || thuoc(&c, g)).map(|g| g.muc.clone())
}

/// Đổi danh sách ghim của riêng app, thấy ngay chứ không chờ luồng đọc.
pub fn dat_ghim(ds: &[String]) {
    // Giữ khoá này tới lúc xong, để luồng đang đọc dở danh sách cũ không ghi đè lên.
    let mut rieng = RIENG.lock().unwrap();
    let cu = GHIM.lock().unwrap().clone();
    let moi = ds.iter().filter_map(|m| cu.iter().find(|g| giong(&g.muc, m)).cloned().or_else(|| tu_muc(m))).collect();
    *GHIM.lock().unwrap() = moi;
    *rieng = Some(ds.to_vec());
}

pub fn doi_cho(ds: &mut [String], a: &str, b: &str) {
    let tim = |m: &str| ds.iter().position(|d| giong(d, m));
    if let (Some(a), Some(b)) = (tim(a), tim(b)) {
        ds.swap(a, b);
    }
}

/// Mã app và file chạy mà một mục ghim mở ra.
fn nhan_dien(muc: &str) -> (Option<String>, Option<String>) {
    if let Some(ma) = muc.strip_prefix(APPS) {
        let dich = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(muc), None).and_then(|m| m.GetString(&DICH)) };
        // App không tự đặt mã thì Windows lấy đường dẫn làm mã, còn cửa sổ của nó thì không có mã nào.
        return (Some(ma.to_string()).filter(|m| !m.contains('\\')), chuoi_shell(dich));
    }
    if !muc.to_lowercase().ends_with(".lnk") {
        return (None, Some(muc.to_string()));
    }
    let doc = || -> windows::core::Result<(Option<String>, Option<String>)> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.cast::<IPersistFile>()?.Load(&HSTRING::from(muc), STGM_READ)?;
            let mut o = [0u16; 1024];
            let _ = l.GetPath(&mut o, std::ptr::null_mut(), 0);
            let exe = Some(String::from_utf16_lossy(o.split(|c| *c == 0).next().unwrap())).filter(|s| !s.is_empty());
            let ma = l.cast::<IPropertyStore>()?.GetValue(&MA_APP).ok().map(|v| v.to_string()).filter(|s| !s.is_empty());
            let pidl = l.GetIDList()?;
            let dich = chuoi_shell(SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING));
            CoTaskMemFree(Some(pidl as *const _));
            if exe.is_none() && dich.is_some_and(|d| d.eq_ignore_ascii_case(EXPLORER_DAI)) {
                return Ok((Some("Microsoft.Windows.Explorer".into()), Some(r"C:\Windows\explorer.exe".into())));
            }
            Ok((ma, exe))
        }
    };
    doc().unwrap_or((None, None))
}

/// App ghim ở taskbar của Windows.
pub fn doc_ghim() -> Vec<Ghim> {
    let mut n = 0u32;
    let doc = |o: Option<*mut core::ffi::c_void>, n: &mut u32| unsafe { RegGetValueW(HKEY_CURRENT_USER, TASKBAND, w!("Favorites"), RRF_RT_REG_BINARY, None, o, Some(n)) }.is_ok();
    if !doc(None, &mut n) {
        return Vec::new();
    }
    let mut o = vec![0u8; n as usize];
    if !doc(Some(o.as_mut_ptr().cast()), &mut n) {
        return Vec::new();
    }
    tach_ghim(&o[..n as usize]).into_iter().filter_map(muc_ghim).collect()
}

// ---- luồng làm việc chậm: đọc ghim, lấy biểu tượng, mở app ----

/// Có trình cài đặt ghi nhầm tên tiếng Việt: chữ UTF-8 bị đọc theo bảng mã 1252, "Gỡ" thành "Gá»¡". Trả về tên đúng nếu đúng là lỗi đó.
fn chu_vo(t: &str) -> Option<String> {
    const TU_80: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    let b: Option<Vec<u8>> = t
        .chars()
        .map(|c| match c as u32 {
            v @ (0..0x80 | 0xA0..0x100) => Some(v as u8),
            _ => TU_80.chars().position(|d| d == c).map(|i| 0x80 + i as u8),
        })
        .collect();
    String::from_utf8(b?).ok().filter(|s| s != t)
}

/// Sửa tên vỡ chữ; đã có sẵn mục mang tên đúng thì bỏ mục vỡ.
fn sua_ten(ds: &mut Vec<(String, String)>) {
    let co: Vec<String> = ds.iter().map(|d| d.0.clone()).collect();
    ds.retain_mut(|d| {
        let Some(t) = chu_vo(&d.0) else { return true };
        let trung = co.contains(&t);
        d.0 = t;
        !trung
    });
}

/// Mọi app có trong Start của Windows, theo thứ tự chữ cái. Gọi ở luồng riêng.
pub fn moi_app() -> Vec<(String, String)> {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut ds = Vec::new();
    unsafe {
        let Ok(goc) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) else { return ds };
        let Ok(e) = goc.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return ds };
        let mut mot = [None];
        while e.Next(&mut mot, None).is_ok() {
            let Some(m) = mot[0].take() else { break };
            if let (Some(ten), Some(ma)) = (chuoi_shell(m.GetDisplayName(SIGDN_NORMALDISPLAY)), chuoi_shell(m.GetDisplayName(SIGDN_PARENTRELATIVEPARSING))) {
                ds.push((ten, format!("{APPS}{ma}")));
            }
        }
    }
    sua_ten(&mut ds);
    ds.sort_by_cached_key(|d| crate::menu_start::khong_dau(&d.0));
    ds
}

/// Lúc cài và lần dùng cuối của một app, theo giờ FILETIME; 0 là không biết.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moc {
    pub cai: u64,
    pub dung: u64,
}

/// Nơi Windows ghi app nào được dùng lúc nào, cũng là chỗ Start của Windows dựa vào.
const DA_DUNG: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count");

/// Windows ghi tên app ở đó theo kiểu dời 13 chữ cái.
fn doi_13(t: &str) -> String {
    let doi = |c: char, a: u8| ((c as u8 - a + 13) % 26 + a) as char;
    t.chars().map(|c| if c.is_ascii_lowercase() { doi(c, b'a') } else if c.is_ascii_uppercase() { doi(c, b'A') } else { c }).collect()
}

/// Lần dùng cuối của từng app, theo mã app viết thường.
fn lan_dung() -> HashMap<String, u64> {
    let mut ra = HashMap::new();
    let mut k = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, DA_DUNG, None, KEY_READ, &mut k).is_err() {
            return ra;
        }
        for i in 0.. {
            let (mut ten, mut b) = ([0u16; 1024], [0u8; 256]);
            let (mut n, mut nb) = (ten.len() as u32, b.len() as u32);
            let kq = RegEnumValueW(k, i, Some(PWSTR(ten.as_mut_ptr())), &mut n, None, None, Some(b.as_mut_ptr()), Some(&mut nb));
            if kq == ERROR_MORE_DATA {
                continue;
            }
            if kq.is_err() {
                break;
            }
            // Mỗi mục 72 byte, giờ dùng cuối nằm ở byte 60.
            let luc = if nb >= 68 { u64::from_le_bytes(b[60..68].try_into().unwrap()) } else { 0 };
            if luc > 0 {
                ra.insert(doi_13(&String::from_utf16_lossy(&ten[..n as usize])).to_lowercase(), luc);
            }
        }
        let _ = RegCloseKey(k);
    }
    ra
}

/// Lúc tạo từng lối tắt trong Start, theo tên không dấu.
fn loi_tat(d: &Path, ra: &mut HashMap<String, u64>) {
    for f in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (p, Ok(m)) = (f.path(), f.metadata()) else { continue };
        if m.is_dir() {
            loi_tat(&p, ra);
        } else if p.extension().is_some_and(|d| d.eq_ignore_ascii_case("lnk")) {
            let ten = p.file_stem().unwrap_or_default().to_string_lossy();
            ra.insert(crate::menu_start::khong_dau(&ten), m.creation_time());
        }
    }
}

/// Lúc cài và lần dùng cuối của mọi app trong `ds`, theo mục của app.
pub fn doc_moc(ds: &[(String, String)]) -> HashMap<String, Moc> {
    let (dung, mut tat) = (lan_dung(), HashMap::new());
    for bien in ["ProgramData", "APPDATA"] {
        if let Some(d) = std::env::var_os(bien) {
            loi_tat(&Path::new(&d).join(r"Microsoft\Windows\Start Menu\Programs"), &mut tat);
        }
    }
    let goi = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("Packages")).unwrap_or_default();
    let cai = |ten: &str, ma: &str| match ma.split_once('!') {
        // App của Store: thư mục dữ liệu có từ lúc cài, cập nhật thì vẫn giữ.
        Some((ho, _)) => std::fs::metadata(goi.join(ho)).map_or(0, |m| m.creation_time()),
        None => tat.get(&crate::menu_start::khong_dau(ten)).copied().unwrap_or(0),
    };
    ds.iter()
        .map(|(ten, muc)| {
            let ma = muc.strip_prefix(APPS).unwrap_or(muc);
            (muc.clone(), Moc { cai: cai(ten, ma), dung: dung.get(&ma.to_lowercase()).copied().unwrap_or(0) })
        })
        .collect()
}

pub enum Viec {
    DocGhim,
    /// Khoá, nguồn của Windows, cửa sổ có thể hỏi icon, file chạy, cạnh theo điểm ảnh.
    Hinh { khoa: String, muc: String, ghim: bool, cua_so: Option<isize>, canh: i32 },
}

/// Danh sách ghim của riêng app, `None` là theo Windows. Cần cả hai khoá thì lấy khoá này trước.
pub static RIENG: Mutex<Option<Vec<String>>> = Mutex::new(None);
pub static GHIM: Mutex<Vec<Ghim>> = Mutex::new(Vec::new());
/// Hình của từng nút, theo khoá của nhóm.
pub static HINH: LazyLock<Mutex<HashMap<String, Arc<Anh>>>> = LazyLock::new(Default::default);

pub fn chay(bao: impl Fn() + Send + 'static) -> Sender<Viec> {
    let (gui, nhan) = channel();
    let _ = gui.send(Viec::DocGhim);
    let theo = gui.clone();
    // Người dùng ghim hay bỏ ghim trong Start thì đọc lại. Luồng này ngủ cho tới khi khoá đổi.
    std::thread::spawn(move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, TASKBAND, None, KEY_NOTIFY, &mut k).is_ok() {
            while RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, None, false).is_ok() && theo.send(Viec::DocGhim).is_ok() {}
        }
    });
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        for v in nhan {
            match v {
                Viec::DocGhim => {
                    let rieng = RIENG.lock().unwrap();
                    let ds = rieng.as_ref().map_or_else(doc_ghim, |r| r.iter().filter_map(|m| tu_muc(m)).collect());
                    *GHIM.lock().unwrap() = ds;
                }
                Viec::Hinh { khoa, muc, ghim, cua_so, canh } => {
                    // App ghim: hình của Windows. App khác: hình cửa sổ tự đặt, như taskbar Windows.
                    let shell = || hinh::tu_shell(&muc, canh);
                    let cs = || cua_so.and_then(|h| hinh::tu_cua_so(h, canh));
                    let h = if ghim || muc.starts_with(APPS) { shell().or_else(cs) } else { cs().or_else(shell) };
                    if let Some(h) = h {
                        HINH.lock().unwrap().insert(khoa, h);
                    }
                }
            }
            bao();
        }
    });
    gui
}

/// Mở app ở luồng riêng: Windows có thể dừng lại hỏi quyền rất lâu.
pub fn mo_app(muc: String) {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if !mo(&muc) {
            unsafe { MessageBoxW(None, &HSTRING::from(format!("Không mở được:\n{muc}")), w!("HM-taskbar"), MB_ICONWARNING) };
        }
    });
}

/// Mở thẳng mục đó, không ghép thành dòng lệnh. Nhờ Windows ghi lại lần dùng, để `doc_moc` thấy được. Lỗi khi mở thì Windows tự báo.
fn mo(muc: &str) -> bool {
    unsafe {
        let Ok(m) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(muc), None) else { return false };
        let Ok(pidl) = SHGetIDListFromObject(&m) else { return false };
        let mut t = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_LOG_USAGE, lpIDList: pidl.cast(), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let _ = ShellExecuteExW(&mut t);
        CoTaskMemFree(Some(pidl as *const _));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chon_dung_cua_so_dang_phat() {
        let c = |h, ten: &str, ma: Option<&str>, exe: &str| CuaSo { h, ten: ten.into(), ma: ma.map(Into::into), exe: exe.into() };
        let chrome = r"C:\Chrome\chrome.exe";
        let ds = [
            c(1, "Thư đến - Google Chrome", Some("Chrome"), chrome),
            c(2, "Nghe thử Nơi này có anh - Google Chrome", Some("Chrome"), chrome),
            c(3, "(12) Nơi  này có anh | MV - YouTube - Google Chrome", Some("Chrome.Profile2"), chrome),
            c(4, "Nhạc", Some("Chrome._crx_abc"), chrome),
            c(5, "Spotify Premium", None, r"C:\S\Spotify.exe"),
        ];
        let hoi = |ma, bai, cu| cua_so_phat(&ds, ma, bai, cu).map(|(c, k)| (c.h, k));
        assert_eq!(hoi("Chrome", "Nơi này có anh", 0), Some((3, true)), "ho so Chrome khac van nhan ra nho ten bai");
        assert_eq!((hoi("Chrome", "Bài lạ", 0), hoi("Chrome", "Bài lạ", 2)), (Some((1, false)), Some((2, false))));
        assert_eq!((hoi("Spotify.exe", "Bài lạ", 0), hoi("VLC", "a", 0), hoi("Chrome", "", 0)), (Some((5, false)), None, Some((1, false))));
        assert_eq!(ds.iter().map(la_trinh_duyet).collect::<Vec<_>>(), [true, true, true, false, false]);
    }

    #[test]
    fn sua_ten_bi_vo_chu() {
        // Đúng những ký tự trong tên file mà TTYM multi tạo ra trên máy người dùng.
        let vo = "G\u{e1}\u{bb}\u{a1} c\u{c3}\u{a0}i \u{c4}\u{2018}\u{e1}\u{ba}\u{b7}t TTYM multi";
        assert_eq!(chu_vo(vo).as_deref(), Some("Gỡ cài đặt TTYM multi"));
        for dung in ["Gỡ cài đặt TTYM multi", "Paint", "Café", "Übersicht", "Máy tính", "“Ghi chú”", ""] {
            assert_eq!(chu_vo(dung), None, "{dung}");
        }
        let m = |t: &str, ma: &str| (t.to_string(), ma.to_string());
        let mut ds = vec![m(vo, "1"), m("Gỡ cài đặt TTYM multi", "2"), m("Ã\u{a0}", "3")];
        sua_ten(&mut ds);
        assert_eq!(ds, [m("Gỡ cài đặt TTYM multi", "2"), m("à", "3")]);
    }

    fn cs(h: isize, ma: Option<&str>, exe: &str) -> CuaSo {
        CuaSo { h, ten: format!("cua so {h}"), ma: ma.map(Into::into), exe: exe.into() }
    }
    fn gh(muc: &str, ma: Option<&str>, exe: Option<&str>) -> Ghim {
        Ghim { muc: muc.into(), ten: muc.into(), ma: ma.map(Into::into), exe: exe.map(Into::into) }
    }

    #[test]
    fn gom_cua_so_vao_dung_nut() {
        let ghim = [gh("Chrome.lnk", Some("Chrome"), Some(r"C:\c\chrome.exe")), gh("Zalo.lnk", None, Some(r"C:\Z\Zalo.exe"))];
        let mo = [
            cs(1, None, r"C:\Z\Zalo-24.1.2\Zalo.exe"),
            cs(2, Some("chrome"), r"C:\c\chrome.exe"),
            cs(3, Some("Chrome._crx_abc"), r"C:\c\chrome.exe"),
            cs(4, None, r"C:\n\notepad.exe"),
            cs(5, None, r"C:\N\NOTEPAD.exe"),
            cs(6, None, ""),
        ];
        let ds: Vec<_> = gom(&ghim, &mo).into_iter().map(|n| (n.ghim, n.cua_so)).collect();
        assert_eq!(ds, [(true, vec![2]), (true, vec![1]), (false, vec![3]), (false, vec![4, 5]), (false, vec![6])]);
    }

    #[test]
    fn ma_app_la_khong_duoc_dem_di_mo() {
        let n = gom(&[], &[cs(1, Some("x\" /c calc"), r"C:\x.exe"), cs(2, Some("Nha.App!Chinh"), r"C:\y.exe")]);
        assert_eq!((n[0].muc.as_str(), n[1].muc.as_str()), (r"C:\x.exe", r"shell:AppsFolder\Nha.App!Chinh"));
    }

    #[test]
    fn tim_cua_so_theo_ma() {
        let ds = [cs(1, None, r"C:\c\chrome.exe"), cs(2, Some("Nha.App!Chinh"), r"C:\y.exe"), cs(3, None, r"C:\s\Spotify.exe"), cs(4, None, "")];
        assert_eq!(["Chrome", "nha.app!chinh", "Spotify.exe", r"{6D809377}\s\spotify.exe", "Khac", ""].map(|m| cua_so_cua(&ds, m)), [Some(1), Some(2), Some(3), Some(3), None, None]);
    }

    #[test]
    fn tu_ghim_app() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let (np, ex) = (r"C:\Windows\System32\notepad.exe", format!("{APPS}Microsoft.Windows.Explorer"));
        assert_eq!(mo_lai(&ex, r"C:\Windows\explorer.exe").as_deref(), Some(&*ex));
        assert_eq!(mo_lai(&format!("{APPS}Khong.Co.Ma.Nay"), np).as_deref(), Some(np), "ma Windows khong biet thi ghim file chay");
        assert_eq!((mo_lai(&format!("{APPS}Chrome._crx_khongco"), np), mo_lai("", "")), (None, None));
        let g = tu_muc(np).unwrap();
        assert_eq!((g.ma, g.exe.as_deref()), (None, Some(np)));
        assert!(!g.ten.to_lowercase().contains(".exe") && tu_muc(r"C:\khong\co.exe").is_none());
        dat_ghim(&[ex.clone(), np.to_uppercase(), "khong co".into()]);
        assert_eq!((ghim_cua(np), GHIM.lock().unwrap().len(), RIENG.lock().unwrap().as_ref().unwrap().len()), (Some(np.to_uppercase()), 2, 3), "app tam mat thi an di chu khong quen");
        dat_ghim(&[ex]);
        assert_eq!(ghim_cua(np), None);
        // Hết phần dùng chung với bản thật, trả về như lúc chưa sửa.
        *RIENG.lock().unwrap() = None;

        let cua = |ma: Option<&str>, exe: &str| cs(1, ma, exe);
        let ban = gh("a", None, Some(r"C:\Z\app-1.2\Z.exe"));
        assert!(["C:\\Z\\Z.exe", r"C:\Z\Update.exe", r"C:\Z\app-1.3\z.exe"].iter().all(|e| thuoc(&cua(None, e), &ban)) && !thuoc(&cua(None, r"C:\Z\khac.exe"), &ban));
        let web = gh("w", Some("Chrome._crx_a"), Some(r"C:\c\chrome.exe"));
        assert!(thuoc(&cua(Some("chrome._crx_A"), r"C:\c\chrome.exe"), &web) && !thuoc(&cua(None, r"C:\c\chrome.exe"), &web));

        let goc = std::env::temp_dir().join("thanh-rieng-thu-ghim");
        let (trong, ngoai) = (goc.join(r"app-1.2\x.exe"), goc.join("x.exe"));
        std::fs::create_dir_all(trong.parent().unwrap()).unwrap();
        std::fs::write(&trong, "").unwrap();
        let chua = mo_lai("", trong.to_str().unwrap());
        std::fs::write(&ngoai, "").unwrap();
        let co = mo_lai("", trong.to_str().unwrap());
        std::fs::remove_dir_all(goc).unwrap();
        assert!(giong(&chua.unwrap(), trong.to_str().unwrap()) && giong(&co.unwrap(), ngoai.to_str().unwrap()));

        let mut ds = ["a", "da go", "b"].map(String::from);
        doi_cho(&mut ds, "B", "a");
        doi_cho(&mut ds, "b", "khong co");
        assert_eq!(ds, ["b", "da go", "a"]);
    }

    #[test]
    fn tach_danh_sach_ghim() {
        assert_eq!(tach_ghim(&[0, 2, 0, 0, 0, 7, 8, 0, 1, 0, 0, 0, 9, 0xFF]), [&[7u8, 8][..], &[9]]);
        assert!(tach_ghim(&[0, 255, 255, 255, 255, 1]).is_empty() && tach_ghim(&[]).is_empty() && tach_ghim(&[0, 1]).is_empty());
    }

    /// Mở thật một file script không có cửa sổ: cargo test mo_that -- --ignored
    #[test]
    #[ignore]
    fn mo_that() {
        let (vbs, ra) = (std::env::temp_dir().join("thanh rieng thu.vbs"), std::env::temp_dir().join("thanh rieng thu.txt"));
        let _ = std::fs::remove_file(&ra);
        std::fs::write(&vbs, format!("CreateObject(\"Scripting.FileSystemObject\").CreateTextFile(\"{}\").Close", ra.display())).unwrap();
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        assert!(mo(vbs.to_str().unwrap()) && !mo(r"C:\khong\co\that.exe"));
        let co = (0..100).any(|_| ra.exists() || { std::thread::sleep(Duration::from_millis(50)); false });
        let _ = (std::fs::remove_file(vbs), std::fs::remove_file(ra));
        assert!(co);
    }

    /// In ra app ghim và cửa sổ thật trên máy: cargo test xem_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn xem_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let ghim = doc_ghim();
        *GHIM.lock().unwrap() = ghim.clone();
        let start = moi_app();
        let duong_dan: Vec<_> = start.iter().filter(|a| a.1.contains('}') || a.1.contains(':')).map(|a| nhan_dien(&a.1)).collect();
        println!("{} app trong Start, {} co file chay, {} co ma", start.len(), duong_dan.iter().filter(|a| a.1.is_some()).count(), duong_dan.iter().filter(|a| a.0.is_some()).count());
        for (ten, ma) in start {
            if let Some(g) = ghim_cua(&ma) {
                println!("trong Start: {ten} = {}", g.rsplit('\\').next().unwrap());
            }
        }
        let mut m = DangMo::default();
        let t = Instant::now();
        m.cap_nhat();
        let lan1 = t.elapsed();
        m.thay.values_mut().for_each(|t| *t -= Duration::from_secs(9));
        let t = Instant::now();
        (0..20).for_each(|_| m.cap_nhat());
        println!("{} ghim, {} cua so; lan dau {lan1:?}, sau do {:?}", ghim.len(), m.ds.len(), t.elapsed() / 20);
        for n in gom(&ghim, &m.ds) {
            let h = if n.ghim { hinh::tu_shell(&n.muc, 32) } else { hinh::tu_cua_so(n.cua_so[0], 32) };
            let lai = m.ds.iter().find(|c| !n.ghim && c.h == n.cua_so[0]).map(|c| mo_lai(&n.muc, &c.exe) == Some(n.muc.clone()));
            println!("ghim={} cua so={} hinh={:?} ten={:?} mo lai dung muc={lai:?} muc={}", n.ghim, n.cua_so.len(), h.map(|h| h.canh), n.ten, n.muc.replace(&std::env::var("USERPROFILE").unwrap(), "~"));
        }
    }
}
