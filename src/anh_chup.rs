//! Ảnh chụp màn hình, chỉ nằm trong RAM: chụp, cắt, làm mờ, chép vào clipboard, và lưu PNG khi người dùng bấm Lưu.
//! Cách chép vào clipboard theo SkyfSnap (MIT, Copyright (c) 2027 @skyf.vn), rút gọn.

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT, CLIPBOARD_FORMAT};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Screenshots, KF_FLAG_CREATE, SHGetKnownFolderPath};
use windows::core::{Error, GUID, Result};

use crate::hinh::dau_anh;

pub fn rong(r: &RECT) -> i32 {
    r.right - r.left
}

pub fn cao(r: &RECT) -> i32 {
    r.bottom - r.top
}

/// Một tấm ảnh BGRA vẽ lên được bằng cả GDI lẫn Direct2D.
pub struct Tam {
    pub dc: HDC,
    anh: HBITMAP,
    cu: HGDIOBJ,
    diem: *mut u8,
    pub rong: i32,
    pub cao: i32,
}

impl Drop for Tam {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.cu);
            let _ = DeleteObject(self.anh.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Tam {
    pub fn moi(rong: i32, cao: i32) -> Result<Tam> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut diem = std::ptr::null_mut();
            match CreateDIBSection(Some(dc), &dau_anh(rong, cao), DIB_RGB_COLORS, &mut diem, None, 0) {
                Ok(anh) => Ok(Tam { dc, anh, cu: SelectObject(dc, anh.into()), diem: diem.cast(), rong, cao }),
                Err(e) => {
                    let _ = DeleteDC(dc);
                    Err(e)
                }
            }
        }
    }

    pub fn diem(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.diem, (self.rong * self.cao * 4) as usize)
        }
    }

    /// Chép phần `r` của `tu` vào chỗ (x, y).
    pub fn chep(&self, x: i32, y: i32, tu: HDC, r: &RECT) -> Result<()> {
        unsafe { BitBlt(self.dc, x, y, rong(r), cao(r), Some(tu), r.left, r.top, SRCCOPY) }
    }

    /// Phần `r`, đục hoàn toàn: GDI để trống phần độ trong, app nhận ảnh có thể hiểu là trong suốt.
    pub fn cat(&self, r: &RECT) -> Result<Tam> {
        let mut t = Tam::moi(rong(r), cao(r))?;
        t.chep(0, 0, self.dc, r)?;
        t.diem().chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Ok(t)
    }

    /// Bản tối đi 55% như trong mẫu.
    pub fn toi(&self) -> Result<Tam> {
        let (t, den) = (Tam::moi(self.rong, self.cao)?, Tam::moi(1, 1)?);
        t.chep(0, 0, self.dc, &RECT { right: self.rong, bottom: self.cao, ..Default::default() })?;
        let hoa = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 140, ..Default::default() };
        unsafe { AlphaBlend(t.dc, 0, 0, self.rong, self.cao, den.dc, 0, 0, 1, 1, hoa) }.ok()?;
        Ok(t)
    }

    /// Thay mỗi ô vuông trong `r` bằng màu trung bình của nó.
    pub fn lam_mo(&mut self, r: &RECT, o: i32) {
        let ngang = self.rong as usize;
        let diem = self.diem();
        for y0 in (r.top..r.bottom).step_by(o as usize) {
            for x0 in (r.left..r.right).step_by(o as usize) {
                let (x1, y1) = ((x0 + o).min(r.right), (y0 + o).min(r.bottom));
                let hang = |y: i32| (y as usize * ngang + x0 as usize) * 4..(y as usize * ngang + x1 as usize) * 4;
                let mut tong = [0u32; 3];
                for y in y0..y1 {
                    for p in diem[hang(y)].chunks_exact(4) {
                        (0..3).for_each(|i| tong[i] += p[i] as u32);
                    }
                }
                let so = ((x1 - x0) * (y1 - y0)) as u32;
                for y in y0..y1 {
                    for p in diem[hang(y)].chunks_exact_mut(4) {
                        (0..3).for_each(|i| p[i] = (tong[i] / so) as u8);
                    }
                }
            }
        }
    }
}

