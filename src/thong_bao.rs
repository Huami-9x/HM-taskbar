//! Thông báo của Windows. Windows không báo cho app không có danh tính gói, nên app canh lúc bảng thông báo
//! của Windows sắp hiện: dời nó ra ngoài màn hình và đọc thông báo mới đúng lúc đó. Nhờ vậy không phải hỏi
//! đều đặn, và app nào bị tắt thông báo hay Windows đang ở chế độ Không làm phiền thì ở đây cũng im.
//! Cách đọc nội dung theo PixelPerch (MIT, Copyright Rover1218), rút gọn.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use windows::UI::Notifications::Management::{UserNotificationListener as Nghe, UserNotificationListenerAccessStatus as Quyen};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::nhac::bay_gio;
use crate::ung_dung::pid_cua;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThongBao {
    pub id: u32,
    /// Mã app, để lấy hình và mở app.
    pub ma: String,
    pub app: String,
    pub tieu_de: String,
    pub noi_dung: String,
    /// Lời nhắn của chính app: file mở ra khi bấm, trống thì không có nút. Thông báo của Windows thì để `None`.
    pub tep: Option<String>,
    /// Lời nhắc việc, hẹn vào giây này: ở lại trên viên thuốc cho tới khi bấm.
    pub nhac: Option<i64>,
}

pub enum Viec {
    /// Bảng của Windows vừa hiện: chờ tới khi đọc được thông báo mới.
    Doc,
    /// Bảng vẫn còn đó: xem có cái nào tới thêm. Windows chiếu chúng nối nhau trong cùng một bảng mà không phát tín hiệu nào.
    XemThem,
    /// Người dùng đã xem: xoá khỏi danh sách của Windows.
    Xoa(u32),
    XoaHet,
    /// Đọc hết vào `TAT` rồi báo cho cửa sổ này.
    Xem(isize),
}

/// Thông báo mới đang chờ hiện.
pub static HANG: Mutex<VecDeque<ThongBao>> = Mutex::new(VecDeque::new());
/// Mọi thông báo Windows còn giữ, mới nhất trước, kèm lúc tới (giây tính từ 1970). Chỉ có trong lúc bảng của app đang mở.
pub static TAT: Mutex<Vec<(i64, ThongBao)>> = Mutex::new(Vec::new());
/// Windows có cho đọc thông báo không. Không thì để yên bảng của Windows.
pub static DUOC: AtomicBool = AtomicBool::new(false);

/// Dồn dập quá thì chỉ hiện mấy cái mới nhất; mọi cái vẫn nằm trong danh sách của Windows.
const TOI_DA: usize = 5;

/// `bao` nhận số thông báo vừa đọc được.
pub fn chay(bao: impl Fn(usize) + Send + 'static) -> Sender<Viec> {
    let (gui, nhan) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // Lúc vừa đăng nhập, dịch vụ thông báo của Windows có thể chưa lên.
        let Some(l) = (0..30).find_map(|i| {
            std::thread::sleep(Duration::from_secs(if i == 0 { 0 } else { 2 }));
            Nghe::Current().ok()
        }) else { return };
        if l.GetAccessStatus() != Ok(Quyen::Allowed) {
            return;
        }
        DUOC.store(true, Relaxed);
        let mut thay = HashSet::new();
        for v in nhan {
            match v {
                Viec::Xoa(id) => _ = l.RemoveNotification(id),
                Viec::XoaHet => _ = l.ClearNotifications(),
                Viec::Xem(h) => {
                    *TAT.lock().unwrap() = doc_het(&l).unwrap_or_default();
                    crate::gui(h, crate::bang_tin::TIN_MOI);
                }
                Viec::Doc | Viec::XemThem => {
                    // Bảng của Windows có thể hiện trước khi danh sách kịp cập nhật.
                    let lan = if matches!(v, Viec::Doc) { 8 } else { 1 };
                    let (tu, mut so) = (bay_gio() - 100_000_000, 0);
                    for i in 1..=lan {
                        let moi = doc_moi(&l, &mut thay, tu).unwrap_or_default();
                        so = moi.len();
                        if so > 0 {
                            let mut h = HANG.lock().unwrap();
                            h.extend(moi);
                            let thua = h.len().saturating_sub(TOI_DA);
                            h.drain(..thua);
                            break;
                        }
                        if i < lan {
                            std::thread::sleep(Duration::from_millis(150));
                        }
                    }
                    if so > 0 || lan > 1 {
                        bao(so);
                    }
                }
            }
        }
    });
    gui
}

/// Thông báo tạo từ lúc `tu` mà chưa thấy, cũ trước mới sau.
fn doc_moi(l: &Nghe, thay: &mut HashSet<u32>, tu: i64) -> Result<Vec<ThongBao>> {
    let mut ds = Vec::new();
    let mut con = HashSet::new();
    for n in l.GetNotificationsAsync(NotificationKinds::Toast)?.join()? {
        let (id, luc) = (n.Id()?, n.CreationTime()?.universal_time);
        con.insert(id);
        if luc >= tu && !thay.contains(&id) && let Ok(t) = doc(&n, id) {
            ds.push((luc, t));
        }
    }
    *thay = con;
    ds.sort_by_key(|d| d.0);
    Ok(ds.into_iter().map(|d| d.1).collect())
}

