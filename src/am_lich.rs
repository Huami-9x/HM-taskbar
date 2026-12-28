//! Âm lịch Việt Nam (múi giờ 7), theo thuật toán Hồ Ngọc Đức công bố: tính ngày sóc và kinh độ mặt trời.
//! Tự tính vì lịch âm có sẵn của Windows báo lỗi trên máy người dùng.

use std::f64::consts::PI;

const MUI_GIO: f64 = 7.0;
const THANG: f64 = 29.530588853;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmLich {
    pub ngay: i32,
    pub thang: i32,
    pub nam: i32,
    pub nhuan: bool,
}

/// Số ngày Julius của một ngày dương lịch.
pub fn jd(ngay: i32, thang: i32, nam: i32) -> i32 {
    let a = (14 - thang) / 12;
    let (y, m) = (nam + 4800 - a, thang + 12 * a - 3);
    ngay + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045
}

/// Ngày chứa điểm sóc thứ `k` kể từ 1/1/1900.
fn ngay_soc(k: i32) -> i32 {
    let k = k as f64;
    let t = k / 1236.85;
    let (t2, t3) = (t * t, t * t * t);
    let sin = |do_: f64| (do_ * PI / 180.0).sin();
    let goc = 2415020.75933 + 29.53058868 * k + 0.0001178 * t2 - 0.000000155 * t3 + 0.00033 * sin(166.56 + 132.87 * t - 0.009173 * t2);
    let m = 359.2242 + 29.10535608 * k - 0.0000333 * t2 - 0.00000347 * t3;
    let mp = 306.0253 + 385.81691806 * k + 0.0107306 * t2 + 0.00001236 * t3;
    let f = 21.2964 + 390.67050646 * k - 0.0016528 * t2 - 0.00000239 * t3;
    let c = (0.1734 - 0.000393 * t) * sin(m) + 0.0021 * sin(2.0 * m) - 0.4068 * sin(mp) + 0.0161 * sin(2.0 * mp) - 0.0004 * sin(3.0 * mp) + 0.0104 * sin(2.0 * f)
        - 0.0051 * sin(m + mp)
        - 0.0074 * sin(m - mp)
        + 0.0004 * sin(2.0 * f + m)
        - 0.0004 * sin(2.0 * f - m)
        - 0.0006 * sin(2.0 * f + mp)
        + 0.0010 * sin(2.0 * f - mp)
        + 0.0005 * sin(2.0 * mp + m);
    let lech = -0.000278 + 0.000265 * t + 0.000262 * t2;
    (goc + c - lech + 0.5 + MUI_GIO / 24.0).floor() as i32
}

/// Cung hoàng đạo (0 tới 11) của mặt trời lúc đầu ngày `jd`.
fn cung(jd: i32) -> i32 {
    let t = (jd as f64 - 0.5 - MUI_GIO / 24.0 - 2451545.0) / 36525.0;
    let t2 = t * t;
    let sin = |do_: f64| (do_ * PI / 180.0).sin();
    let m = 357.52910 + 35999.05030 * t - 0.0001559 * t2 - 0.00000048 * t * t2;
    let l = 280.46645 + 36000.76983 * t + 0.0003032 * t2
        + (1.914600 - 0.004817 * t - 0.000014 * t2) * sin(m)
        + (0.019993 - 0.000101 * t) * sin(2.0 * m)
        + 0.000290 * sin(3.0 * m)
        - 0.00569
        - 0.00478 * sin(125.04 - 1934.136 * t);
    (l.rem_euclid(360.0) / 30.0).floor() as i32
}

/// Ngày bắt đầu tháng 11 âm (tháng chứa đông chí) của năm dương `nam`.
fn thang_11(nam: i32) -> i32 {
    let k = ((jd(31, 12, nam) - 2415021) as f64 / THANG).floor() as i32;
    let s = ngay_soc(k);
    if cung(s) >= 9 { ngay_soc(k - 1) } else { s }
}

/// Tháng nhuận là tháng thứ mấy sau tháng 11 bắt đầu ở `a11`.
fn thang_nhuan(a11: i32) -> i32 {
    let k = ((a11 as f64 - 2415021.076998695) / THANG + 0.5).floor() as i32;
    let mut i = 1;
    let mut nay = cung(ngay_soc(k + i));
    loop {
        let truoc = nay;
        i += 1;
        nay = cung(ngay_soc(k + i));
        if nay == truoc || i >= 14 {
            return i - 1;
        }
    }
}

