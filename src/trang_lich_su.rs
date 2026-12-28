//! Trang "Lịch sử": bốn biểu đồ nhỏ cùng trục giờ và những app ngốn CPU nhất.

use std::path::Path;

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::FileTimeToSystemTime;

use crate::lich_su::{self as ls, Cot, Dong};
use crate::ve::{Can, Khung, Net, O, o};

/// Tên, số giờ, mỗi cột bao nhiêu phút, vạch dưới trục cách nhau bao nhiêu phút.
pub const KHOANG: [(&str, u32, u32, u32); 3] = [("24 giờ", 24, 5, 360), ("7 ngày", 168, 30, 1440), ("30 ngày", 720, 120, 7200)];
const SO: [(&str, &str); 4] = [("CPU", "%"), ("RAM", "%"), ("GPU", "%"), ("Nhiệt độ CPU", "°C")];
const KHE: f32 = 24.0;

#[derive(Default)]
pub struct Xem {
    pub khoang: usize,
    tu: u32,
    cot: Vec<Cot>,
    tong: [Option<(u32, u32)>; 4],
    app: Vec<(String, u32, f32)>,
    /// Cột con chuột đang chỉ.
    pub re: Option<usize>,
}

impl Xem {
    pub fn doc(&mut self, file: &Path) {
        let (_, gio, buoc, _) = KHOANG[self.khoang];
        self.nap(&ls::doc(file, ls::phut_nay().saturating_sub(gio * 60)), ls::phut_nay(), gio, buoc);
    }

    fn nap(&mut self, ds: &[Dong], nay: u32, gio: u32, buoc: u32) {
        let cot = (gio * 60 / buoc) as usize;
        self.tu = (nay / buoc + 1) * buoc - gio * 60;
        (self.cot, self.tong, self.app, self.re) = (ls::gom(ds, self.tu, buoc, cot), ls::tong_ket(ds), ls::ngon(ds), None);
    }

    /// Bốn khung biểu đồ trong `vung`.
    fn khung(vung: O) -> [O; 4] {
        let rong = (vung.right - vung.left - KHE) / 2.0;
        std::array::from_fn(|i| o(vung.left + (i % 2) as f32 * (rong + KHE), vung.top + 26.0 + (i / 2) as f32 * 146.0, rong, 90.0))
    }

    /// Cột nằm dưới con chuột.
    pub fn cot_o(&self, vung: O, x: f32, y: f32) -> Option<usize> {
        let r = Self::khung(vung).into_iter().find(|r| x >= r.left && x < r.right && y >= r.top - 26.0 && y < r.bottom + 20.0)?;
        Some(((x - r.left) / (r.right - r.left) * self.cot.len() as f32) as usize).filter(|i| *i < self.cot.len())
    }

    pub fn ve<N: Copy + PartialEq>(&self, k: &mut Khung<N>, vung: O) {
        let m = k.m;
        if self.app.is_empty() && self.tong == [None; 4] {
            return k.v.chu("Chưa có dữ liệu. Hãy quay lại sau vài phút.", o(vung.left, vung.top, vung.right - vung.left, 120.0), 14.0, Net::Thuong, Can::Giua, m.phu);
        }
        let (_, _, buoc, vach) = KHOANG[self.khoang];
        for (i, r) in Self::khung(vung).into_iter().enumerate() {
            let ((ten, dv), rong, cao) = (SO[i], r.right - r.left, r.bottom - r.top);
            let dau = o(r.left, r.top - 26.0, rong, 22.0);
            k.v.chu(ten, dau, 14.0, Net::Dam, Can::Trai, m.chu);
            let chu = match (self.re, self.tong[i]) {
                (Some(c), _) => format!("{}: {}", gio(self.tu + c as u32 * buoc, true), self.cot[c][i].map_or("không có dữ liệu".into(), |s| format!("{s:.0}{dv}"))),
                (_, Some((tb, cao))) => format!("trung bình {tb}{dv}, cao nhất {cao}{dv}"),
                _ if i == 3 => "chưa bật đo nhiệt độ".into(),
                _ => "không có dữ liệu".into(),
            };
            k.v.chu(&chu, dau, 14.0, Net::Thuong, Can::Phai, if self.re.is_some() { m.chu } else { m.phu });
            k.v.dac(r, 6.0, m.nen2);
            for phan in [0.25, 0.5, 0.75] {
                k.v.duong((r.left, r.top + cao * phan), (r.right, r.top + cao * phan), 1.0, m.vien);
            }
            let buoc_x = rong / self.cot.len() as f32;
            let x = |c: usize| r.left + (c as f32 + 0.5) * buoc_x;
            // Lúc tắt máy không có số: đường đứt ra ở đó, không nối bừa qua.
            let diem: Vec<_> = self.cot.iter().enumerate().map(|(c, s)| s[i].map(|s| (x(c), r.bottom - 1.0 - s.min(100.0) / 100.0 * (cao - 2.0)))).collect();
            for doan in diem.split(Option::is_none).filter(|d| !d.is_empty()) {
                let mut d: Vec<_> = doan.iter().flatten().copied().collect();
                if d.len() == 1 {
                    d = vec![(d[0].0 - buoc_x / 2.0, d[0].1), (d[0].0 + buoc_x / 2.0, d[0].1)];
                }
                let mut day = d.clone();
                day.extend([(d[d.len() - 1].0, r.bottom), (d[0].0, r.bottom)]);
                k.v.dien(&day, m.nen2.pha(m.nhan, 0.18));
                k.v.duong_gay(&d, 1.5, m.nhan);
            }
            if let Some(c) = self.re {
                k.v.duong((x(c), r.top), (x(c), r.bottom), 1.0, m.chu);
                if let Some(p) = diem[c] {
                    k.v.dac(o(p.0 - 4.0, p.1 - 4.0, 8.0, 8.0), 4.0, m.nhan);
                }
            }
            // Vạch rơi đúng giờ chẵn hay đầu ngày của Việt Nam.
            let mut t = (self.tu + 420).div_ceil(vach) * vach - 420;
            while t < self.tu + self.cot.len() as u32 * buoc {
                let x = r.left + (t - self.tu) as f32 / buoc as f32 * buoc_x;
                if x > r.left + 20.0 && x < r.right - 20.0 {
                    k.v.chu(&if vach < 1440 { gio(t, false) } else { ngay(t) }, o(x - 30.0, r.bottom + 2.0, 60.0, 18.0), 12.0, Net::Thuong, Can::Giua, m.phu);
                }
                t += vach;
            }
        }

        let y = vung.top + 304.0;
        k.v.chu("App dùng nhiều CPU nhất", o(vung.left, y, 400.0, 24.0), 14.0, Net::Dam, Can::Trai, m.chu);
        let so = ((vung.bottom - y - 28.0) / 36.0).max(0.0) as usize;
        if self.app.is_empty() {
            k.v.chu("Chưa app nào dùng nhiều CPU.", o(vung.left, y + 28.0, 800.0, 36.0), 14.0, Net::Thuong, Can::Trai, m.phu);
        }
        let nhat = self.app.first().map_or(1.0, |a| a.1 as f32 * a.2);
        for (i, (ten, phut, tb)) in self.app.iter().take(so.min(8)).enumerate() {
            let y = y + 28.0 + i as f32 * 36.0;
            k.v.chu_gon(ten, o(vung.left, y, 240.0, 36.0), 14.0, Net::Thuong, false, m.chu);
            let het = vung.right - vung.left - 256.0 - 330.0;
            k.v.dac(o(vung.left + 256.0, y + 12.0, (het * *phut as f32 * tb / nhat).max(4.0), 12.0), 4.0, m.nhan);
            let lau = if *phut < 60 { format!("{phut} phút") } else { format!("{} giờ {:02} phút", phut / 60, phut % 60) };
            k.v.chu(&format!("{lau}, trung bình {tb:.0}% CPU"), o(vung.right - 320.0, y, 320.0, 36.0), 14.0, Net::Thuong, Can::Phai, m.phu);
        }
    }
}