fn doc_het(l: &Nghe) -> Result<Vec<(i64, ThongBao)>> {
    let mut ds = Vec::new();
    for n in l.GetNotificationsAsync(NotificationKinds::Toast)?.join()? {
        let luc = n.CreationTime()?.universal_time / 10_000_000 - 11_644_473_600;
        if let Ok(t) = doc(&n, n.Id()?) {
            ds.push((luc, t));
        }
    }
    ds.sort_by_key(|d| std::cmp::Reverse(d.0));
    Ok(ds)
}

fn doc(n: &UserNotification, id: u32) -> Result<ThongBao> {
    let a = n.AppInfo()?;
    let app = a.DisplayInfo().and_then(|d| d.DisplayName()).map(|t| t.to_string_lossy()).unwrap_or_default();
    let ma = a.AppUserModelId().map(|t| t.to_string_lossy()).unwrap_or_default();
    let dong: Vec<String> = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)
        .and_then(|b| b.GetTextElements())
        .map(|ds| ds.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string_lossy()).collect())
        .unwrap_or_default();
    Ok(dat(id, ma, app, &dong))
}

/// Dòng đầu là tiêu đề, còn lại là nội dung. App ngân hàng và ví thì chỉ giữ tên app.
fn dat(id: u32, ma: String, app: String, dong: &[String]) -> ThongBao {
    let gon = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut d = dong.iter().map(|t| gon(t)).filter(|t| !t.is_empty());
    let tieu_de = d.next().unwrap_or_default();
    let app = gon(&app);
    if rieng_tu(&app) || rieng_tu(&ma) || rieng_tu(&tieu_de) {
        return ThongBao { id, ma, app, tieu_de: String::new(), noi_dung: "Nội dung đã ẩn".into(), tep: None, nhac: None };
    }
    ThongBao { id, ma, app, tieu_de, noi_dung: d.collect::<Vec<_>>().join(" "), tep: None, nhac: None }
}

/// App ngân hàng hay ví tiền. Xem cả tiêu đề, vì thông báo từ điện thoại và trang web ghi tên app ở đó.
fn rieng_tu(t: &str) -> bool {
    const DOAN: [&str; 19] = ["bank", "ngân hàng", "ví điện tử", "vietcom", "vietin", "techcom", "momo", "zalopay", "shopeepay", "vnpay", "viettelpay", "viettel money", "vnptmoney", "smartpay", "paypal", "payoneer", "binance", "metamask", "wallet"];
    const TU: [&str; 14] = ["vcb", "bidv", "acb", "vib", "ocb", "shb", "msb", "scb", "hdb", "vpb", "tcb", "mbb", "cake", "wise"];
    let t = t.to_lowercase();
    DOAN.iter().any(|d| t.contains(d)) || t.split(|c: char| !c.is_alphanumeric()).any(|t| TU.contains(&t))
}

// ---- bảng thông báo của Windows ----

/// Chỗ để bảng của Windows khi không cho hiện. Lần sau Windows tự đặt nó về góc màn hình.
const NGOAI: i32 = -9000;
/// Mỗi thông báo thường tự đi sau số giây người dùng đặt trong Windows (thường là 5) cộng gần 2 giây trượt ra vào,
/// nhiều cái thì Windows chiếu lần lượt. Còn ở lâu hơn là báo thức hay cuộc gọi: phải trả lại để bấm được nút của nó.
fn lau() -> Duration {
    let mut giay = 5u32;
    let _ = unsafe { SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, Some((&raw mut giay).cast()), Default::default()) };
    Duration::from_secs(giay as u64 + 3)
}

static THANH: AtomicIsize = AtomicIsize::new(0);
static TIN: AtomicIsize = AtomicIsize::new(0);

/// Canh bảng thông báo của Windows. Buông ra thì bảng hiện như thường.
pub struct Bang {
    cua: HWND,
    moc: [HWINEVENTHOOK; 2],
    giau_luc: Option<Instant>,
    /// Lần hiện này đã đọc được mấy thông báo.
    so: u32,
    /// Đã trả bảng này về, để yên tới khi nó tự đi.
    da_tra: bool,
}

/// shortcut: nhận ra bảng bằng tên cửa sổ tiếng Anh và tiếng Việt; Windows dùng tiếng khác thì thêm tên vào đây.
fn cua_bang() -> Option<HWND> {
    [w!("New notification"), w!("Thông báo mới")].into_iter().find_map(|t| unsafe { FindWindowExW(None, None, w!("Windows.UI.Core.CoreWindow"), t) }.ok())
}

fn dang_hien(h: HWND) -> bool {
    let mut an = 0u32;
    unsafe { IsWindowVisible(h).as_bool() && DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut an).cast(), 4).is_ok() && an == 0 }
}

