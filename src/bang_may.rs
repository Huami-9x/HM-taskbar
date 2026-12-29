//! Bảng thông số máy, mở khi bấm vào cụm CPU hay GPU trên thanh: bốn biểu đồ 60 giây, các app ngốn máy nhất, nút đóng app.
//! Hỏi trước khi đóng; xin app tự đóng để còn kịp lưu, quá ba giây mới cho ép (cách của PixelPerch, MIT, Copyright Rover1218).

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::cai_dat::BoCuc;
use crate::mau::Mau;
use crate::may::{LICH_SU, SO_GIAY, So, ram_tong};
use crate::thanh::{MOC_CPU, MOC_GPU, Nut as NutThanh, mau_nhiet};
use crate::tien_trinh::{self as tt, Id, NHOM, Nhom, dung_luong, phan_tram};
use crate::ve::{Can, Huong, Khung, Net, O, di, o, tim};
use crate::{App, app, diem, gui, mo_quan_ly, quyen, theo_doi_chuot};

/// Có danh sách app mới.
const TIN_MOI: u32 = WM_APP + 11;
const RONG: f32 = 480.0;
const CAO: f32 = 384.0;
const HANG: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    /// Nút X của hàng thứ mấy.
    Dong(usize),
    DongThat,
    Thoi,
    QuanLy,
}

#[derive(Clone, Copy, PartialEq)]
enum Buoc {
    Hoi,
    /// Đã xin app tự đóng.
    Cho(Instant),
    Ep,
}

/// App đang được đóng. Giữ sẵn danh sách tiến trình lúc bấm, để cái bị đóng đúng là cái người dùng thấy.
struct Dong {
    khoa: String,
    ten: String,
    ds: Vec<Id>,
    buoc: Buoc,
}

pub struct BangMay {
    pub h: HWND,
    hang: Vec<Nhom>,
    nut: Vec<(O, Nut)>,
    re: Option<Nut>,
    phim: Option<Nut>,
    /// Còn giữ thì luồng đọc tiến trình còn chạy.
    doc: Option<Sender<()>>,
    dong: Option<Dong>,
    /// Bấm nút trên thanh để đóng thì bảng đã tự đóng vì mất chỗ đứng trước: đừng mở lại ngay.
    dong_luc: Instant,
    /// Mở từ khối nào trên thanh thì bảng đứng cùng bên với khối đó.
    tu: NutThanh,
}

impl BangMay {
    pub fn moi(h: HWND) -> BangMay {
        BangMay { h, hang: Vec::new(), nut: Vec::new(), re: None, phim: None, doc: None, dong: None, dong_luc: Instant::now(), tu: NutThanh::Cpu }
    }
}

/// App dùng CPU và RAM nhiều nhất, cộng phần trăm của cả hai.
fn ngon_nhat(mut ds: Vec<Nhom>, ram: u64) -> Vec<Nhom> {
    let diem = |n: &Nhom| n.so.cpu + n.so.ram as f32 * 100.0 / ram as f32;
    ds.sort_by(|a, b| diem(b).total_cmp(&diem(a)));
    ds.truncate(HANG);
    ds
}

fn bieu_do(k: &Khung<Nut>, r: O, ten: &str, chu: &str, nhiet: Option<(String, Mau)>, ds: &[f32]) {
    let (m, cao, buoc) = (k.m, r.bottom - r.top, (r.right - r.left) / (SO_GIAY - 1) as f32);
    k.v.trong_khung_bo(r, 6.0, 1.0, || {
        k.v.dac(r, 0.0, m.nen2);
        let dau = r.right - ds.len().saturating_sub(1) as f32 * buoc;
        let duong: Vec<_> = ds.iter().enumerate().map(|(i, v)| (dau + i as f32 * buoc, r.bottom - 1.0 - v.min(100.0) / 100.0 * (cao - 2.0))).collect();
        if duong.len() > 1 {
            let mut day = duong.clone();
            day.extend([(r.right, r.bottom), (dau, r.bottom)]);
            k.v.dien(&day, nen_bieu_do(m.nen2, m.nhan));
            k.v.duong_gay(&duong, 1.5, m.nhan);
        }
    });
    let mut d = o(r.left + 7.0, r.top + 3.0, r.right - r.left - 14.0, 16.0);
    k.v.chu(ten, d, 12.0, Net::Thuong, Can::Trai, m.chu);
    if let Some((t, mau)) = nhiet {
        k.v.chu(&t, d, 12.0, Net::Dam, Can::Phai, mau);
        d.right -= k.v.rong(&t, 12.0, Net::Dam) + 5.0;
    }
    k.v.chu(chu, d, 12.0, Net::Dam, Can::Phai, m.chu);
}

