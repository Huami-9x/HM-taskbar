//! Biểu tượng app: lấy từ Windows, đổi thành điểm ảnh BGRA đã nhân sẵn độ trong.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Graphics::Imaging::*;
use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, Result};

pub struct Anh {
    /// Số riêng của ảnh, để bộ vẽ nhớ ảnh đã nạp.
    pub so: u64,
    pub canh: u32,
    pub diem: Vec<u8>,
}

impl PartialEq for Anh {
    fn eq(&self, kia: &Anh) -> bool {
        self.so == kia.so
    }
}

impl std::fmt::Debug for Anh {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Anh({}, {}px)", self.so, self.canh)
    }
}

fn moi(canh: u32, diem: Vec<u8>) -> Arc<Anh> {
    static SO: AtomicU64 = AtomicU64::new(1);
    Arc::new(Anh { so: SO.fetch_add(1, Ordering::Relaxed), canh, diem })
}

pub fn dau_anh(rong: i32, cao: i32) -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: rong, biHeight: -cao, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

/// Vẽ icon lên nền đen rồi nền trắng; chênh lệch cho biết độ trong. Cách này đúng cả với icon kiểu cũ.
pub fn tu_icon(icon: HICON, canh: i32) -> Option<Arc<Anh>> {
    let diem = unsafe {
        let dc = CreateCompatibleDC(None);
        let mut o = std::ptr::null_mut();
        let Ok(anh) = CreateDIBSection(Some(dc), &dau_anh(canh, canh * 2), DIB_RGB_COLORS, &mut o, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let cu = SelectObject(dc, anh.into());
        let trang = CreateSolidBrush(COLORREF(0xFFFFFF));
        FillRect(dc, &RECT { left: 0, top: canh, right: canh, bottom: canh * 2 }, trang);
        let duoc = DrawIconEx(dc, 0, 0, icon, canh, canh, 0, None, DI_NORMAL).is_ok() && DrawIconEx(dc, 0, canh, icon, canh, canh, 0, None, DI_NORMAL).is_ok();
        let _ = GdiFlush();
        let n = (canh * canh * 4) as usize;
        let ca = std::slice::from_raw_parts(o as *const u8, n * 2);
        let diem = duoc.then(|| tach_nen(&ca[..n], &ca[n..]));
        SelectObject(dc, cu);
        let _ = DeleteObject(trang.into());
        let _ = DeleteObject(anh.into());
        let _ = DeleteDC(dc);
        diem?
    };
    diem.chunks_exact(4).any(|p| p[3] != 0).then(|| moi(canh as u32, diem))
}

/// Icon ở đúng cỡ gốc của nó, để bộ vẽ tự thu nhỏ cho mịn.
pub fn tu_icon_nguyen(icon: HICON) -> Option<Arc<Anh>> {
    let mut t = ICONINFO::default();
    let mut b = BITMAP::default();
    unsafe {
        GetIconInfo(icon, &mut t).ok()?;
        GetObjectW(t.hbmMask.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast()));
        let _ = DeleteObject(t.hbmMask.into());
        let _ = DeleteObject(t.hbmColor.into());
    }
    tu_icon(icon, b.bmWidth.clamp(16, 64))
}

fn tach_nen(den: &[u8], trang: &[u8]) -> Vec<u8> {
    den.chunks_exact(4)
        .zip(trang.chunks_exact(4))
        .flat_map(|(d, t)| {
            let ho = (0..3).map(|i| t[i].saturating_sub(d[i])).min().unwrap();
            let dac = 255 - ho;
            [d[0].min(dac), d[1].min(dac), d[2].min(dac), dac]
        })
        .collect()
}

/// Biểu tượng của một file, lối tắt hay `shell:AppsFolder\<mã app>`.
pub fn tu_shell(nguon: &str, canh: i32) -> Option<Arc<Anh>> {
    unsafe {
        let may: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(nguon), None).ok()?;
        let anh = may.GetImage(SIZE { cx: canh, cy: canh }, SIIGBF_ICONONLY).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(anh.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast()));
        let mut diem = vec![0u8; (b.bmWidth * b.bmHeight.abs() * 4) as usize];
        let dc = GetDC(None);
        let so = GetDIBits(dc, anh, 0, b.bmHeight.unsigned_abs(), Some(diem.as_mut_ptr().cast()), &mut dau_anh(b.bmWidth, b.bmHeight.abs()), DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(anh.into());
        (so > 0 && b.bmWidth == b.bmHeight.abs()).then(|| moi(b.bmWidth as u32, nhan_san(diem)))
    }
}

/// Windows khi thì đưa màu đã nhân độ trong, khi thì chưa, và không nói rõ (theo PixelPerch, MIT).
fn nhan_san(diem: Vec<u8>) -> Vec<u8> {
    let sang = |p: &[u8]| p[0].max(p[1]).max(p[2]);
    if diem.chunks_exact(4).all(|p| p[3] == 0) {
        return diem.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    }
    if diem.chunks_exact(4).all(|p| sang(p) <= p[3]) {
        return diem;
    }
    let nhan = |c: u8, a: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
    diem.chunks_exact(4).flat_map(|p| [nhan(p[0], p[3]), nhan(p[1], p[3]), nhan(p[2], p[3]), p[3]]).collect()
}