impl Bang {
    /// Bảng có động tĩnh thì gửi `tin` cho cửa sổ `thanh`.
    pub fn moi(thanh: HWND, tin: u32) -> Bang {
        THANH.store(thanh.0 as isize, Relaxed);
        TIN.store(tin as isize, Relaxed);
        Bang { cua: HWND::default(), moc: Default::default(), giau_luc: None, so: 0, da_tra: false }
    }

    /// Bảng vừa hiện hay vừa bị Windows đặt lại chỗ: dời ra ngoài. Trả về true nếu cần đọc thông báo mới.
    pub fn vua_dong(&mut self) -> bool {
        if !dang_hien(self.cua) {
            (self.giau_luc, self.so, self.da_tra) = (None, 0, false);
            return false;
        }
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.cua, &mut r) };
        if self.da_tra || r.left <= NGOAI {
            return false;
        }
        self.giau_luc.get_or_insert_with(Instant::now);
        self.dat(NGOAI, 0);
        true
    }

    /// Đọc xong. Bảng hiện mà không đọc được gì thì trả nó lại, kẻo người dùng mất thông báo.
    pub fn doc_xong(&mut self, so: u32) {
        self.so += so;
        if self.so == 0 {
            self.tra();
        }
    }

    fn dat(&self, x: i32, y: i32) {
        let _ = unsafe { SetWindowPos(self.cua, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    /// Đưa bảng về góc dưới bên phải như Windows vẫn đặt.
    pub fn tra(&mut self) {
        if self.giau_luc.take().is_some() && dang_hien(self.cua) {
            self.da_tra = true;
            let (mut v, mut r) = (RECT::default(), RECT::default());
            unsafe {
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut v).cast()), Default::default());
                let _ = GetWindowRect(self.cua, &mut r);
            }
            self.dat(v.right - (r.right - r.left), v.bottom - (r.bottom - r.top));
        }
    }

    /// Cửa sổ của bảng đổi khi Windows mở lại phần đó. Trả về việc đọc cần làm, nếu có.
    pub fn moi_giay(&mut self) -> Option<Viec> {
        if self.giau_luc.is_some_and(|t| t.elapsed() > lau() * self.so.max(1)) {
            self.tra();
        }
        let h = cua_bang()?;
        if h != self.cua {
            self.dat_moc(h);
        }
        if self.vua_dong() { Some(Viec::Doc) } else { self.giau_luc.map(|_| Viec::XemThem) }
    }

    fn dat_moc(&mut self, h: HWND) {
        self.bo_moc();
        self.cua = h;
        let moc = |tu: u32, den: u32| unsafe { SetWinEventHook(tu, den, None, Some(dong_tinh), pid_cua(h), 0, WINEVENT_OUTOFCONTEXT) };
        self.moc = [moc(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED), moc(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE)];
    }

    fn bo_moc(&mut self) {
        for m in std::mem::take(&mut self.moc) {
            let _ = unsafe { UnhookWinEvent(m) };
        }
    }
}

impl Drop for Bang {
    fn drop(&mut self) {
        self.bo_moc();
        self.tra();
    }
}

extern "system" fn dong_tinh(_: HWINEVENTHOOK, _: u32, h: HWND, vat: i32, con: i32, _: u32, _: u32) {
    if vat == OBJID_WINDOW.0 && con == 0 && cua_bang() == Some(h) {
        let _ = unsafe { PostMessageW(Some(HWND(THANH.load(Relaxed) as *mut _)), TIN.load(Relaxed) as u32, WPARAM(0), LPARAM(0)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_noi_dung_ngan_hang_va_vi() {
        let t = |app: &str, ma: &str, dong: &[&str]| dat(1, ma.into(), app.into(), &dong.iter().map(|d| d.to_string()).collect::<Vec<_>>());
        for (app, ma, dau) in [("VCB Digibank", "", "Số dư"), ("MoMo", "", "Bạn nhận 50.000đ"), ("Chrome", "Chrome", "Techcombank"), ("Phone Link", "x", "ACB ONE"), ("App", "com.zalopay.app", "a"), ("Ngân hàng số", "", "b")] {
            let k = t(app, ma, &[dau, "TK 0123 +500.000 VND"]);
            assert_eq!((k.app.as_str(), k.tieu_de.as_str(), k.noi_dung.as_str()), (app, "", "Nội dung đã ẩn"), "{app}");
        }
        let z = t("Zalo", "com.vng.zalo", &["Mẹ", "", " Tối nay\nvề ăn cơm ", "nhé"]);
        assert_eq!((z.tieu_de.as_str(), z.noi_dung.as_str()), ("Mẹ", "Tối nay về ăn cơm nhé"));
        for khac in ["Likewise", "Vibe", "Pancake", "Discord", "Outlook"] {
            assert!(!rieng_tu(khac), "{khac}");
        }
        assert_eq!(t("Zalo", "", &[]).noi_dung, "");
    }
}
