//! Tìm chỗ của video trong cửa sổ trình duyệt, để cửa sổ nổi chỉ hiện phần đó.
//! Trình duyệt đưa ra vị trí mọi thứ trên trang cho phần mềm trợ năng (UI Automation), nên không phải đoán bằng hình.

use std::sync::Mutex;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;
use windows::core::{BSTR, Result};

/// Tên lớp của thẻ video ở YouTube và hai trình phát hay gặp. Thẻ video của trang khác lẫn với mọi khung khác.
const LOP: [&str; 3] = ["html5-main-video", "vjs-tech", "jw-video"];

/// Cửa sổ, và chỗ của video tính từ góc trên bên trái cửa sổ đó.
pub static VUNG: Mutex<Option<(isize, RECT)>> = Mutex::new(None);

/// Video phải thấy trọn trong trang và đủ to, không thì thà hiện cả cửa sổ.
fn cat(v: RECT, trang: RECT, cs: RECT) -> Option<RECT> {
    const SAI: i32 = 4;
    let tron = v.left >= trang.left - SAI && v.top >= trang.top - SAI && v.right <= trang.right + SAI && v.bottom <= trang.bottom + SAI;
    let r = RECT { left: v.left.max(trang.left) - cs.left, top: v.top.max(trang.top) - cs.top, right: v.right.min(trang.right) - cs.left, bottom: v.bottom.min(trang.bottom) - cs.top };
    (tron && r.right - r.left >= 160 && r.bottom - r.top >= 90).then_some(r)
}

struct Do {
    u: IUIAutomation,
    nho: IUIAutomationCacheRequest,
    la_video: IUIAutomationCondition,
    la_trang: IUIAutomationCondition,
}

impl Do {
    fn mo() -> Result<Do> {
        unsafe {
            let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let nho = u.CreateCacheRequest()?;
            // Thẻ video chỉ có trong cây thô.
            nho.SetTreeFilter(&u.RawViewCondition()?)?;
            nho.AddProperty(UIA_BoundingRectanglePropertyId)?;
            let co = |t: &str| u.CreatePropertyConditionEx(UIA_ClassNamePropertyId, &VARIANT::from(BSTR::from(t)), PropertyConditionFlags_MatchSubstring);
            let la_video = u.CreateOrCondition(&u.CreateOrCondition(&co(LOP[0])?, &co(LOP[1])?)?, &co(LOP[2])?)?;
            let la_trang = u.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from("RootWebArea")))?;
            Ok(Do { u, nho, la_video, la_trang })
        }
    }

    /// Video to nhất đang thấy trọn, và trang chứa nó.
    fn tim(&self, h: HWND, cs: RECT) -> Result<Option<[IUIAutomationElement; 2]>> {
        unsafe {
            let goc = self.u.ElementFromHandle(h)?;
            let Ok(trang) = goc.FindFirstBuildCache(TreeScope_Descendants, &self.la_trang, &self.nho) else { return Ok(None) };
            let ds = trang.FindAllBuildCache(TreeScope_Descendants, &self.la_video, &self.nho)?;
            let khung = trang.CachedBoundingRectangle()?;
            let mut to = None;
            for i in 0..ds.Length()? {
                let v = ds.GetElement(i)?;
                if let Some(r) = cat(v.CachedBoundingRectangle()?, khung, cs) {
                    let rong = (r.right - r.left) * (r.bottom - r.top);
                    if to.as_ref().is_none_or(|t: &(i32, _)| rong > t.0) {
                        to = Some((rong, v));
                    }
                }
            }
            Ok(to.map(|t| [t.1, trang]))
        }
    }
}

/// Phần nhìn thấy của cửa sổ. Hình của DWM tính từ đây, còn `GetWindowRect` thì rộng hơn vài điểm vì gồm cả viền trong suốt.
pub fn cho_cua_so(h: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
    r
}

