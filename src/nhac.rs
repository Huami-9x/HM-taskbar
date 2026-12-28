//! Bài đang phát ở bất kỳ app nào (trình duyệt, Spotify…), qua bộ điều khiển nhạc của Windows.
//! Cách đọc bài và ảnh bìa tới trễ theo PixelPerch (MIT, Copyright Rover1218), rút gọn.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Phien, GlobalSystemMediaTransportControlsSessionManager as QuanLy, GlobalSystemMediaTransportControlsSessionMediaProperties as ThongTin,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as TrangThai,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{Interface, Result};

use crate::he_thong::{LAN_LOA, loa_dang_dung};
use crate::hinh::{self, Anh};

/// Ảnh bìa lưu gấp đôi cỡ hiện trên thanh, để màn hình phóng to vẫn nét.
const CANH_BIA: u32 = 72;

#[derive(Clone, Debug)]
pub struct Nhac {
    pub ten: String,
    pub nghe_si: String,
    /// App đang phát.
    pub ma: String,
    pub bia: Option<Arc<Anh>>,
    pub dang: bool,
    /// Độ dài, mili giây; 0 là app không nói (phát trực tiếp).
    pub dai: u64,
    /// App cho nhảy tới chỗ khác trong bài.
    pub tua: bool,
    /// Lúc `luc` thì bài ở mili giây thứ `goc`.
    goc: u64,
    luc: Instant,
}

impl Nhac {
    pub fn vi_tri(&self) -> u64 {
        let v = self.goc + if self.dang { self.luc.elapsed().as_millis() as u64 } else { 0 };
        if self.dai > 0 { v.min(self.dai) } else { v }
    }

    /// Vừa tua: hiện ngay chỗ mới, không đợi app báo.
    pub fn nhay(&mut self, ms: u64) {
        (self.goc, self.luc) = (ms, Instant::now());
    }

    /// Có gì đáng vẽ lại không, trừ vị trí đang chạy.
    fn khac(&self, cu: &Nhac) -> bool {
        (&self.ten, &self.nghe_si, &self.bia, self.dang, self.dai) != (&cu.ten, &cu.nghe_si, &cu.bia, cu.dang, cu.dai) || self.vi_tri().abs_diff(cu.vi_tri()) > 1500
    }
}

pub enum Lenh {
    Lui,
    Phat,
    Toi,
    /// Nhảy tới mili giây thứ mấy của bài.
    Tua(u64),
    /// Windows báo: đổi bài hay ảnh bìa; đổi app hay phát, dừng; đổi vị trí trong bài.
    Bai,
    Xem,
    ViTri,
}

pub static NHAC: Mutex<Option<Nhac>> = Mutex::new(None);
/// Viên thuốc đang vẽ sóng nhạc nên cần biết tiếng to nhỏ.
pub static CAN_SONG: AtomicBool = AtomicBool::new(false);
static DINH: AtomicU32 = AtomicU32::new(0);

/// Tiếng đang to tới đâu, 0 tới 1.
pub fn dinh() -> f32 {
    f32::from_bits(DINH.load(Relaxed))
}