/// Icon mà cửa sổ tự đặt, như taskbar Windows dùng.
pub fn tu_cua_so(h: isize, canh: i32) -> Option<Arc<Anh>> {
    let h = HWND(h as *mut _);
    let hoi = |loai: usize| {
        let mut icon = 0usize;
        unsafe { SendMessageTimeoutW(h, WM_GETICON, WPARAM(loai), LPARAM(0), SMTO_ABORTIFHUNG, 50, Some(&mut icon)) };
        (icon != 0).then_some(icon)
    };
    let lop = |i| Some(unsafe { GetClassLongPtrW(h, i) }).filter(|v| *v != 0);
    let icon = hoi(ICON_BIG as usize).or_else(|| lop(GCLP_HICON)).or_else(|| hoi(ICON_SMALL2 as usize)).or_else(|| lop(GCLP_HICONSM))?;
    tu_icon(HICON(icon as *mut _), canh)
}

/// Ảnh PNG mà Windows lưu cho icon ở khay.
pub fn tu_png(png: &[u8], canh: i32) -> Option<Arc<Anh>> {
    unsafe {
        let icon = CreateIconFromResourceEx(png, true, 0x0003_0000, 0, 0, LR_DEFAULTCOLOR).ok()?;
        let anh = tu_icon(icon, canh);
        let _ = DestroyIcon(icon);
        anh
    }
}

/// Ảnh JPG, PNG…: cắt vuông ở giữa, thu về `canh` điểm, bo góc `bo` điểm.
pub fn tu_luong(l: &IRandomAccessStream, canh: u32, bo: f32) -> Result<Arc<Anh>> {
    let d = BitmapDecoder::CreateAsync(l)?.join()?;
    let (rong, cao) = (d.PixelWidth()?.max(1), d.PixelHeight()?.max(1));
    let vua = |v: u32| (v as u64 * canh as u64 / rong.min(cao) as u64) as u32;
    let t = BitmapTransform::new()?;
    t.SetScaledWidth(vua(rong))?;
    t.SetScaledHeight(vua(cao))?;
    t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    t.SetBounds(BitmapBounds { X: (vua(rong) - canh) / 2, Y: (vua(cao) - canh) / 2, Width: canh, Height: canh })?;
    let diem = d.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?.join()?.DetachPixelData()?;
    Ok(moi(canh, bo_goc(diem.to_vec(), canh, bo)))
}

fn thanh_luong(b: &[u8]) -> Result<InMemoryRandomAccessStream> {
    let l = InMemoryRandomAccessStream::new()?;
    let g = DataWriter::CreateDataWriter(&l)?;
    g.WriteBytes(b)?;
    g.StoreAsync()?.join()?;
    g.DetachStream()?;
    Ok(l)
}

/// Như trên, từ nội dung một file ảnh.
pub fn tu_byte(b: &[u8], canh: u32, bo: f32) -> Result<Arc<Anh>> {
    tu_luong(&thanh_luong(b)?.cast()?, canh, bo)
}

/// Cả tấm ảnh: rộng, cao, điểm ảnh BGRA đục.
pub fn doc_byte(b: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let d = BitmapDecoder::CreateAsync(&thanh_luong(b)?)?.join()?;
    let diem = d.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &BitmapTransform::new()?, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?.join()?.DetachPixelData()?;
    Ok((d.OrientedPixelWidth()?, d.OrientedPixelHeight()?, diem.to_vec()))
}

fn bo_goc(mut diem: Vec<u8>, canh: u32, bo: f32) -> Vec<u8> {
    for (i, p) in diem.chunks_exact_mut(4).enumerate() {
        // Khoảng cách tới tâm cung tròn của góc gần nhất; ngoài vùng góc thì bằng 0.
        let xa = |v: u32| (bo - (v as f32 + 0.5).min(canh as f32 - v as f32 - 0.5)).max(0.0);
        let phan = (bo - xa(i as u32 % canh).hypot(xa(i as u32 / canh)) + 0.5).clamp(0.0, 1.0);
        for c in p {
            *c = (*c as f32 * phan).round() as u8;
        }
    }
    diem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tach_do_trong() {
        // Trong suốt, đặc màu xanh, và trắng mờ một nửa.
        let den = [0, 0, 0, 0, 200, 10, 0, 0, 128, 128, 128, 0];
        let trang = [255, 255, 255, 0, 200, 10, 0, 0, 255, 255, 255, 0];
        assert_eq!(tach_nen(&den, &trang), [0, 0, 0, 0, 200, 10, 0, 255, 128, 128, 128, 128]);
        assert_eq!(nhan_san(vec![255, 255, 255, 128]), [128, 128, 128, 128]);
        assert_eq!(nhan_san(vec![100, 0, 0, 128]), [100, 0, 0, 128]);
        assert_eq!(nhan_san(vec![9, 8, 7, 0]), [9, 8, 7, 255]);
    }

    #[test]
    fn bo_goc_anh_bia() {
        let a = bo_goc(vec![200; 24 * 24 * 4], 24, 6.0);
        let o = |x: usize, y: usize| a[(y * 24 + x) * 4 + 3];
        assert_eq!([o(0, 0), o(23, 0), o(0, 23), o(23, 23)], [0; 4]);
        assert_eq!([o(12, 0), o(0, 12), o(12, 12), o(6, 6)], [200; 4]);
        assert!((1..200).contains(&o(1, 2)));
    }

    #[test]
    fn lay_duoc_icon_that() {
        let a = tu_icon(unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap(), 32).unwrap();
        assert_eq!((a.canh, a.diem.len()), (32, 32 * 32 * 4));
        assert!(a.diem.chunks_exact(4).all(|p| p[0].max(p[1]).max(p[2]) <= p[3]));
    }
}
