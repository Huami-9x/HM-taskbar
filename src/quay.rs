//! Quay một vùng màn hình ra MP4, kèm tiếng máy đang phát. Chỉ ghi ổ đĩa trong lúc quay; màn hình đứng yên thì
//! hầu như không ghi gì. Cách dùng bộ nén của Windows theo SkyfSnap (MIT, Copyright (c) 2027 @skyf.vn), viết gọn lại.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::FOLDERID_Videos;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, Result};

use crate::he_thong::LAN_LOA;
use crate::anh_chup::{Tam, cao, chup_vao, rong, ten_theo_gio, thu_muc_windows};
use crate::he_thong::loa_dang_dung;

const HINH_MOI_GIAY: u32 = 30;
/// Đơn vị giờ của Windows: 100 ns.
const GIAY: i64 = 10_000_000;
const TIENG: u32 = 48_000;

#[derive(Clone, Copy, PartialEq)]
pub enum Luc {
    Mo,
    /// Đã quay bấy nhiêu giây.
    Dang(u32),
    GhiNot,
}

/// Một lần quay. Bỏ đi là dừng và chờ ghi xong file.
pub struct Quay {
    dung: Arc<AtomicBool>,
    luong: Option<JoinHandle<()>>,
    /// Có hình đầu tiên lúc nào. Mở bộ nén mất gần một giây.
    tu: Arc<OnceLock<Instant>>,
}

impl Quay {
    /// `r` là toạ độ màn hình. `xong` được gọi ở luồng khác khi file đã ghi xong hoặc hỏng.
    pub fn bat(r: RECT, xong: impl FnOnce(std::result::Result<PathBuf, String>) + Send + 'static) -> Quay {
        let dung = Arc::new(AtomicBool::new(false));
        let tu = Arc::new(OnceLock::new());
        let (co, dau) = (dung.clone(), tu.clone());
        let luong = std::thread::spawn(move || {
            xong(thu_muc_video().map(|d| d.join(ten_theo_gio("Quay màn hình", "mp4"))).and_then(|f| match quay(&r, &f, &co, &dau) {
                Ok(()) => Ok(f),
                Err(e) => {
                    let _ = std::fs::remove_file(&f);
                    Err(e.message())
                }
            }))
        });
        Quay { dung, luong: Some(luong), tu }
    }

    pub fn dung(&self) {
        self.dung.store(true, Relaxed);
    }

    pub fn luc(&self) -> Luc {
        match self.tu.get() {
            _ if self.dung.load(Relaxed) => Luc::GhiNot,
            Some(t) => Luc::Dang(t.elapsed().as_secs() as u32),
            None => Luc::Mo,
        }
    }
}

impl Drop for Quay {
    fn drop(&mut self) {
        self.dung();
        if let Some(l) = self.luong.take() {
            let _ = l.join();
        }
    }
}

pub fn thu_muc_video() -> std::result::Result<PathBuf, String> {
    thu_muc_windows(&FOLDERID_Videos)
}

/// Bộ nén H.264 cần cạnh chẵn và không quá nhỏ.
pub fn vua(r: &RECT) -> Option<RECT> {
    let (w, h) = (rong(r) & !1, cao(r) & !1);
    (w >= 64 && h >= 64).then_some(RECT { right: r.left + w, bottom: r.top + h, ..*r })
}

fn kieu(chinh: &GUID, phu: &GUID) -> Result<IMFMediaType> {
    unsafe {
        let k = MFCreateMediaType()?;
        k.SetGUID(&MF_MT_MAJOR_TYPE, chinh)?;
        k.SetGUID(&MF_MT_SUBTYPE, phu)?;
        Ok(k)
    }
}

fn kieu_hinh(phu: &GUID, w: u32, h: u32) -> Result<IMFMediaType> {
    let hai = |a: u32, b: u32| (a as u64) << 32 | b as u64;
    let k = kieu(&MFMediaType_Video, phu)?;
    unsafe {
        k.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        k.SetUINT64(&MF_MT_FRAME_SIZE, hai(w, h))?;
        k.SetUINT64(&MF_MT_FRAME_RATE, hai(HINH_MOI_GIAY, 1))?;
        k.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, hai(1, 1))?;
    }
    Ok(k)
}

fn kieu_tieng(phu: &GUID) -> Result<IMFMediaType> {
    let k = kieu(&MFMediaType_Audio, phu)?;
    unsafe {
        k.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        k.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, TIENG)?;
        k.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    }
    Ok(k)
}