/// Windows báo thì mới đọc lại, và nửa phút một lần cho chắc: app nào quên báo thì cũng không sai lâu.
pub fn chay(bao: impl Fn() + Send + 'static) -> Sender<Lenh> {
    const GIAY: Duration = Duration::from_secs(1);
    let (gui, nhan) = channel();
    let tin = gui.clone();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut quan_ly: Option<QuanLy> = None;
        let mut d = Doc::default();
        // Lần đọc vừa rồi, và lần đọc tới.
        let (mut xem, mut hen, mut dang) = (Instant::now(), Instant::now(), false);
        let mut tieng: Option<(u32, IAudioMeterInformation)> = None;
        loop {
            if Instant::now() >= hen {
                if quan_ly.is_none() {
                    d.nghe.clear();
                    quan_ly = QuanLy::RequestAsync().and_then(|v| v.join()).inspect(|q| nghe_quan_ly(q, &tin)).ok();
                }
                let moi = match quan_ly.as_ref().map(|q| d.doc(q, &tin)) {
                    Some(Ok(n)) => n,
                    // Dịch vụ nhạc của Windows vừa khởi động lại: lần sau xin lại.
                    _ => {
                        quan_ly = None;
                        None
                    }
                };
                let doi = match (&moi, &*NHAC.lock().unwrap()) {
                    (Some(m), Some(c)) => m.khac(c),
                    (m, c) => m.is_some() != c.is_some(),
                };
                if moi.is_none() {
                    d.han_bia = None;
                }
                dang = moi.as_ref().is_some_and(|n| n.dang);
                *NHAC.lock().unwrap() = moi;
                if doi {
                    bao();
                }
                xem = Instant::now();
                hen = xem + if quan_ly.is_none() || d.han_bia.is_some() { GIAY } else { 30 * GIAY };
            }
            tieng = if dang && CAN_SONG.load(Relaxed) {
                let lan = LAN_LOA.load(Relaxed);
                tieng.filter(|t| t.0 == lan).or_else(|| Some((lan, loa_dang_dung().ok()?))).filter(|t| match unsafe { t.1.GetPeakValue() } {
                    Ok(v) => { DINH.store(v.to_bits(), Relaxed); true }
                    Err(_) => false,
                })
            } else {
                None
            };
            // Đang phát thì mỗi giây ngó xem viên thuốc có cần sóng không, không đọc gì thêm.
            let nhip = if tieng.is_some() { Duration::from_millis(50) } else if dang { GIAY } else { Duration::MAX };
            let sau = |ms| Instant::now() + Duration::from_millis(ms);
            match nhan.recv_timeout(hen.saturating_duration_since(Instant::now()).min(nhip)) {
                Ok(Lenh::Bai) => {
                    d.han_bia = Some(sau(2000));
                    hen = hen.min(sau(100));
                }
                // Chờ một nhịp để gom các tin tới dồn dập.
                Ok(Lenh::Xem) => hen = hen.min(sau(100)),
                // Có app báo vị trí liên tục; vị trí thì app tự đếm được nên mỗi giây xem lại nhiều nhất một lần.
                Ok(Lenh::ViTri) => hen = hen.min(xem + GIAY),
                Ok(l) => {
                    d.lam(l);
                    // App cần một lúc mới báo bài mới.
                    hen = hen.min(sau(200));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    gui
}

fn nghe_quan_ly(q: &QuanLy, tin: &Sender<Lenh>) {
    let (a, b) = (tin.clone(), tin.clone());
    let _ = q.SessionsChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Lenh::Xem); Ok(()) }));
    let _ = q.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Lenh::Xem); Ok(()) }));
}

fn nghe_phien(p: &Phien, tin: &Sender<Lenh>) {
    let (a, b, c) = (tin.clone(), tin.clone(), tin.clone());
    let _ = p.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Lenh::Bai); Ok(()) }));
    let _ = p.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Lenh::Xem); Ok(()) }));
    let _ = p.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = c.send(Lenh::ViTri); Ok(()) }));
}

/// Giữ app đang theo nếu nó còn phát, rồi tới app Windows coi là chính, rồi app bất kỳ đang phát.
/// Không app nào phát thì vẫn giữ app cũ, để nút phát bấm đúng chỗ.
fn chon(dang: &[bool], cu: Option<usize>, chinh: Option<usize>) -> Option<usize> {
    let phat = |i: &usize| dang[*i];
    cu.filter(phat).or(chinh.filter(phat)).or_else(|| (0..dang.len()).find(phat)).or(cu).or(chinh).or((!dang.is_empty()).then_some(0))
}

#[derive(Default)]
struct Doc {
    phien: Option<Phien>,
    /// Các app đang nghe. Bỏ ra khỏi đây là thôi nghe.
    nghe: Vec<Phien>,
    /// Bài của ảnh bìa đang giữ, và xem lại ảnh tới lúc nào.
    bai: (String, String),
    bia: Option<Arc<Anh>>,
    han_bia: Option<Instant>,
    /// Vị trí app báo lần trước. Báo y như cũ thì đếm tiếp từ mốc đã có.
    moc: Option<((i64, i64, bool), u64, Instant)>,
}

