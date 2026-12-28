//! Vẽ bằng Direct2D lên cửa sổ trong suốt. Dùng bộ vẽ phần mềm: thanh nhỏ và ít khi vẽ lại,
//! nên không đánh thức card đồ hoạ và không giữ bộ nhớ của driver.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{Interface, PCWSTR, Result, w};

use crate::hinh::Anh;
use crate::mau::{Bang, Mau, chu_tren};

pub type O = D2D_RECT_F;

pub fn o(x: f32, y: f32, rong: f32, cao: f32) -> O {
    O { left: x, top: y, right: x + rong, bottom: y + cao }
}

pub fn trong(r: &O, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Net {
    Thuong,
    Dam,
    Hinh,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Can {
    Trai,
    Giua,
    Phai,
}

pub struct Ve {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    dich: ID2D1DCRenderTarget,
    co: ID2D1SolidColorBrush,
    kieu: RefCell<HashMap<(u32, Net), IDWriteTextFormat>>,
    anh: RefCell<HashMap<u64, ID2D1Bitmap>>,
    /// Nét vẽ tay: đầu và khớp tròn.
    tron: ID2D1StrokeStyle,
}

fn d2(m: Mau) -> D2D1_COLOR_F {
    let [r, g, b] = m.rgb().map(|v| v / 255.0);
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}

impl Ve {
    pub fn mo() -> Result<Ve> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dich = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                ..Default::default()
            })?;
            dich.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let co = dich.CreateSolidColorBrush(&d2(Mau(0)), None)?;
            let tron = d2d.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None)?;
            Ok(Ve { d2d, tron, dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, dich, co, kieu: Default::default(), anh: Default::default() })
        }
    }

    /// Vẽ `f` rồi đưa lên cửa sổ `h`. `vung` là điểm ảnh thật, toạ độ trong `f` đã chia cho `ti_le`.
    pub fn len_cua_so(&self, h: HWND, vung: RECT, ti_le: f32, f: impl FnOnce(&Ve)) -> Result<()> {
        let co = SIZE { cx: vung.right - vung.left, cy: vung.bottom - vung.top };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let tin = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: co.cx, biHeight: -co.cy, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut diem = std::ptr::null_mut();
            let anh = match CreateDIBSection(Some(dc), &tin, DIB_RGB_COLORS, &mut diem, None, 0) {
                Ok(a) => a,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let cu = SelectObject(dc, anh.into());
            let xong = (|| {
                self.dich.BindDC(dc, &RECT { left: 0, top: 0, right: co.cx, bottom: co.cy })?;
                self.dich.SetDpi(96.0 * ti_le, 96.0 * ti_le);
                self.dich.BeginDraw();
                self.dich.Clear(None);
                f(self);
                self.dich.EndDraw(None, None)?;
                let _ = GdiFlush();
                let hoa = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
                UpdateLayeredWindow(h, None, Some(&POINT { x: vung.left, y: vung.top }), Some(&co), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&hoa), ULW_ALPHA)
            })();
            SelectObject(dc, cu);
            let _ = DeleteObject(anh.into());
            let _ = DeleteDC(dc);
            xong
        }
    }

    /// Vẽ thêm lên ảnh có sẵn trong `dc`, chỉ trong khung `vung`. Toạ độ trong `f` là điểm ảnh của `dc`.
    pub fn len_anh(&self, dc: HDC, vung: RECT, f: impl FnOnce(&Ve)) -> Result<()> {
        let doi = |x: i32, y: i32| Matrix3x2 { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: x as f32, m32: y as f32 };
        unsafe {
            self.dich.BindDC(dc, &vung)?;
            self.dich.SetDpi(96.0, 96.0);
            self.dich.SetTransform(&doi(-vung.left, -vung.top));
            self.dich.BeginDraw();
            f(self);
            let xong = self.dich.EndDraw(None, None);
            self.dich.SetTransform(&doi(0, 0));
            let _ = GdiFlush();
            xong
        }
    }

    /// Những gì `f` vẽ ra ngoài `r` thì bị cắt.
    pub fn trong_khung(&self, r: O, f: impl FnOnce()) {
        unsafe {
            self.dich.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            f();
            self.dich.PopAxisAlignedClip();
        }
    }

    /// Như `trong_khung` nhưng bốn góc bo tròn, và `ro` từ 0 (trong suốt) tới 1.
    pub fn trong_khung_bo(&self, r: O, bo: f32, ro: f32, f: impl FnOnce()) {
        let ve = || -> Result<()> {
            unsafe {
                let hinh = self.d2d.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: r, radiusX: bo, radiusY: bo })?;
                let mut t = D2D1_LAYER_PARAMETERS { contentBounds: r, geometricMask: std::mem::ManuallyDrop::new(Some(hinh.cast()?)), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2 { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: 0.0, m32: 0.0 }, opacity: ro, ..Default::default() };
                self.dich.PushLayer(&t, None);
                std::mem::ManuallyDrop::drop(&mut t.geometricMask);
                f();
                self.dich.PopLayer();
            }
            Ok(())
        };
        let _ = ve();
    }

    /// Tô kín đa giác.
    pub fn dien(&self, d: &[(f32, f32)], m: Mau) {
        if d.len() < 3 {
            return;
        }
        let ve = || -> Result<()> {
            unsafe {
                let hinh = self.d2d.CreatePathGeometry()?;
                let but = hinh.Open()?;
                but.BeginFigure(v2(d[0].0, d[0].1), D2D1_FIGURE_BEGIN_FILLED);
                but.AddLines(&d[1..].iter().map(|p| v2(p.0, p.1)).collect::<Vec<_>>());
                but.EndFigure(D2D1_FIGURE_END_CLOSED);
                but.Close()?;
                self.dich.FillGeometry(&hinh, self.to(m), None);
            }
            Ok(())
        };
        let _ = ve();
    }

    /// Đường gấp khúc qua các điểm, đầu và khớp tròn. Chưa đủ hai điểm thì chưa có gì để vẽ.
    pub fn duong_gay(&self, d: &[(f32, f32)], day: f32, m: Mau) {
        if d.len() < 2 {
            return; // AddLines nhận danh sách rỗng là d2d1.dll sập
        }
        let ve = || -> Result<()> {
            unsafe {
                let hinh = self.d2d.CreatePathGeometry()?;
                let but = hinh.Open()?;
                but.BeginFigure(v2(d[0].0, d[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
                but.AddLines(&d[1..].iter().map(|p| v2(p.0, p.1)).collect::<Vec<_>>());
                but.EndFigure(D2D1_FIGURE_END_OPEN);
                but.Close()?;
                self.dich.DrawGeometry(&hinh, self.to(m), day, &self.tron);
            }
            Ok(())
        };
        let _ = ve();
    }

    /// Khối treo vào mép trên: đỉnh phẳng, hai vai cong loe ra ngoài `r` một đoạn `vai`, hai góc dưới bo `bo`.
    pub fn khoi_treo(&self, r: O, vai: f32, bo: f32, nen: Mau, vien: Mau) {
        let vai = vai.min((r.bottom - r.top - bo).max(0.0));
        let mut d = Vec::with_capacity(52);
        // Tâm, bán kính, góc đầu và góc cuối của bốn cung (độ, theo chiều kim đồng hồ, 0 là sang phải).
        for (x, y, bk, tu, den) in [
            (r.left - vai, r.top + vai, vai, 270.0, 360.0),
            (r.left + bo, r.bottom - bo, bo, 180.0, 90.0),
            (r.right - bo, r.bottom - bo, bo, 90.0, 0.0),
            (r.right + vai, r.top + vai, vai, 180.0, 270.0f32),
        ] {
            d.extend((0..=12).map(|i| (tu + (den - tu) * i as f32 / 12.0).to_radians()).map(|g| (x + bk * g.cos(), y + bk * g.sin())));
        }
        self.dien(&d, nen);
        self.duong_gay(&d, 1.0, vien);
    }

    /// Mọi thứ `f` vẽ đều dời sang phải `dx`.
    pub fn lech(&self, dx: f32, f: impl FnOnce()) {
        let doi = |x: f32| Matrix3x2 { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: x, m32: 0.0 };
        unsafe {
            self.dich.SetTransform(&doi(dx));
            f();
            self.dich.SetTransform(&doi(0.0));
        }
    }

    fn to(&self, m: Mau) -> &ID2D1SolidColorBrush {
        unsafe { self.co.SetColor(&d2(m)) };
        &self.co
    }

    pub fn dac(&self, r: O, bo: f32, m: Mau) {
        unsafe { self.dich.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: bo, radiusY: bo }, self.to(m)) };
    }

    /// Viền nằm gọn bên trong `r`.
    pub fn vien(&self, r: O, bo: f32, day: f32, m: Mau) {
        let n = day / 2.0;
        let r = O { left: r.left + n, top: r.top + n, right: r.right - n, bottom: r.bottom - n };
        unsafe { self.dich.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: bo - n, radiusY: bo - n }, self.to(m), day, None) };
    }

    pub fn duong(&self, a: (f32, f32), b: (f32, f32), day: f32, m: Mau) {
        unsafe { self.dich.DrawLine(v2(a.0, a.1), v2(b.0, b.1), self.to(m), day, None) };
    }

    /// Hình tròn hai nửa hai màu.
    pub fn tron(&self, tam: (f32, f32), bk: f32, trai: Mau, phai: Mau) {
        for (x, m) in [(tam.0 - bk, trai), (tam.0, phai)] {
            unsafe {
                self.dich.PushAxisAlignedClip(&o(x, tam.1 - bk, bk, bk * 2.0), D2D1_ANTIALIAS_MODE_ALIASED);
                self.dich.FillEllipse(&D2D1_ELLIPSE { point: v2(tam.0, tam.1), radiusX: bk, radiusY: bk }, self.to(m));
                self.dich.PopAxisAlignedClip();
            }
        }
    }

    /// Cung tròn từ đỉnh, theo chiều kim đồng hồ, dài `phan` (0 tới 1) vòng.
    pub fn cung(&self, tam: (f32, f32), bk: f32, phan: f32, day: f32, m: Mau) {
        if phan >= 0.999 {
            let e = D2D1_ELLIPSE { point: v2(tam.0, tam.1), radiusX: bk, radiusY: bk };
            unsafe { self.dich.DrawEllipse(&e, self.to(m), day, None) };
            return;
        }
        if phan <= 0.0 {
            return;
        }
        let g = phan * std::f32::consts::TAU;
        let ve = || -> Result<()> {
            unsafe {
                let hinh = self.d2d.CreatePathGeometry()?;
                let but = hinh.Open()?;
                but.BeginFigure(v2(tam.0, tam.1 - bk), D2D1_FIGURE_BEGIN_HOLLOW);
                but.AddArc(&D2D1_ARC_SEGMENT {
                    point: v2(tam.0 + bk * g.sin(), tam.1 - bk * g.cos()),
                    size: D2D_SIZE_F { width: bk, height: bk },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if phan > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                });
                but.EndFigure(D2D1_FIGURE_END_OPEN);
                but.Close()?;
                self.dich.DrawGeometry(&hinh, self.to(m), day, None);
            }
            Ok(())
        };
        let _ = ve();
    }

    fn kieu(&self, co: f32, net: Net) -> Option<IDWriteTextFormat> {
        let khoa = ((co * 10.0) as u32, net);
        if let Some(k) = self.kieu.borrow().get(&khoa) {
            return Some(k.clone());
        }
        let ten: PCWSTR = if net == Net::Hinh { w!("Segoe Fluent Icons") } else { w!("Segoe UI Variable Text") };
        let nang = if net == Net::Dam { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let k = unsafe {
            let k = self.dw.CreateTextFormat(ten, None, nang, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, co, w!("vi-VN")).ok()?;
            k.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            k.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER).ok()?;
            k
        };
        self.kieu.borrow_mut().insert(khoa, k.clone());
        Some(k)
    }

    /// Một dòng chữ, căn giữa theo chiều dọc của `r`.
    pub fn chu(&self, t: &str, r: O, co: f32, net: Net, can: Can, m: Mau) {
        let Some(k) = self.kieu(co, net) else { return };
        let t: Vec<u16> = t.encode_utf16().collect();
        unsafe {
            let _ = k.SetTextAlignment(match can {
                Can::Trai => DWRITE_TEXT_ALIGNMENT_LEADING,
                Can::Giua => DWRITE_TEXT_ALIGNMENT_CENTER,
                Can::Phai => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            self.dich.DrawText(&t, &k, &r, self.to(m), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Chữ nằm gọn trong `r`, dài quá thì cắt bằng "…". `nhieu` là được xuống dòng, bắt đầu từ mép trên của `r`.
    pub fn chu_gon(&self, t: &str, r: O, co: f32, net: Net, nhieu: bool, m: Mau) {
        self.chu_khung(t, r, co, net, nhieu, DWRITE_TEXT_ALIGNMENT_LEADING, m);
    }

    /// Như `chu_gon` được xuống dòng, mỗi dòng nằm giữa.
    pub fn chu_giua(&self, t: &str, r: O, co: f32, net: Net, m: Mau) {
        self.chu_khung(t, r, co, net, true, DWRITE_TEXT_ALIGNMENT_CENTER, m);
    }

    #[allow(clippy::too_many_arguments)]
    fn chu_khung(&self, t: &str, r: O, co: f32, net: Net, nhieu: bool, can: DWRITE_TEXT_ALIGNMENT, m: Mau) {
        let ve = || -> Result<()> {
            let k = self.kieu(co, net).ok_or(windows::core::Error::empty())?;
            let t: Vec<u16> = t.encode_utf16().collect();
            unsafe {
                let c = self.dw.CreateTextLayout(&t, &k, r.right - r.left, r.bottom - r.top)?;
                c.SetTextAlignment(can)?;
                c.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.dw.CreateEllipsisTrimmingSign(&k)?)?;
                if nhieu {
                    c.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                    c.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                }
                self.dich.DrawTextLayout(v2(r.left, r.top), &c, self.to(m), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
            Ok(())
        };
        let _ = ve();
    }

    /// Vẽ ảnh vào `r`, bám đúng điểm ảnh của màn hình để không nhoè.
    pub fn anh(&self, a: &Anh, r: O) {
        let mut kho = self.anh.borrow_mut();
        // Icon trong khay đổi hình liên tục, nên thỉnh thoảng bỏ hết ảnh cũ.
        if kho.len() > 200 {
            kho.clear();
        }
        let mut ve = || -> Result<()> {
            unsafe {
                let b = match kho.entry(a.so) {
                    std::collections::hash_map::Entry::Occupied(b) => b.into_mut(),
                    std::collections::hash_map::Entry::Vacant(cho) => {
                        let kieu = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                        cho.insert(self.dich.CreateBitmap(D2D_SIZE_U { width: a.canh, height: a.canh }, Some(a.diem.as_ptr().cast()), a.canh * 4, &kieu)?)
                    }
                };
                let (mut t, mut _doc) = (96.0, 96.0);
                self.dich.GetDpi(&mut t, &mut _doc);
                let khit = |v: f32| (v * t / 96.0).round() * 96.0 / t;
                let r = O { left: khit(r.left), top: khit(r.top), right: khit(r.right), bottom: khit(r.bottom) };
                self.dich.DrawBitmap(&*b, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            Ok(())
        };
        let _ = ve();
    }

    pub fn hinh(&self, ma: char, r: O, co: f32, m: Mau) {
        self.chu(ma.encode_utf8(&mut [0; 4]), r, co, Net::Hinh, Can::Giua, m);
    }

    /// Công tắc bật tắt.
    pub fn gat(&self, nut: O, bat: bool, m: &Bang) {
        if bat {
            self.dac(nut, 10.0, m.nhan);
        } else {
            self.vien(nut, 10.0, 1.0, m.phu);
        }
        let (x, mau) = if bat { (nut.right - 10.0, m.nen) } else { (nut.left + 10.0, m.phu) };
        self.tron((x, nut.top + 10.0), 6.0, mau, mau);
    }

    pub fn rong(&self, t: &str, co: f32, net: Net) -> f32 {
        let do_ = || -> Result<f32> {
            let k = self.kieu(co, net).ok_or(windows::core::Error::empty())?;
            let t: Vec<u16> = t.encode_utf16().collect();
            let mut s = DWRITE_TEXT_METRICS::default();
            unsafe { self.dw.CreateTextLayout(&t, &k, 4096.0, 100.0)?.GetMetrics(&mut s)? };
            Ok(s.widthIncludingTrailingWhitespace.ceil())
        };
        do_().unwrap_or(0.0)
    }
}

/// Một lượt vẽ: vừa vẽ vừa ghi lại chỗ nào bấm được, nên hình và chỗ bấm không thể lệch nhau.
pub struct Khung<'a, N> {
    pub v: &'a Ve,
    pub m: Bang,
    /// Nút đang có chuột ở trên, và nút đang được chọn bằng bàn phím.
    pub re: Option<N>,
    pub phim: Option<N>,
    pub nut: Vec<(O, N)>,
}

impl<'a, N: Copy + PartialEq> Khung<'a, N> {
    pub fn moi(v: &'a Ve, m: Bang, re: Option<N>, phim: Option<N>) -> Self {
        Khung { v, m, re, phim, nut: Vec::new() }
    }

    /// Ghi chỗ bấm và tô nền khi rê chuột. Gọi trước khi vẽ nội dung của nút.
    pub fn bam(&mut self, n: N, r: O, bo: f32) {
        if self.re == Some(n) {
            self.v.dac(r, bo, self.m.nen2);
        }
        self.vien_phim(n, r, bo);
        self.nut.push((r, n));
    }

    pub fn vien_phim(&self, n: N, r: O, bo: f32) {
        if self.phim == Some(n) {
            self.v.vien(r, bo, 2.0, self.m.chu);
        }
    }

    /// Con trỏ gõ chữ, đứng ngay sau `t` trong ô `r`.
    pub fn con_tro(&self, t: &str, r: O, co: f32) {
        let (x, tam) = ((r.left + self.v.rong(t, co, Net::Thuong)).min(r.right), (r.top + r.bottom) / 2.0);
        self.v.dac(o(x, tam - 9.0, 1.5, 18.0), 0.0, self.m.chu);
    }

    /// Nút có chữ. `chinh` là nút của việc chính, tô màu nhấn.
    pub fn nut_chu(&mut self, n: N, r: O, bo: f32, chu: &str, chinh: bool) {
        let m = self.m;
        if chinh {
            self.v.dac(r, bo, m.dam);
            if self.re == Some(n) {
                self.v.vien(r, bo, 2.0, m.chu);
            }
            self.nut.push((r, n));
        } else {
            self.bam(n, r, bo);
            self.v.vien(r, bo, 1.0, m.vien);
        }
        self.v.chu(chu, r, 14.0, Net::Dam, Can::Giua, if chinh { chu_tren(m.dam) } else { m.chu });
        self.vien_phim(n, O { left: r.left - 3.0, top: r.top - 3.0, right: r.right + 3.0, bottom: r.bottom + 3.0 }, bo + 3.0);
    }
}

/// Nút nằm dưới điểm này.
pub fn tim<N: Copy>(nut: &[(O, N)], x: f32, y: f32) -> Option<N> {
    nut.iter().find(|(r, _)| trong(r, x, y)).map(|(_, n)| *n)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Huong {
    Truoc,
    Sau,
    Len,
    Xuong,
}

/// Nút kế tiếp khi đi bằng bàn phím. Lên xuống thì lấy nút gần nhất ở hàng trên, hàng dưới.
pub fn di<N: Copy + PartialEq>(nut: &[(O, N)], tu: Option<N>, h: Huong) -> Option<N> {
    let Some(i) = nut.iter().position(|(_, n)| Some(*n) == tu) else { return nut.first().map(|x| x.1) };
    let n = nut.len();
    let tam = |r: &O| ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    let day = tam(&nut[i].0);
    let j = match h {
        Huong::Sau => Some((i + 1) % n),
        Huong::Truoc => Some((i + n - 1) % n),
        Huong::Len | Huong::Xuong => {
            let dau = if h == Huong::Xuong { 1.0 } else { -1.0 };
            let xa = |j: &usize| {
                let t = tam(&nut[*j].0);
                (t.1 - day.1) * dau * 10.0 + (t.0 - day.0).abs()
            };
            (0..n).filter(|j| (tam(&nut[*j].0).1 - day.1) * dau > 1.0).min_by(|a, b| xa(a).total_cmp(&xa(b)))
        }
    };
    Some(nut[j.unwrap_or(i)].1)
}