pub fn am_lich(ngay: i32, thang: i32, nam: i32) -> AmLich {
    let n = jd(ngay, thang, nam);
    let k = ((n as f64 - 2415021.076998695) / THANG).floor() as i32;
    // Ước theo tháng trung bình có thể lệch một tháng về cả hai phía (ví dụ 7/5/2054).
    let dau = (k - 1..=k + 1).rev().map(ngay_soc).find(|d| *d <= n).unwrap();
    let nay = thang_11(nam);
    let (a11, b11, mut nam_am) = if nay >= dau { (thang_11(nam - 1), nay, nam) } else { (nay, thang_11(nam + 1), nam + 1) };
    let cach = (dau - a11) / 29;
    let (mut thang_am, mut nhuan) = (cach + 11, false);
    if b11 - a11 > 365 {
        let l = thang_nhuan(a11);
        if cach >= l {
            thang_am = cach + 10;
            nhuan = cach == l;
        }
    }
    if thang_am > 12 {
        thang_am -= 12;
    }
    if thang_am >= 11 && cach < 4 {
        nam_am -= 1;
    }
    AmLich { ngay: n - dau + 1, thang: thang_am, nam: nam_am, nhuan }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dung_voi_cac_ngay_da_biet() {
        // (dương lịch, âm lịch, nhuận). 1985, 2007 và 2030: Tết Việt Nam khác Tết Trung Quốc.
        let bang = [
            ((21, 1, 1985), (1, 1, 1985), false),
            ((5, 2, 2000), (1, 1, 2000), false),
            ((17, 2, 2007), (1, 1, 2007), false),
            ((25, 1, 2020), (1, 1, 2020), false),
            ((23, 5, 2020), (1, 4, 2020), true),
            ((12, 2, 2021), (1, 1, 2021), false),
            ((1, 2, 2022), (1, 1, 2022), false),
            ((21, 1, 2023), (30, 12, 2022), false),
            ((22, 1, 2023), (1, 1, 2023), false),
            ((22, 3, 2023), (1, 2, 2023), true),
            ((20, 4, 2023), (1, 3, 2023), false),
            ((10, 2, 2024), (1, 1, 2024), false),
            ((29, 1, 2025), (1, 1, 2025), false),
            ((25, 7, 2025), (1, 6, 2025), true),
            ((6, 10, 2025), (15, 8, 2025), false),
            ((17, 2, 2026), (1, 1, 2026), false),
            ((27, 12, 2026), (19, 11, 2026), false),
            ((6, 2, 2027), (1, 1, 2027), false),
            ((26, 1, 2028), (1, 1, 2028), false),
            ((23, 6, 2028), (1, 5, 2028), true),
            ((13, 2, 2029), (1, 1, 2029), false),
            ((2, 2, 2030), (1, 1, 2030), false),
        ];
        for ((d, m, y), (ngay, thang, nam), nhuan) in bang {
            assert_eq!(am_lich(d, m, y), AmLich { ngay, thang, nam, nhuan }, "{d}/{m}/{y}");
        }
    }

    #[test]
    fn ngay_am_noi_tiep_nhau_suot_hai_tram_nam() {
        // Ngày sau phải là ngày kế, hoặc mùng 1; tháng chỉ có 29 hoặc 30 ngày.
        let thang_co = |m: i32, y: i32| match m { 2 => 28 + (y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)) as i32, 4 | 6 | 9 | 11 => 30, _ => 31 };
        let mut truoc = am_lich(31, 12, 1899);
        for y in 1900..2100 {
            for m in 1..=12 {
                for d in 1..=thang_co(m, y) {
                    let nay = am_lich(d, m, y);
                    let ke = nay.ngay == truoc.ngay + 1 && (nay.thang, nay.nam, nay.nhuan) == (truoc.thang, truoc.nam, truoc.nhuan);
                    let sang = nay.ngay == 1 && (29..=30).contains(&truoc.ngay) && (nay.thang == truoc.thang % 12 + 1 || nay.thang == truoc.thang && nay.nhuan);
                    assert!(ke || sang, "{d}/{m}/{y}: {truoc:?} -> {nay:?}");
                    truoc = nay;
                }
            }
        }
    }
}