fn nen_bieu_do(nen2: Mau, nhan: Mau) -> Mau {
    nen2.pha(nhan, 0.35)
}

fn ve(k: &mut Khung<Nut>, b: BoCuc, ti_le: f32, ls: &[So], nhiet: Option<u32>, hang: &[Nhom], dong: Option<&Dong>) {
    let (goc, bo) = if b == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 22.0) };
    let m = k.m;
    k.v.dac(o(0.0, 0.0, RONG, CAO), goc, m.nen);
    k.v.vien(o(0.0, 0.0, RONG, CAO), goc, 1.0, m.vien);
    let ten = "Thông số máy";
    k.v.chu(ten, o(18.0, 16.0, 200.0, 24.0), 16.0, Net::Dam, Can::Trai, m.chu);
    k.v.chu("60 giây gần nhất", o(18.0 + k.v.rong(ten, 16.0, Net::Dam) + 8.0, 17.0, 200.0, 24.0), 14.0, Net::Thuong, Can::Trai, m.phu);

    let nay = ls.last().copied().unwrap_or_default();
    let co_do = |t: Option<u32>, moc| t.map(|t| (format!("{t}°C"), mau_nhiet(&m, t, moc)));
    let gpu = nay.gpu.map_or(["--".into(), "--".into()], |g| [g.dung, g.vram].map(|v| format!("{v}%")));
    let [chu_gpu, chu_vram] = gpu;
    let lay = |f: fn(&So) -> u32| ls.iter().map(|s| f(s) as f32).collect::<Vec<_>>();
    let bon: [(&str, String, Option<(String, Mau)>, Vec<f32>); 4] = [
        ("CPU", format!("{}%", nay.cpu), co_do(nhiet, MOC_CPU), lay(|s| s.cpu)),
        ("RAM", format!("{}%", nay.ram), None, lay(|s| s.ram)),
        ("GPU", chu_gpu, co_do(nay.gpu.and_then(|g| g.nhiet), MOC_GPU), lay(|s| s.gpu.map_or(0, |g| g.dung))),
        ("VRAM", chu_vram, None, lay(|s| s.gpu.map_or(0, |g| g.vram))),
    ];
    // CPU và GPU có thêm nhiệt độ nên cần rộng hơn.
    for ((ten, chu, nhiet, ds), (x, rong)) in bon.into_iter().zip([(18.0, 122.0), (148.0, 88.0), (244.0, 122.0), (374.0, 88.0)]) {
        bieu_do(k, o(x, 52.0, rong, 42.0), ten, &chu, nhiet, &ds);
    }

    for (t, x, can) in [("App dùng nhiều nhất", 18.0, Can::Trai), ("CPU", 230.0, Can::Phai), ("RAM", 310.0, Can::Phai)] {
        k.v.chu(t, o(x, 106.0, if can == Can::Trai { 200.0 } else { 100.0 }, 18.0), 12.0, Net::Thuong, can, m.phu);
    }
    if hang.is_empty() {
        k.v.chu("Đang tải…", o(18.0, 128.0, 444.0, 46.0), 14.0, Net::Thuong, Can::Trai, m.phu);
    }
    for (i, n) in hang.iter().enumerate() {
        let y = 128.0 + i as f32 * 46.0;
        k.v.dac(o(18.0, y, 444.0, 1.0), 0.0, m.vien);
        let anh = o(18.0, y + 11.0, 24.0, 24.0);
        match n.duong.as_ref().and_then(|d| tt::hinh(d, (24.0 * ti_le).round() as i32)) {
            Some(a) => k.v.anh(&a, anh),
            None => k.v.hinh('\u{ECAA}', anh, 18.0, m.phu),
        }
        let chu = |rong: f32| o(52.0, y, rong, 46.0);
        if let Some(d) = dong.filter(|d| d.khoa == n.khoa) {
            let (cau, nut) = match d.buoc {
                Buoc::Hoi => (format!("Đóng {}?", d.ten), Some("Đóng")),
                Buoc::Cho(_) => (format!("Đang đóng {}…", d.ten), None),
                Buoc::Ep => (format!("{} chưa đóng được", d.ten), Some("Ép đóng")),
            };
            k.v.chu_gon(&cau, chu(if nut.is_some() { 218.0 } else { 400.0 }), 14.0, Net::Dam, false, m.chu);
            if let Some(t) = nut {
                k.nut_chu(Nut::DongThat, o(278.0, y + 1.0, 100.0, 44.0), bo, t, true);
                k.nut_chu(Nut::Thoi, o(386.0, y + 1.0, 76.0, 44.0), bo, "Huỷ", false);
            }
            continue;
        }
        k.v.chu_gon(&n.ten, chu(200.0), 14.0, Net::Thuong, false, m.chu);
        k.v.chu(&phan_tram(n.so.cpu), o(230.0, y, 100.0, 46.0), 14.0, Net::Thuong, Can::Phai, m.chu);
        k.v.chu(&dung_luong(n.so.ram), o(310.0, y, 100.0, 46.0), 14.0, Net::Thuong, Can::Phai, m.chu);
        if !n.giu() {
            let x = o(418.0, y + 1.0, 44.0, 44.0);
            k.bam(Nut::Dong(i), x, bo);
            k.v.hinh('\u{E711}', x, 14.0, m.chu);
        }
    }
    k.nut_chu(Nut::QuanLy, o(18.0, 322.0, 444.0, 44.0), bo, "Mở Quản lý máy", false);
}