/// Chụp vùng `m` của màn hình.
pub fn chup(m: &RECT) -> Result<Tam> {
    let t = Tam::moi(rong(m), cao(m))?;
    // App khác tự chặn chụp cửa sổ của nó; gỡ tạm trong lúc chép màn hình, xong trả lại.
    let _mo = crate::chup_che::MoChe::mo();
    chup_vao(&t, m)?;
    Ok(t)
}

/// Như trên, dùng lại tấm ảnh đã có cùng cỡ.
pub fn chup_vao(t: &Tam, m: &RECT) -> Result<()> {
    unsafe {
        let dc = GetDC(None);
        let xong = t.chep(0, 0, dc, m);
        ReleaseDC(None, dc);
        xong
    }
}

/// Để `dai` byte do `ghi` điền vào clipboard.
fn dat(h: HWND, kieu: CLIPBOARD_FORMAT, dai: usize, ghi: impl FnOnce(&mut [u8])) -> Result<()> {
    unsafe {
        let o = GlobalAlloc(GMEM_MOVEABLE, dai)?;
        let xong = (|| {
            let p = GlobalLock(o);
            if p.is_null() {
                return Err(Error::from_thread());
            }
            ghi(std::slice::from_raw_parts_mut(p.cast(), dai));
            let _ = GlobalUnlock(o);
            // App khác có thể đang giữ clipboard trong chốc lát.
            let mut lan = 0;
            while let Err(e) = OpenClipboard(Some(h)) {
                lan += 1;
                if lan == 10 {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let xong = EmptyClipboard().and_then(|_| SetClipboardData(kieu.0 as u32, Some(HANDLE(o.0))));
            let _ = CloseClipboard();
            xong.map(|_| ())
        })();
        if xong.is_err() {
            let _ = GlobalFree(Some(o));
        }
        xong
    }
}

/// Ảnh kiểu CF_DIB: dòng cuối nằm trước, app nào cũng đọc được.
fn thanh_dib(t: &mut Tam, ra: &mut [u8]) {
    let dau = BITMAPINFOHEADER { biHeight: t.cao, ..dau_anh(t.rong, t.cao).bmiHeader };
    let (o_dau, than) = ra.split_at_mut(size_of::<BITMAPINFOHEADER>());
    o_dau.copy_from_slice(unsafe { std::slice::from_raw_parts((&raw const dau).cast(), o_dau.len()) });
    let dong = t.rong as usize * 4;
    for (a, b) in than.chunks_exact_mut(dong).zip(t.diem().chunks_exact(dong).rev()) {
        a.copy_from_slice(b);
    }
}

pub fn chep_anh(h: HWND, t: &mut Tam) -> Result<()> {
    dat(h, CF_DIB, size_of::<BITMAPINFOHEADER>() + (t.rong * t.cao * 4) as usize, |ra| thanh_dib(t, ra))
}

pub fn chep_chu(h: HWND, t: &str) -> Result<()> {
    chep_nguyen(h, &t.replace('\n', "\r\n"))
}

/// Chữ giữ đúng từng ký tự.
pub fn chep_nguyen(h: HWND, t: &str) -> Result<()> {
    let b: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    dat(h, CF_UNICODETEXT, b.len(), |ra| ra.copy_from_slice(&b))
}

pub fn thanh_png(diem: &[u8], rong: u32, cao: u32) -> Result<Vec<u8>> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let luong = InMemoryRandomAccessStream::new()?;
    let e = BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &luong)?.join()?;
    e.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, rong, cao, 96.0, 96.0, diem)?;
    e.FlushAsync()?.join()?;
    let dai = luong.Size()? as u32;
    let doc = DataReader::CreateDataReader(&luong.GetInputStreamAt(0)?)?;
    doc.LoadAsync(dai)?.join()?;
    let mut b = vec![0; dai as usize];
    doc.ReadBytes(&mut b)?;
    Ok(b)
}

/// Thư mục của Windows, dù người dùng đã dời nó đi đâu.
pub fn thu_muc_windows(ma: &GUID) -> std::result::Result<PathBuf, String> {
    unsafe {
        let p = SHGetKnownFolderPath(ma, KF_FLAG_CREATE, None).map_err(|e| e.message())?;
        let ten = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(ten.map_err(|e| e.to_string())?))
    }
}