fn mo_file(f: &Path, w: u32, h: u32, co_tieng: bool) -> Result<(IMFSinkWriter, u32, Option<u32>)> {
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 1)?;
        if let Some(a) = &a {
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        }
        let ghi = MFCreateSinkWriterFromURL(&HSTRING::from(f), None, a.as_ref())?;
        let ra = kieu_hinh(&MFVideoFormat_H264, w, h)?;
        ra.SetUINT32(&MF_MT_AVG_BITRATE, (w * h * 2).clamp(2_000_000, 12_000_000))?;
        let hinh = ghi.AddStream(&ra)?;
        let vao = kieu_hinh(&MFVideoFormat_RGB32, w, h)?;
        // Số dương: dòng trên cùng nằm trước, như ảnh chụp.
        vao.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
        ghi.SetInputMediaType(hinh, &vao, None)?;
        let them_tieng = || -> Result<u32> {
            let ra = kieu_tieng(&MFAudioFormat_AAC)?;
            ra.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16_000)?;
            let i = ghi.AddStream(&ra)?;
            let vao = kieu_tieng(&MFAudioFormat_PCM)?;
            vao.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            vao.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, TIENG * 4)?;
            ghi.SetInputMediaType(i, &vao, None)?;
            Ok(i)
        };
        let tieng = if co_tieng { Some(them_tieng()?) } else { None };
        ghi.BeginWriting()?;
        Ok((ghi, hinh, tieng))
    }
}

fn ghi_mau(ghi: &IMFSinkWriter, i: u32, b: &[u8], luc: i64, dai: i64) -> Result<()> {
    unsafe {
        let nho = MFCreateMemoryBuffer(b.len() as u32)?;
        let mut p = std::ptr::null_mut();
        nho.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        nho.Unlock()?;
        nho.SetCurrentLength(b.len() as u32)?;
        let m = MFCreateSample()?;
        m.AddBuffer(&nho)?;
        m.SetSampleTime(luc)?;
        m.SetSampleDuration(dai)?;
        ghi.WriteSample(i, &m)
    }
}

/// Tiếng máy đang phát ra loa. Windows tự đổi sang 16 bit, hai kênh.
struct Tieng(IAudioClient, IAudioCaptureClient);

impl Tieng {
    fn mo() -> Result<Tieng> {
        let k = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: TIENG, nAvgBytesPerSec: TIENG * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
        unsafe {
            let c: IAudioClient = loa_dang_dung()?;
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, GIAY, 0, &k, None)?;
            let doc = c.GetService()?;
            c.Start()?;
            Ok(Tieng(c, doc))
        }
    }

    fn lay(&self, ra: &mut Vec<u8>) -> Result<()> {
        unsafe {
            while self.1.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut co) = (std::ptr::null_mut(), 0, 0);
                self.1.GetBuffer(&mut p, &mut n, &mut co, None, None)?;
                let dai = n as usize * 4;
                if co & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    ra.resize(ra.len() + dai, 0);
                } else {
                    ra.extend_from_slice(std::slice::from_raw_parts(p, dai));
                }
                self.1.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
}

fn quay(r: &RECT, f: &Path, dung: &AtomicBool, dau: &OnceLock<Instant>) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let xong = quay_vong(r, f, dung, dau);
        let _ = MFShutdown();
        xong
    }
}