fn viet_nam(phut: u32) -> SYSTEMTIME {
    let v = ((phut as u64 + 420) * 60 + 11_644_473_600) * 10_000_000;
    let mut t = SYSTEMTIME::default();
    let _ = unsafe { FileTimeToSystemTime(&FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 }, &mut t) };
    t
}

fn ngay(phut: u32) -> String {
    let t = viet_nam(phut);
    format!("{:02}/{:02}", t.wDay, t.wMonth)
}

fn gio(phut: u32, ca_ngay: bool) -> String {
    let t = viet_nam(phut);
    let g = format!("{:02}:{:02}", t.wHour, t.wMinute);
    if ca_ngay { format!("{g} ngày {}", ngay(phut)) } else { g }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use crate::ve::Ve;

    /// Số giả giống một ngày thật: tắt máy buổi đêm, làm việc buổi chiều.
    pub fn gia(nay: u32, ngay: u32) -> Vec<Dong> {
        (nay - ngay * 1440..nay)
            .filter(|p| (p / 60 + 7) % 24 >= 8)
            .map(|p| {
                let s = (p % 1000 * 7919 % 23) as u8 + if (p / 60 + 7) % 24 > 14 { 35 } else { 8 };
                Dong { phut: p, so: [s, 50 + s / 4, s / 2, 40 + s / 3], cua: s / 2, app: ["Google Chrome", "UP - Video Editor", "Claude", "Microsoft Excel"][(p / 95 % 4) as usize].into() }
            })
            .collect()
    }

    #[test]
    fn cot_va_gio() {
        let nay = 29_807_000; // 14:20 ngày 03/09/2026 ở Việt Nam
        for (i, (_, gio, buoc, _)) in KHOANG.into_iter().enumerate() {
            let mut x = Xem { khoang: i, ..Default::default() };
            x.nap(&gia(nay, 31)[..], nay, gio, buoc);
            assert!(x.cot.len() >= 288 && x.tu + x.cot.len() as u32 * buoc > nay, "phut vua xong phai nam trong bieu do");
            assert!(x.cot.iter().any(|c| c[0].is_none()) && x.cot.last().is_some());
            let vung = o(24.0, 176.0, 1032.0, 608.0);
            let r = Xem::khung(vung);
            assert_eq!((x.cot_o(vung, r[1].left, r[1].top), x.cot_o(vung, r[0].right - 0.01, r[0].top), x.cot_o(vung, 30.0, 700.0)), (Some(0), Some(x.cot.len() - 1), None));
            let v = Ve::mo().unwrap();
            let mut k = Khung::<u8>::moi(&v, CaiDat::default().bang(), None, None);
            x.re = Some(x.cot.len() - 1);
            x.ve(&mut k, vung);
        }
        assert_eq!((gio(29_807_000, true), ngay(29_807_000 - 1440)), ("14:20 ngày 03/09".into(), "02/09".into()));
    }
}
