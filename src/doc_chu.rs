//! Đọc chữ trong ảnh, ngay trên máy. Windows không có bộ đọc tiếng Việt, nên dùng bộ nhỏ của SkyfSnap cho tiếng Việt
//! và bộ của Windows cho tiếng khác. Cách chọn theo SkyfSnap (MIT, Copyright (c) 2027 @skyf.vn).

use skyfsnap_ocr::{Line, read_text};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::Result;

/// `diem` là ảnh BGRA đục. Chạy lâu, gọi ở luồng riêng.
pub fn doc(diem: &[u8], rong: usize, cao: usize) -> String {
    let xam: Vec<u8> = diem.chunks_exact(4).map(|p| ((29 * p[0] as u32 + 150 * p[1] as u32 + 77 * p[2] as u32) >> 8) as u8).collect();
    let viet = read_text(&xam, rong, cao);
    let windows = if la_viet(&viet) { None } else { doc_windows(diem, rong, cao).ok().filter(|t| !t.trim().is_empty()) };
    windows.unwrap_or_else(|| viet.iter().map(Line::text).collect::<Vec<_>>().join("\n"))
}

/// Có đủ từ mang chữ cái riêng của tiếng Việt.
fn la_viet(ds: &[Line]) -> bool {
    let rieng = |c: char| matches!(c, 'ă' | 'Ă' | 'đ' | 'Đ' | 'ơ' | 'Ơ' | 'ư' | 'Ư' | 'Ạ'..='ỹ');
    let tu: Vec<&str> = ds.iter().filter(|l| l.confidence > 0.9).flat_map(|l| &l.words).map(|w| w.text.as_str()).filter(|t| t.chars().filter(|c| c.is_alphabetic()).count() >= 2).collect();
    let viet = tu.iter().filter(|t| t.chars().any(rieng)).count();
    viet > 0 && viet * 12 >= tu.len()
}

fn doc_windows(diem: &[u8], rong: usize, cao: usize) -> Result<String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let w = DataWriter::new()?;
    w.WriteBytes(diem)?;
    let anh = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, rong as i32, cao as i32)?;
    let ket = OcrEngine::TryCreateFromUserProfileLanguages()?.RecognizeAsync(&anh)?.join()?;
    let mut ra = Vec::new();
    for l in ket.Lines()? {
        ra.push(l.Text()?.to_string_lossy());
    }
    Ok(ra.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anh_chup::Tam;
    use crate::mau::Mau;
    use crate::ve::{Can, Net, Ve, o};
    use windows::Win32::Foundation::RECT;

    fn doc_thu(dong: &[&str], nen: u32, chu: u32) -> String {
        let (v, r) = (Ve::mo().unwrap(), RECT { right: 700, bottom: 20 + dong.len() as i32 * 30, ..Default::default() });
        let t = Tam::moi(r.right, r.bottom).unwrap();
        v.len_anh(t.dc, r, |v| {
            v.dac(o(0.0, 0.0, 700.0, r.bottom as f32), 0.0, Mau(nen));
            for (i, d) in dong.iter().enumerate() {
                v.chu(d, o(20.0, 10.0 + i as f32 * 30.0, 660.0, 30.0), 16.0, Net::Thuong, Can::Trai, Mau(chu));
            }
        })
        .unwrap();
        let mut t = t.cat(&r).unwrap();
        let (rong, cao) = (t.rong as usize, t.cao as usize);
        let diem = t.diem().to_vec();
        std::thread::spawn(move || doc(&diem, rong, cao)).join().unwrap()
    }

    #[test]
    fn doc_tieng_viet_nen_sang_va_toi() {
        let dong = ["Đường về nhà hôm nay trời mưa rất to.", "Bạn có tin nhắn mới từ Nguyễn Văn Tuấn"];
        for (nen, chu) in [(0xFFFFFF, 0x1B1B1B), (0x170A1C, 0xFBF6FC)] {
            assert_eq!(doc_thu(&dong, nen, chu), dong.join("\n"));
        }
    }

    #[test]
    fn doc_tieng_anh_va_anh_trong() {
        assert_eq!(doc_thu(&["The quick brown fox jumps over the lazy dog"], 0xFFFFFF, 0), "The quick brown fox jumps over the lazy dog");
        assert_eq!(doc_thu(&[""], 0xFFFFFF, 0), "");
    }
}
