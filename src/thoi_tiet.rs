//! Thời tiết từ Open-Meteo (miễn phí, không cần tài khoản). Chỉ hỏi khi người dùng đã chọn nơi,
//! và chỉ gửi đi toạ độ làm tròn của thành phố đó.

use std::sync::Mutex;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use windows::Data::Json::JsonObject;
use windows::Foundation::Uri;
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheWriteBehavior};
use windows::Web::Http::HttpClient;
use windows::core::{HSTRING, Result, h};

pub const NOI: [(&str, f32, f32); 16] = [
    ("Hà Nội", 21.03, 105.85),
    ("TP. Hồ Chí Minh", 10.78, 106.70),
    ("Đà Nẵng", 16.07, 108.22),
    ("Hải Phòng", 20.86, 106.68),
    ("Cần Thơ", 10.03, 105.78),
    ("Huế", 16.46, 107.59),
    ("Nha Trang", 12.24, 109.19),
    ("Đà Lạt", 11.94, 108.44),
    ("Vinh", 18.68, 105.68),
    ("Thanh Hoá", 19.81, 105.78),
    ("Hạ Long", 20.95, 107.08),
    ("Quy Nhơn", 13.77, 109.22),
    ("Buôn Ma Thuột", 12.67, 108.05),
    ("Biên Hoà", 10.95, 106.82),
    ("Vũng Tàu", 10.35, 107.08),
    ("Rạch Giá", 10.01, 105.08),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Troi {
    Quang,
    May,
    Mua,
    Dong,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThoiTiet {
    pub nay: i32,
    pub cao: i32,
    pub thap: i32,
    pub troi: Troi,
    pub ban_ngay: bool,
}

pub static TT: Mutex<Option<ThoiTiet>> = Mutex::new(None);

/// Mã thời tiết WMO.
fn troi(ma: i32) -> Troi {
    match ma {
        0 | 1 => Troi::Quang,
        51..=86 => Troi::Mua,
        95..=99 => Troi::Dong,
        _ => Troi::May,
    }
}

fn hoi(may: &HttpClient, (_, vi_do, kinh_do): (&str, f32, f32)) -> Result<ThoiTiet> {
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={vi_do:.2}&longitude={kinh_do:.2}&current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1");
    doc(&may.GetStringAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?)
}

fn doc(chu: &HSTRING) -> Result<ThoiTiet> {
    let j = JsonObject::Parse(chu)?;
    let (nay, ngay) = (j.GetNamedObject(h!("current"))?, j.GetNamedObject(h!("daily"))?);
    let dau = |ten: &HSTRING| ngay.GetNamedArray(ten)?.GetNumberAt(0).map(|v| v.round() as i32);
    Ok(ThoiTiet {
        nay: nay.GetNamedNumber(h!("temperature_2m"))?.round() as i32,
        cao: dau(h!("temperature_2m_max"))?,
        thap: dau(h!("temperature_2m_min"))?,
        troi: troi(nay.GetNamedNumber(h!("weather_code"))? as i32),
        ban_ngay: nay.GetNamedNumber(h!("is_day"))? != 0.0,
    })
}

/// Luồng hỏi thời tiết: 20 phút một lần, lỗi thì 2 phút sau hỏi lại, quá 3 giờ không có tin mới thì ẩn.
/// Gửi số thứ tự trong `NOI` để đổi nơi, `None` để thôi hỏi.
pub fn chay(bao: impl Fn() + Send + 'static) -> Sender<Option<usize>> {
    let (gui, nhan) = channel::<Option<usize>>();
    std::thread::spawn(move || {
        let may = HttpBaseProtocolFilter::new().and_then(|f| {
            f.SetAllowUI(false)?;
            f.SetAutomaticDecompression(false)?; // Windows giải nén lỗi với trang này (theo PixelPerch)
            f.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?; // không ghi gì xuống ổ đĩa
            HttpClient::Create(&f)
        });
        let Ok(may) = may else { return };
        let (mut noi, mut luc) = (None, Instant::now());
        loop {
            let moi = noi.and_then(|n: usize| hoi(&may, NOI[n]).ok());
            if moi.is_some() {
                luc = Instant::now();
            }
            if moi.is_some() || luc.elapsed() > Duration::from_secs(3 * 3600) {
                *TT.lock().unwrap() = moi;
                bao();
            }
            match nhan.recv_timeout(Duration::from_secs(if noi.is_none() || moi.is_some() { 1200 } else { 120 })) {
                Ok(n) => {
                    noi = n;
                    *TT.lock().unwrap() = None;
                    bao();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    gui
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_cau_tra_loi() {
        let mau = h!(r#"{"current":{"time":"2026-12-27T21:00","temperature_2m":16.6,"weather_code":61,"is_day":0},"daily":{"temperature_2m_max":[17.4],"temperature_2m_min":[-0.4]}}"#);
        assert_eq!(doc(mau).unwrap(), ThoiTiet { nay: 17, cao: 17, thap: 0, troi: Troi::Mua, ban_ngay: false });
        assert!(doc(h!("loi 502")).is_err() && doc(h!(r#"{"current":{}}"#)).is_err());
        assert_eq!([0, 3, 45, 63, 95].map(troi), [Troi::Quang, Troi::May, Troi::May, Troi::Mua, Troi::Dong]);
    }
}