impl Doc {
    fn lam(&mut self, l: Lenh) {
        let Some(p) = &self.phien else { return };
        let _ = match l {
            Lenh::Lui => p.TrySkipPreviousAsync(),
            Lenh::Phat => p.TryTogglePlayPauseAsync(),
            Lenh::Toi => p.TrySkipNextAsync(),
            Lenh::Tua(ms) => {
                let dau = p.GetTimelineProperties().and_then(|t| t.StartTime()).map_or(0, |t| t.duration);
                if let Some(m) = &mut self.moc {
                    (m.1, m.2) = (ms, Instant::now());
                }
                p.TryChangePlaybackPositionAsync(dau + ms as i64 * 10_000)
            }
            Lenh::Bai | Lenh::Xem | Lenh::ViTri => return,
        };
    }

    fn doc(&mut self, q: &QuanLy, tin: &Sender<Lenh>) -> Result<Option<Nhac>> {
        let tat: Vec<Phien> = q.GetSessions()?.into_iter().collect();
        self.nghe.retain(|p| tat.contains(p));
        for p in &tat {
            if !self.nghe.contains(p) {
                nghe_phien(p, tin);
                self.nghe.push(p.clone());
            }
        }
        let trang = |p: &Phien| p.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).unwrap_or(TrangThai::Closed);
        let ds: Vec<(Phien, TrangThai)> = tat.into_iter().map(|p| { let t = trang(&p); (p, t) }).filter(|(_, t)| ![TrangThai::Closed, TrangThai::Stopped].contains(t)).collect();
        let tim = |p: &Phien| ds.iter().position(|d| d.0 == *p);
        let dang: Vec<bool> = ds.iter().map(|d| d.1 == TrangThai::Playing).collect();
        let i = chon(&dang, self.phien.as_ref().and_then(tim), q.GetCurrentSession().ok().as_ref().and_then(tim));
        self.phien = i.map(|i| ds[i].0.clone());
        let (Some(i), Some(p)) = (i, &self.phien) else { return Ok(None) };
        // App đang đóng thì hỏi gì cũng lỗi; lần sau xem lại.
        let Ok(t) = p.TryGetMediaPropertiesAsync().and_then(|v| v.join()) else { return Ok(None) };
        let bai = (chu(t.Title()), chu(t.Artist()));
        if bai.0.is_empty() {
            return Ok(None);
        }
        if bai != self.bai {
            // Có app không báo giờ của bài mới, nên không được tính tiếp từ mốc của bài cũ.
            (self.bai, self.han_bia, self.moc) = (bai.clone(), Some(Instant::now() + Duration::from_secs(2)), None);
        }
        // App hay báo tên bài trước, ảnh sau, nên xem lại ảnh trong hai giây đầu.
        if let Some(han) = self.han_bia {
            let het = Instant::now() >= han;
            let moi = bia(&t).ok();
            if moi.is_some() || het {
                self.bia = moi;
            }
            if het {
                self.han_bia = None;
            }
        }
        let (vi_tri, dai, bao_luc) = p.GetTimelineProperties().and_then(|t| Ok((t.Position()?.duration - t.StartTime()?.duration, t.EndTime()?.duration - t.StartTime()?.duration, t.LastUpdatedTime()?.universal_time))).unwrap_or_default();
        let khoa = (vi_tri, bao_luc, dang[i]);
        if self.moc.is_none_or(|m| m.0 != khoa) {
            // App báo vị trí từ lúc `bao_luc` (100 ns, tính từ năm 1601); bài đã chạy thêm từ đó.
            let qua = if dang[i] { bay_gio() - bao_luc } else { 0 };
            let qua = if (0..36_000_000_000).contains(&qua) { qua } else { 0 };
            self.moc = Some((khoa, ((vi_tri + qua).max(0) / 10_000) as u64, Instant::now()));
        }
        let (_, goc, luc) = self.moc.unwrap();
        let tua = p.GetPlaybackInfo().and_then(|i| i.Controls()).and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false);
        let n = Nhac { tua, ten: bai.0, nghe_si: bai.1, ma: chu(p.SourceAppUserModelId()), bia: self.bia.clone(), dang: dang[i], dai: (dai.max(0) / 10_000) as u64, goc, luc };
        // Video chạy hết rồi mà app để nguyên ở trạng thái dừng: coi như không còn gì để phát.
        let het = !n.dang && n.dai > 0 && n.vi_tri() + 500 >= n.dai;
        Ok((!het).then_some(n))
    }
}