fn quay_vong(r: &RECT, f: &Path, dung: &AtomicBool, dau: &OnceLock<Instant>) -> Result<()> {
    // Máy không có loa thì vẫn quay, chỉ là không có tiếng.
    let mut loa = Tieng::mo().ok();
    let (ghi, hinh, tieng) = mo_file(f, rong(r) as u32, cao(r) as u32, loa.is_some())?;
    let (mut nay, mut cu) = (Tam::moi(rong(r), cao(r))?, Vec::new());
    let (tu, nhip) = (*dau.get_or_init(Instant::now), Duration::from_secs(1) / HINH_MOI_GIAY);
    let (mut lan, mut da_ghi, mut cho_ghi) = (-GIAY, 0i64, Vec::new());
    // Lần cuối chụp được, đầu vòng trước, lúc mở loa và số lần đổi loa khi đó.
    let (mut chup_luc, mut truoc, mut mo_loa) = (Instant::now(), Instant::now(), (Instant::now(), LAN_LOA.load(Relaxed)));
    while !dung.load(Relaxed) {
        let dau = Instant::now();
        // Máy vừa ngủ dậy, hoặc khoá đã một phút: dừng và giữ phần đã quay, không ghi mãi một hình.
        if dau - std::mem::replace(&mut truoc, dau) > Duration::from_secs(5) || chup_luc.elapsed() > Duration::from_secs(60) {
            break;
        }
        let luc = (tu.elapsed().as_nanos() / 100) as i64;
        // Màn hình khoá hay hộp hỏi quyền admin thì Windows không cho chụp: giữ hình cũ, lát nữa quay tiếp.
        if chup_vao(&nay, r).is_ok() {
            ve_chuot(&nay, r);
            chup_luc = dau;
        }
        // Màn hình không đổi thì mỗi nửa giây ghi một hình là đủ.
        let doi = nay.diem() != &cu[..];
        if doi || luc - lan >= GIAY / 2 {
            // Hết chỗ trên ổ thì dừng và giữ phần đã quay được.
            if ghi_mau(&ghi, hinh, nay.diem(), luc, GIAY / HINH_MOI_GIAY as i64).is_err() {
                break;
            }
            lan = luc;
            if doi {
                cu.clear();
                cu.extend_from_slice(nay.diem());
            }
        }
        if let Some(i) = tieng {
            if loa.as_ref().is_some_and(|l| l.lay(&mut cho_ghi).is_err()) {
                loa = None;
            }
            // Đổi sang loa khác hay vừa rút tai nghe: mỗi giây thử mở lại, hình vẫn quay tiếp.
            let lan_loa = LAN_LOA.load(Relaxed);
            if (loa.is_none() || lan_loa != mo_loa.1) && mo_loa.0.elapsed() > Duration::from_secs(1) {
                (loa, mo_loa) = (Tieng::mo().ok(), (Instant::now(), lan_loa));
            }
            // Lúc im lặng Windows không đưa gì: bù khoảng lặng cho tiếng không chạy trước hình.
            let phai_co = (luc / 10_000 - 200) * TIENG as i64 / 1000;
            let co = da_ghi + cho_ghi.len() as i64 / 4;
            if co < phai_co {
                cho_ghi.resize(cho_ghi.len() + (phai_co - co) as usize * 4, 0);
            }
            if !cho_ghi.is_empty() {
                let n = cho_ghi.len() as i64 / 4;
                if ghi_mau(&ghi, i, &cho_ghi, da_ghi * GIAY / TIENG as i64, n * GIAY / TIENG as i64).is_err() {
                    break;
                }
                da_ghi += n;
                cho_ghi.clear();
            }
        }
        std::thread::sleep(nhip.saturating_sub(dau.elapsed()));
    }
    unsafe {
        // Hình cuối phải kéo dài tới lúc bấm dừng, nhưng không tính thời gian máy ngủ.
        let cuoi = ((tu.elapsed().as_nanos() / 100) as i64).min((lan + GIAY).max(0)).max(lan + 1);
        let _ = ghi_mau(&ghi, hinh, nay.diem(), cuoi, GIAY / HINH_MOI_GIAY as i64);
        if let Some(Tieng(c, _)) = &loa {
            let _ = c.Stop();
        }
        ghi.Finalize()
    }
}

/// Ảnh chụp không có con trỏ chuột, phải tự vẽ vào.
fn ve_chuot(t: &Tam, r: &RECT) {
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_err() || c.flags != CURSOR_SHOWING {
            return;
        }
        let mut i = ICONINFO::default();
        if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
            let _ = DrawIconEx(t.dc, c.ptScreenPos.x - r.left - i.xHotspot as i32, c.ptScreenPos.y - r.top - i.yHotspot as i32, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
            for b in [i.hbmMask, i.hbmColor] {
                let _ = windows::Win32::Graphics::Gdi::DeleteObject(b.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canh_chan_va_du_lon() {
        assert_eq!(vua(&RECT { left: 11, top: 7, right: 112, bottom: 107 }), Some(RECT { left: 11, top: 7, right: 111, bottom: 107 }));
        assert_eq!(vua(&RECT { left: 0, top: 0, right: 63, bottom: 500 }), None);
    }

    /// Quay thật 3 giây góc trên bên trái màn hình: `RA=file.mp4 cargo test quay_that -- --ignored`
    #[test]
    #[ignore = "ghi một file video"]
    fn quay_that() {
        let f = PathBuf::from(std::env::var_os("RA").unwrap());
        let dung = Arc::new(AtomicBool::new(false));
        let co = dung.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            co.store(true, Relaxed);
        });
        quay(&RECT { left: 0, top: 0, right: 640, bottom: 360 }, &f, &dung, &OnceLock::new()).unwrap();
        assert!(f.metadata().unwrap().len() > 1000);
    }
}