impl App {
    pub fn mo_bang_may(&mut self, tu: NutThanh) {
        let b = &mut self.bang_may;
        if b.doc.is_some() || b.dong_luc.elapsed() < Duration::from_millis(250) {
            return self.dong_bang_may();
        }
        self.hen_goi_y(false);
        let b = &mut self.bang_may;
        (b.hang, b.re, b.phim, b.dong, b.tu) = (Vec::new(), None, None, None, tu);
        let so = b.h.0 as isize;
        b.doc = Some(tt::theo_doi(move || gui(so, TIN_MOI)));
        let h = b.h;
        self.ve_bang_may();
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(h);
        }
    }

    fn dong_bang_may(&mut self) {
        let b = &mut self.bang_may;
        if b.doc.take().is_some() {
            (b.dong_luc, b.dong) = (Instant::now(), None);
            let _ = unsafe { ShowWindow(b.h, SW_HIDE) };
        }
    }

    /// Gọi mỗi giây và mỗi khi có gì đổi; bảng đang đóng thì không làm gì.
    pub fn ve_bang_may(&mut self) {
        if self.bang_may.doc.is_none() {
            return;
        }
        let ho = ((if self.c.bo_cuc == BoCuc::MotThanh { 8.0 } else { 12.0 }) * self.ti_le) as i32;
        let (rong, cao) = ((RONG * self.ti_le).ceil() as i32, (CAO * self.ti_le).ceil() as i32);
        let phai = self.vung.right - ((if self.c.bo_cuc == BoCuc::MotThanh { 8.0 } else { 16.0 }) * self.ti_le) as i32;
        let ben_trai = self.cho_nut(self.bang_may.tu).is_some_and(|r| r.right < (self.vung.left + self.vung.right) / 2);
        let phai = if ben_trai { self.vung.left + self.vung.right - phai + rong } else { phai };
        let r = RECT { left: phai - rong, top: self.vung.top - ho - cao, right: phai, bottom: self.vung.top - ho };
        let ls: Vec<So> = LICH_SU.lock().unwrap().iter().copied().collect();
        let b = &self.bang_may;
        let mut nut = Vec::new();
        let xong = self.v.len_cua_so(b.h, r, self.ti_le, |v| {
            let mut k = Khung::moi(v, self.c.bang(), b.re, b.phim);
            ve(&mut k, self.c.bo_cuc, self.ti_le, &ls, self.d.nhiet, &b.hang, b.dong.as_ref());
            nut = k.nut;
        });
        self.bang_may.nut = nut;
        self.bo_ve_hong(xong);
    }

    fn co_so_moi(&mut self) {
        let b = &mut self.bang_may;
        if let Some(d) = &mut b.dong {
            // Đang hỏi thì giữ yên các hàng, không cho nút chạy đi dưới con chuột.
            if !tt::con_chay(&d.ds) {
                b.dong = None;
            } else if matches!(d.buoc, Buoc::Cho(t) if t.elapsed() > Duration::from_secs(3)) {
                d.buoc = Buoc::Ep;
            }
        }
        if b.dong.is_none() {
            b.hang = ngon_nhat(NHOM.lock().unwrap().clone(), ram_tong());
        }
        self.ve_bang_may();
    }

    fn bam_bang_may(&mut self, n: Nut) {
        let b = &mut self.bang_may;
        match n {
            Nut::Dong(i) => {
                if let Some(n) = b.hang.get(i) {
                    b.dong = Some(Dong { khoa: n.khoa.clone(), ten: n.ten.clone(), ds: n.id(), buoc: Buoc::Hoi });
                    b.phim = b.phim.map(|_| Nut::Thoi);
                }
            }
            Nut::Thoi => b.dong = None,
            Nut::DongThat => {
                if let Some(d) = &mut b.dong {
                    let ep = d.buoc == Buoc::Ep;
                    d.buoc = Buoc::Cho(Instant::now());
                    if d.ds.iter().any(|id| tt::la_admin(id.pid)) {
                        // Hỏi quyền đúng lúc cần, chỉ cho lần đóng này.
                        let viec = format!("dong {}", d.ds.iter().map(|id| format!("{}:{}", id.pid, id.tao)).collect::<Vec<_>>().join(" "));
                        std::thread::spawn(move || quyen::xin(&viec, true));
                    } else if ep {
                        tt::ket_thuc(&d.ds);
                    } else if tt::xin_dong(&d.ds) == 0 {
                        d.buoc = Buoc::Ep; // không có cửa sổ nào để xin
                    }
                }
            }
            Nut::QuanLy => {
                self.dong_bang_may();
                mo_quan_ly();
            }
        }
        self.ve_bang_may();
    }
}