/// Bây giờ theo đơn vị của Windows: 100 ns, tính từ năm 1601.
pub fn bay_gio() -> i64 {
    (SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

fn chu(t: Result<windows::core::HSTRING>) -> String {
    t.map(|t| t.to_string_lossy().split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

fn bia(t: &ThongTin) -> Result<Arc<Anh>> {
    let l = t.Thumbnail()?.OpenReadAsync()?.join()?;
    // Ảnh bìa chỉ vài trăm KB; to bất thường thì bỏ.
    if l.Size()? > 8 << 20 { Err(windows::core::Error::empty()) } else { hinh::tu_luong(&l.cast()?, CANH_BIA, 12.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chon_app_dang_phat() {
        assert_eq!(chon(&[], None, None), None);
        assert_eq!(chon(&[false, true], Some(0), Some(0)), Some(1), "app khac vua phat");
        assert_eq!(chon(&[true, true], Some(1), Some(0)), Some(1), "dang theo app nao thi giu");
        assert_eq!(chon(&[true, true], None, Some(1)), Some(1));
        assert_eq!(chon(&[false, false], Some(1), Some(0)), Some(1), "tam dung thi giu app cu");
        assert_eq!(chon(&[false, false], None, None), Some(0));
    }

    #[test]
    fn vi_tri_chay_theo_gio() {
        let n = |dang, dai| Nhac { ten: "a".into(), nghe_si: String::new(), ma: String::new(), bia: None, dang, dai, tua: true, goc: 10_000, luc: Instant::now() - Duration::from_secs(5) };
        assert_eq!((n(true, 60_000).vi_tri() / 1000, n(false, 60_000).vi_tri(), n(true, 12_000).vi_tri()), (15, 10_000, 12_000));
        assert!(!n(true, 60_000).khac(&n(true, 60_000)) && n(true, 60_000).khac(&n(false, 60_000)));
        assert!((bay_gio() - 134_000_000_000_000_000).abs() < 40_000_000_000_000_000);
    }

    /// Bài đang phát trên máy này: cargo test nhac_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn nhac_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let q = QuanLy::RequestAsync().unwrap().join().unwrap();
        let (mut d, (g, _n)) = (Doc::default(), channel());
        for _ in 0..4 {
            let t = Instant::now();
            let n = d.doc(&q, &g).unwrap();
            println!("{:?}: {}", t.elapsed(), n.map_or("khong co gi".into(), |n| format!("ten {} chu, nghe si {} chu, app {}, bia {:?}, dang {}, {}/{} ms", n.ten.chars().count(), n.nghe_si.chars().count(), n.ma, n.bia, n.dang, n.vi_tri(), n.dai)));
        }
    }

    /// In ra mỗi lần app thấy nhạc đổi, trong 14 giây: cargo test nghe_nhac -- --ignored --nocapture
    #[test]
    #[ignore]
    fn nghe_nhac() {
        let gio = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() % 100_000;
        let het = Instant::now() + Duration::from_secs(14);
        let (g, n) = channel();
        let _gui = chay(move || _ = g.send(()));
        while n.recv_timeout(het.saturating_duration_since(Instant::now())).is_ok() {
            println!("{} app thay: {}", gio(), NHAC.lock().unwrap().as_ref().map_or("het nhac".into(), |n| format!("ten {} chu, bia {}, dang phat {}, {} ms", n.ten.chars().count(), n.bia.is_some(), n.dang, n.vi_tri())));
        }
    }
}
