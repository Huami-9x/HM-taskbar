//! Mạng đang dùng và âm lượng. Ngủ cho tới khi Windows báo có đổi.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{Interface, PCWSTR, Result, implement};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Noi {
    #[default]
    Mat,
    Day,
    /// Tên mạng và số vạch, 0 tới 5.
    Wifi(String, u8),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeThong {
    pub noi: Noi,
    /// Phần trăm và có đang tắt tiếng không; None là máy không có loa.
    pub loa: Option<(u32, bool)>,
}

pub static HT: Mutex<HeThong> = Mutex::new(HeThong { noi: Noi::Mat, loa: None });

/// Tăng mỗi khi đổi loa: ai đang giữ một mặt của loa cũ thì xin lại.
pub static LAN_LOA: AtomicU32 = AtomicU32::new(0);

pub enum Tin {
    /// Tăng giảm âm lượng (0,02 là 2%).
    Chinh(f32),
    /// Đặt thẳng mức này, từ 0 tới 1.
    Dat(f32),
    /// Windows báo: âm lượng đổi, đổi loa, mạng đổi.
    Loa,
    DoiLoa,
    Mang,
}

#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Nghe(Sender<Tin>);

impl IAudioEndpointVolumeCallback_Impl for Nghe_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Tin::Loa);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Nghe_Impl {
    fn OnDefaultDeviceChanged(&self, chieu: EDataFlow, vai: ERole, _: &PCWSTR) -> Result<()> {
        if (chieu, vai) == (eRender, eMultimedia) {
            let _ = self.0.send(Tin::DoiLoa);
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Loa đang nghe. Bỏ đi thì phải thôi nghe trước, không thì Windows giữ lại mãi.
struct Loa(IAudioEndpointVolume, IAudioEndpointVolumeCallback);

impl Loa {
    fn mo(tin: &Sender<Tin>) -> Result<Loa> {
        let l = Loa(loa_dang_dung()?, Nghe(tin.clone()).into());
        unsafe { l.0.RegisterControlChangeNotify(&l.1) }?;
        Ok(l)
    }
}

impl Drop for Loa {
    fn drop(&mut self) {
        let _ = unsafe { self.0.UnregisterControlChangeNotify(&self.1) };
    }
}

/// Nghe việc đổi loa. Windows không giữ hộ bộ nghe: thả ra mà chưa thôi nghe thì app sập ở lần báo sau.
struct NgheLoa(IMMDeviceEnumerator, IMMNotificationClient);

impl NgheLoa {
    fn mo(tin: &Sender<Tin>) -> Result<NgheLoa> {
        unsafe {
            let n = NgheLoa(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?, Nghe(tin.clone()).into());
            n.0.RegisterEndpointNotificationCallback(&n.1)?;
            Ok(n)
        }
    }
}

impl Drop for NgheLoa {
    fn drop(&mut self) {
        let _ = unsafe { self.0.UnregisterEndpointNotificationCallback(&self.1) };
    }
}

pub fn chay(bao: impl Fn() + Send + 'static) -> Sender<Tin> {
    let (gui, nhan) = channel();
    let tin = gui.clone();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let g = tin.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = g.send(Tin::Mang);
            Ok(())
        }));
        let (mut ds, mut loa, mut noi, mut them) = (None, None, mang().unwrap_or_default(), 0.0);
        let mut dat = None;
        loop {
            // Lúc vừa đăng nhập, dịch vụ âm thanh có thể chưa lên: lần sau xin lại.
            ds = ds.or_else(|| NgheLoa::mo(&tin).ok());
            let mut muc = None;
            // Loa đang giữ có thể vừa hỏng (dịch vụ âm thanh khởi động lại): xin loa mới rồi thử thêm lần nữa.
            for _ in 0..2 {
                loa = loa.or_else(|| Loa::mo(&tin).ok());
                muc = loa.as_ref().and_then(|l| am_luong(&l.0, dat, them).ok());
                if muc.is_some() {
                    break;
                }
                if loa.take().is_some() {
                    ds = None;
                    LAN_LOA.fetch_add(1, Relaxed);
                }
            }
            (them, dat) = (0.0, None);
            // Windows không báo khi sóng Wi-Fi mạnh yếu, nên cái đó vẫn phải hỏi. Mạng dây thì chỉ xem lại cho chắc.
            let cho = if ds.is_none() || muc.is_none() || noi == Noi::Mat { 5 } else if noi == Noi::Day { 60 } else { 15 };
            let moi = HeThong { noi: noi.clone(), loa: muc };
            if *HT.lock().unwrap() != moi {
                *HT.lock().unwrap() = moi;
                bao();
            }
            match nhan.recv_timeout(Duration::from_secs(cho)) {
                Ok(dau) => {
                    for t in std::iter::once(dau).chain(nhan.try_iter()) {
                        match t {
                            Tin::Chinh(v) => them += v,
                            Tin::Dat(v) => (dat, them) = (Some(v), 0.0),
                            Tin::Loa => {}
                            Tin::DoiLoa => {
                                loa = None;
                                LAN_LOA.fetch_add(1, Relaxed);
                            }
                            Tin::Mang => noi = mang().unwrap_or_default(),
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => noi = mang().unwrap_or_default(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    gui
}

fn mang() -> Result<Noi> {
    let m = NetworkInformation::GetInternetConnectionProfile()?;
    Ok(if m.IsWlanConnectionProfile()? { Noi::Wifi(m.ProfileName()?.to_string_lossy(), m.GetSignalBars().and_then(|v| v.Value()).unwrap_or(5)) } else { Noi::Day })
}

/// Một mặt điều khiển của loa mặc định: chỉnh âm lượng, đo tiếng…
pub fn loa_dang_dung<T: Interface>() -> Result<T> {
    unsafe {
        let ds: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        ds.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

/// Mọi mic đang cắm: `dat` là tắt hay mở, trống thì chỉ xem. Trả về có đang tắt hết không, None là máy không có mic.
pub fn mic(dat: Option<bool>) -> Option<bool> {
    let doc = || -> Result<Option<bool>> {
        unsafe {
            let ds: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let ds = ds.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mut tat = None;
            for i in 0..ds.GetCount()? {
                let v: IAudioEndpointVolume = ds.Item(i)?.Activate(CLSCTX_ALL, None)?;
                if let Some(t) = dat {
                    v.SetMute(t, std::ptr::null())?;
                }
                tat = Some(tat.unwrap_or(true) && v.GetMute()?.as_bool());
            }
            Ok(tat)
        }
    };
    doc().ok().flatten()
}

/// Đặt âm lượng về `dat` nếu có, cộng `them`, rồi trả về mức mới. Tăng tiếng hay đặt mức mới khi đang tắt tiếng
/// thì bật tiếng lại, như của Windows.
fn am_luong(v: &IAudioEndpointVolume, dat: Option<f32>, them: f32) -> Result<(u32, bool)> {
    unsafe {
        if them != 0.0 || dat.is_some() {
            let goc = match dat {
                Some(d) => d,
                None => v.GetMasterVolumeLevelScalar()?,
            };
            v.SetMasterVolumeLevelScalar((goc + them).clamp(0.0, 1.0), std::ptr::null())?;
            if (them > 0.0 || dat.is_some()) && v.GetMute()?.as_bool() {
                v.SetMute(false, std::ptr::null())?;
            }
        }
        Ok(((v.GetMasterVolumeLevelScalar()? * 100.0).round() as u32, v.GetMute()?.as_bool()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Chỉ xem, không đổi âm lượng.
    #[test]
    fn doc_mang_va_loa() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let t = Instant::now();
        let l = loa_dang_dung().and_then(|v| am_luong(&v, None, 0.0));
        println!("loa {l:?} trong {:?}", t.elapsed());
        assert!(l.is_err() || l.unwrap().0 <= 100);
        let t = Instant::now();
        println!("mic tat: {:?} trong {:?}", mic(None), t.elapsed());
        let t = Instant::now();
        let n = mang();
        println!("mang {} trong {:?}", match n { Ok(Noi::Wifi(_, v)) => format!("wifi {v} vach"), Ok(Noi::Day) => "day".into(), _ => "mat".into() }, t.elapsed());
    }

    /// Tắt rồi mở mọi mic, xong trả từng cái về như cũ: cargo test mic_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn mic_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let ds: Vec<IAudioEndpointVolume> = unsafe {
            let ds: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let ds = ds.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE).unwrap();
            (0..ds.GetCount().unwrap()).map(|i| ds.Item(i).unwrap().Activate(CLSCTX_ALL, None).unwrap()).collect()
        };
        let goc: Vec<bool> = ds.iter().map(|v| unsafe { v.GetMute() }.unwrap().as_bool()).collect();
        let kq = (mic(Some(true)), mic(Some(false)));
        for (v, t) in ds.iter().zip(&goc) {
            unsafe { v.SetMute(*t, std::ptr::null()) }.unwrap();
        }
        println!("{} mic, truoc {goc:?}, tat va mo: {kq:?}", ds.len());
        assert_eq!(kq, if ds.is_empty() { (None, None) } else { (Some(true), Some(false)) });
    }

    /// App khác đổi âm lượng thì biết ngay. Đổi 2% rồi trả lại: cargo test nghe_doi_am_luong -- --ignored --nocapture
    #[test]
    #[ignore]
    fn nghe_doi_am_luong() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (g, n) = channel();
        let gui = chay(move || _ = g.send(()));
        let cho = |so: u32| {
            let t = Instant::now();
            while HT.lock().unwrap().loa.is_none_or(|l| l.0 != so) {
                n.recv_timeout(Duration::from_secs(3)).expect("khong thay Windows bao");
            }
            t.elapsed()
        };
        let v: IAudioEndpointVolume = loa_dang_dung().unwrap();
        let goc = unsafe { v.GetMasterVolumeLevelScalar() }.unwrap();
        let so = |m: f32| (m * 100.0).round() as u32;
        cho(so(goc));
        let khac = if goc > 0.5 { goc - 0.02 } else { goc + 0.02 };
        unsafe { v.SetMasterVolumeLevelScalar(khac, std::ptr::null()) }.unwrap();
        let a = cho(so(khac));
        unsafe { v.SetMasterVolumeLevelScalar(goc, std::ptr::null()) }.unwrap();
        println!("biet sau {a:?} va {:?}", cho(so(goc)));
        gui.send(Tin::DoiLoa).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!((HT.lock().unwrap().loa.unwrap().0, LAN_LOA.load(Relaxed)), (so(goc), 1));
    }
}