pub extern "system" fn tin_bang_may(h: HWND, tin: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let re = |a: &mut App, n: Option<Nut>| {
        if a.bang_may.re != n {
            a.bang_may.re = n;
            a.ve_bang_may();
        }
    };
    let cho = |a: &mut App| {
        let (x, y) = diem(lp, a.ti_le);
        tim(&a.bang_may.nut, x, y)
    };
    match tin {
        TIN_MOI => _ = app(App::co_so_moi),
        WM_MOUSEMOVE => {
            theo_doi_chuot(h);
            app(|a| {
                let n = cho(a);
                re(a, n)
            });
        }
        WM_MOUSELEAVE => _ = app(|a| re(a, None)),
        WM_LBUTTONUP => {
            app(|a| {
                a.bang_may.phim = None;
                if let Some(n) = cho(a) {
                    a.bam_bang_may(n);
                }
            });
        }
        WM_KEYDOWN => {
            let lui = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            app(|a| {
                let b = &mut a.bang_may;
                let huong = match VIRTUAL_KEY(wp.0 as u16) {
                    VK_ESCAPE if b.dong.is_some() => return a.bam_bang_may(Nut::Thoi),
                    VK_ESCAPE => return a.dong_bang_may(),
                    VK_RETURN | VK_SPACE => {
                        if let Some(n) = b.phim {
                            a.bam_bang_may(n);
                        }
                        return;
                    }
                    VK_TAB if lui => Huong::Truoc,
                    VK_TAB | VK_RIGHT => Huong::Sau,
                    VK_LEFT => Huong::Truoc,
                    VK_UP => Huong::Len,
                    VK_DOWN => Huong::Xuong,
                    _ => return,
                };
                b.phim = di(&b.nut, b.phim, huong);
                a.ve_bang_may();
            });
        }
        // Bấm ra ngoài thì đóng. Hộp hỏi quyền của Windows cũng làm mất chỗ đứng trước, việc đóng app vẫn chạy tiếp.
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => crate::roi_di(h, wp, lp, App::dong_bang_may),
        _ => return unsafe { DefWindowProcW(h, tin, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::mau::{HONG, NEN, WINDOWS, bang, tuong_phan};
    use crate::may::Gpu;
    use crate::tien_trinh::{SoDo, TienTrinh};
    use crate::ve::Ve;

    fn nhom(ten: &str, cpu: f32, gb: f32) -> Nhom {
        let so = SoDo { cpu, ram: (gb * 1073741824.0) as u64, ..Default::default() };
        Nhom { khoa: ten.into(), ten: ten.into(), file: format!("{ten}.exe"), con: vec![TienTrinh { id: Id { pid: 1, tao: 1 }, cha: 0, so }], so, duong: None }
    }

    #[test]
    fn chon_app_ngon_nhat() {
        let ds = vec![nhom("nhe", 0.1, 0.1), nhom("ram", 0.0, 16.0), nhom("cpu", 30.0, 0.1), nhom("a", 1.0, 1.0), nhom("b", 2.0, 1.0)];
        assert_eq!(ngon_nhat(ds, 32 << 30).iter().map(|n| n.ten.as_str()).collect::<Vec<_>>(), ["ram", "cpu", "b", "a"]);
    }

    /// Chữ trên biểu đồ nằm trên cả nền thường lẫn phần đã tô.
    #[test]
    fn chu_tren_bieu_do_de_doc() {
        for n in &NEN {
            for nhan in WINDOWS.into_iter().map(Mau).chain([HONG]) {
                let m = bang(n, nhan);
                let t = tuong_phan(m.chu, nen_bieu_do(m.nen2, m.nhan));
                assert!(t >= 4.5, "{} {}: {t:.2}", n.ten, nhan.chuoi());
            }
        }
    }

    #[test]
    fn nut_du_lon_va_khong_de_nhau() {
        let v = Ve::mo().unwrap();
        let mut hang: Vec<_> = (0..HANG).map(|i| nhom(&format!("App tên khá dài để xem có bị cắt gọn không {i}"), 100.0, 99.9)).collect();
        hang[3].file = "svchost.exe".into();
        let ls = [So { cpu: 100, ram: 100, gpu: Some(Gpu { dung: 100, vram: 100, nhiet: Some(100) }), ..Default::default() }; 60];
        for b in [BoCuc::MotThanh, BoCuc::BaCum] {
            for buoc in [None, Some(Buoc::Hoi), Some(Buoc::Cho(Instant::now())), Some(Buoc::Ep)] {
                let d = buoc.map(|buoc| Dong { khoa: hang[1].khoa.clone(), ten: hang[1].ten.clone(), ds: Vec::new(), buoc });
                let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
                ve(&mut k, b, 1.0, &ls, Some(100), &hang, d.as_ref());
                assert!(!k.nut.iter().any(|n| n.1 == Nut::Dong(3)), "phan loi cua Windows thi khong co nut dong");
                assert_eq!(k.nut.len(), match buoc { None => 4, Some(Buoc::Cho(_)) => 3, _ => 5 });
                for (i, (r, n)) in k.nut.iter().enumerate() {
                    assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0 && r.right <= RONG - 18.0 && r.bottom <= CAO - 18.0, "{n:?}");
                    assert!(k.nut[i + 1..].iter().all(|(q, _)| r.right <= q.left || q.right <= r.left || r.bottom <= q.top || q.bottom <= r.top), "{n:?}");
                }
            }
        }
        for (chu, ten, rong) in [("100%  100°C", "GPU", 108.0), ("100%", "VRAM", 74.0)] {
            let can = v.rong(chu, 12.0, Net::Dam) + v.rong(ten, 12.0, Net::Thuong);
            assert!(can < rong, "so dai nhat phai vua o bieu do: {can} trong {rong}");
        }
    }
}