/// Nơi lưu ảnh chụp.
pub fn thu_muc() -> std::result::Result<PathBuf, String> {
    thu_muc_windows(&FOLDERID_Screenshots)
}

/// Tên file theo giờ lúc này: "Ảnh chụp 2026-12-28 08.05.09.png".
pub fn ten_theo_gio(dau: &str, duoi: &str) -> String {
    let l = unsafe { GetLocalTime() };
    format!("{dau} {}-{:02}-{:02} {:02}.{:02}.{:02}.{duoi}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond)
}

pub fn luu(t: &mut Tam) -> std::result::Result<PathBuf, String> {
    let (rong, cao) = (t.rong as u32, t.cao as u32);
    let diem = &*t.diem();
    // Bộ nén của Windows cần luồng kiểu khác với luồng vẽ cửa sổ.
    let png = std::thread::scope(|s| s.spawn(|| thanh_png(diem, rong, cao)).join()).map_err(|_| "không nén được ảnh".to_string())?.map_err(|e| e.message())?;
    luu_png(&png)
}

/// Lưu vào thư mục Screenshots của Windows, không bao giờ đè lên file có sẵn. Ghi đúng một lần.
pub fn luu_png(png: &[u8]) -> std::result::Result<PathBuf, String> {
    let duong = thu_muc()?.join(ten_theo_gio("Ảnh chụp", "png"));
    let mut f = std::fs::File::create_new(&duong).map_err(|e| e.to_string())?;
    f.write_all(png).map_err(|e| {
        let _ = std::fs::remove_file(&duong);
        e.to_string()
    })?;
    Ok(duong)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Điểm (x, y) có màu xanh dương x, xanh lá y.
    fn mau(rong: i32, cao: i32) -> Tam {
        let mut t = Tam::moi(rong, cao).unwrap();
        for (i, p) in t.diem().chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(&[(i as i32 % rong) as u8, (i as i32 / rong) as u8, 200, 0]);
        }
        t
    }

    #[test]
    fn cat_dung_cho_va_duc() {
        let mut c = mau(40, 30).cat(&RECT { left: 5, top: 7, right: 15, bottom: 12 }).unwrap();
        assert_eq!((c.rong, c.cao), (10, 5));
        assert_eq!(c.diem()[..4], [5, 7, 200, 255]);
        assert_eq!(c.diem()[196..], [14, 11, 200, 255]);
    }

    #[test]
    fn toi_di_mot_nua() {
        let mut t = mau(4, 4).toi().unwrap();
        assert!((88..=92).contains(&t.diem()[2]), "200 con 45%: {}", t.diem()[2]);
    }

    #[test]
    fn lam_mo_chi_trong_vung() {
        let mut t = mau(40, 40);
        t.lam_mo(&RECT { left: 10, top: 10, right: 25, bottom: 21 }, 8);
        let ngang = 40;
        let mut o = |x: usize, y: usize| t.diem()[(y * ngang + x) * 4];
        assert_eq!([o(9, 12), o(25, 12), o(12, 9), o(12, 21)], [9, 25, 12, 12], "ngoai vung giu nguyen");
        assert_eq!([o(10, 10), o(17, 17), o(10, 20)], [13; 3], "ca o mot mau");
        assert_eq!([o(18, 10), o(24, 20)], [21; 2], "o cuoi hep hon van dung");
    }

    #[test]
    fn dib_lat_nguoc_dong() {
        let mut t = mau(3, 2);
        let mut ra = vec![0; 40 + 24];
        thanh_dib(&mut t, &mut ra);
        assert_eq!((ra[0], ra[4], ra[8], ra[14]), (40, 3, 2, 32), "chieu cao duong: dong cuoi nam truoc");
        assert_eq!((ra[41], ra[40 + 12 + 1]), (1, 0));
    }

    #[test]
    fn nen_png_dung_co() {
        let t = mau(33, 21).cat(&RECT { right: 33, bottom: 21, ..Default::default() }).unwrap().diem().to_vec();
        let p = std::thread::spawn(move || thanh_png(&t, 33, 21).unwrap()).join().unwrap();
        assert_eq!((&p[1..4], p[19], p[23]), (&b"PNG"[..], 33, 21));
    }
}