/// Gửi cửa sổ cần dò, 0 là thôi. Gửi lại cửa sổ cũ là nhờ tìm lại ngay, vì trang vừa đổi.
pub fn chay(bao: impl Fn() + Send + 'static) -> Sender<isize> {
    let (gui, nhan) = channel::<isize>();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut may: Option<Do> = None;
        let (mut h, mut thay, mut hen, mut cho) = (0isize, None::<[IUIAutomationElement; 2]>, Instant::now(), 1u64);
        loop {
            let tin = if h == 0 { nhan.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { nhan.recv_timeout(Duration::from_millis(500)) };
            match tin {
                Ok(moi) => {
                    if moi != h {
                        (h, thay) = (moi, None);
                    }
                    (hen, cho) = (Instant::now(), 1);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let cua = HWND(h as *mut _);
            let mut moi = None;
            if h != 0 && !unsafe { IsIconic(cua) }.as_bool() {
                if may.is_none() {
                    may = Do::mo().ok();
                }
                let Some(d) = &may else { continue };
                let cs = cho_cua_so(cua);
                let doc = |t: &[IUIAutomationElement; 2]| unsafe { Some((t[0].CurrentBoundingRectangle().ok()?, t[1].CurrentBoundingRectangle().ok()?)) }.filter(|(v, _)| v.right > v.left);
                let mut so = thay.as_ref().and_then(doc);
                if so.is_none() {
                    thay = None;
                    if Instant::now() >= hen {
                        // Lần đầu bị hỏi, trình duyệt mới bắt đầu dựng cây trang, nên phải hỏi lại; mãi không có thì thưa dần.
                        thay = d.tim(cua, cs).ok().flatten();
                        hen = Instant::now() + Duration::from_secs(cho);
                        cho = (cho * 2).min(10);
                        so = thay.as_ref().and_then(doc);
                    }
                }
                // Cửa sổ đang bị kéo thì hai số đo không cùng lúc: chờ nhịp sau.
                if cho_cua_so(cua) != cs {
                    continue;
                }
                moi = so.and_then(|(v, trang)| cat(v, trang, cs)).map(|r| (h, r));
            }
            let doi = std::mem::replace(&mut *VUNG.lock().unwrap(), moi) != moi;
            if doi && h != 0 {
                bao();
            }
        }
    });
    gui
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chi_cat_khi_thay_tron_video() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let (trang, cs) = (r(28, 107, 1312, 912), r(20, 20, 1320, 920));
        assert_eq!(cat(r(44, 175, 920, 668), trang, cs), Some(r(24, 155, 900, 648)));
        assert_eq!(cat(r(26, 105, 1314, 830), trang, cs), Some(r(8, 87, 1292, 810)), "lech vai diem thi van tinh, nhung khong lay phan ngoai trang");
        assert_eq!(cat(r(44, 20, 920, 513), trang, cs), None, "da cuon mat mot phan");
        assert_eq!(cat(r(44, 175, 144, 231), trang, cs), None, "nho qua");
        assert_eq!(cat(r(0, 0, 0, 0), trang, cs), None);
    }

    /// Dò cửa sổ Chrome đầu tiên của desktop này trong 8 giây: cargo test do_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn do_that() {
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowTextLengthW, IsWindowVisible};
        use windows::core::w;
        let mut h = HWND::default();
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("Chrome_WidgetWin_1"), None) }.expect("khong co cua so nao");
            if unsafe { IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 16 } {
                break;
            }
        }
        let t = Instant::now();
        let (g, n) = channel();
        let gui = chay(move || _ = g.send(()));
        let _ = gui.send(h.0 as isize);
        while n.recv_timeout(Duration::from_secs(8).saturating_sub(t.elapsed())).is_ok() {
            println!("{:?} cua so {:?} video {:?}", t.elapsed(), cho_cua_so(h), *VUNG.lock().unwrap());
        }
    }
}
