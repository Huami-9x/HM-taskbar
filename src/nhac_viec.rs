//! Hiểu câu nhắc việc tiếng Việt: "6 giờ chiều gọi mẹ", "mai 9h họp", "sau 10 phút tắt bếp", "28/12 14:30 nộp báo cáo".
//! Ý tưởng theo lịch của PixelPerch (MIT, Copyright Rover1218), phần này viết mới cho tiếng Việt.

use crate::am_lich::jd;
use crate::menu_start::khong_dau;

/// Ngày Julius và phút trong ngày, theo giờ Việt Nam.
pub type Luc = (i32, i32);

#[derive(Debug, PartialEq)]
pub enum Hieu {
    /// Lúc nào, và việc gì.
    Duoc(Luc, String),
    ThieuGio,
    DaQua,
}

const NGAY: i32 = 24 * 60;
const GOC: i32 = 2_440_588; // 01/01/1970

/// Giây tính từ 1970.
pub fn ra_giay((ngay, phut): Luc) -> i64 {
    (ngay - GOC) as i64 * 86_400 + phut as i64 * 60 - 7 * 3600
}

pub fn tu_giay(giay: i64) -> Luc {
    let phut = giay.div_euclid(60) + 7 * 60;
    (GOC + phut.div_euclid(NGAY as i64) as i32, phut.rem_euclid(NGAY as i64) as i32)
}

/// Ngày, tháng, năm của một ngày Julius.
pub fn ngay_thang(j: i32) -> (i32, i32, i32) {
    let b = (4 * (j + 32_044) + 3) / 146_097;
    let c = j + 32_044 - 146_097 * b / 4;
    let d = (4 * c + 3) / 1461;
    let e = c - 1461 * d / 4;
    let m = (5 * e + 2) / 153;
    (e - (153 * m + 2) / 5 + 1, m + 3 - 12 * (m / 10), 100 * b + d - 4800 + m / 10)
}

/// "18:00 hôm nay", "09:00 ngày mai", "14:30 thứ Sáu 01/01".
pub fn ke((ngay, phut): Luc, nay: i32) -> String {
    let gio = format!("{:02}:{:02}", phut / 60, phut % 60);
    match ngay - nay {
        0 => format!("{gio} hôm nay"),
        1 => format!("{gio} ngày mai"),
        _ => {
            let (n, t, _) = ngay_thang(ngay);
            format!("{gio} {} {n:02}/{t:02}", ["thứ Hai", "thứ Ba", "thứ Tư", "thứ Năm", "thứ Sáu", "thứ Bảy", "Chủ Nhật"][(ngay % 7) as usize])
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Buoi {
    Sang,
    Trua,
    Chieu,
    Toi,
    Dem,
}

#[derive(Clone, Copy)]
struct Ngay {
    jd: i32,
    /// Tên thứ thì qua giờ rồi là tính tuần sau.
    lap: bool,
}

struct Cau<'a> {
    goc: Vec<&'a str>,
    tu: Vec<String>,
    /// Câu gõ không dấu thì so chữ cũng bỏ dấu.
    co_dau: bool,
}

const GIO: [&str; 3] = ["giờ", "h", "g"];
const PHUT: [&str; 3] = ["phút", "p", "ph"];

impl Cau<'_> {
    fn la(&self, i: usize, ds: &[&str]) -> bool {
        self.tu.get(i).is_some_and(|t| ds.iter().any(|k| t == k || !self.co_dau && *t == khong_dau(k)))
    }

    /// Số viết bằng chữ số hay bằng chữ, và chiếm mấy từ.
    fn so(&self, i: usize) -> Option<(i32, usize)> {
        const DON: [&[&str]; 9] = [&["một", "mốt"], &["hai"], &["ba"], &["bốn", "tư"], &["năm", "lăm"], &["sáu"], &["bảy", "bẩy"], &["tám"], &["chín"]];
        if let Ok(n) = self.tu.get(i)?.parse::<u16>() {
            return Some((n as i32, 1));
        }
        let don = |i| DON.iter().position(|k| self.la(i, k)).map(|n| n as i32 + 1);
        if self.la(i, &["mười"]) {
            return Some(don(i + 1).map_or((10, 1), |n| (10 + n, 2)));
        }
        let n = don(i)?;
        if self.la(i + 1, &["mươi"]) { Some(don(i + 2).map_or((n * 10, 2), |m| (n * 10 + m, 3))) } else { Some((n, 1)) }
    }

    /// Giờ, phút cộng thêm (kém thì âm), giờ có ghi rõ kiểu 24 tiếng không, và chiếm mấy từ.
    fn gio(&self, i: usize) -> Option<(i32, i32, bool, usize)> {
        let t = self.tu.get(i)?;
        let (dau, con) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
        let (h, mut phut, mut n) = if (1..=2).contains(&dau.len()) && !con.is_empty() {
            let duoi = ["giờ", "gio", "h", "g", ":"].iter().find_map(|s| con.strip_prefix(s).map(|r| (*s, r.trim_end_matches(['p', '\'']))))?;
            let phut = match duoi {
                (":", "") => return None,
                (_, "") => None,
                (_, r) if r.len() <= 2 => Some(r.parse::<u8>().ok()? as i32),
                _ => return None,
            };
            (dau.parse().ok()?, phut, 1)
        } else {
            let (h, k) = self.so(i)?;
            if !self.la(i + k, &GIO) {
                return None;
            }
            (h, None, k + 1)
        };
        if phut.is_none() {
            if self.la(i + n, &["rưỡi"]) {
                (phut, n) = (Some(30), n + 1);
            } else if self.la(i + n, &["kém"]) && let Some((p, k)) = self.so(i + n + 1) {
                (phut, n) = (Some(-p), n + 1 + k);
                n += self.la(i + n, &PHUT) as usize;
            } else if let Some((p, k)) = self.so(i + n) {
                // "6 giờ 30 gọi mẹ" là 6 giờ 30, còn "6 giờ 2 người tới" thì không.
                let co_phut = self.la(i + n + k, &PHUT);
                if co_phut || (10..60).contains(&p) {
                    (phut, n) = (Some(p), n + k + co_phut as usize);
                }
            }
        }
        let phut = phut.unwrap_or(0);
        ((0..=24).contains(&h) && phut.abs() < 60).then_some((h, phut, h > 12 || h == 0 || dau.len() == 2 && dau.starts_with('0'), n))
    }

    /// Bao nhiêu phút hay bao nhiêu ngày nữa (`true` là ngày), và chiếm mấy từ.
    fn nua(&self, i: usize) -> Option<(i32, bool, usize)> {
        let sau = self.la(i, &["sau"]) as usize;
        let mut j = i + sau;
        const DON: [(&[&str], i32); 4] = [(&["phút", "p", "ph"], 1), (&["giờ", "tiếng", "h", "g"], 60), (&["ngày"], NGAY), (&["tuần"], 7 * NGAY)];
        let don = |j: usize| DON.iter().find(|d| self.la(j, d.0)).map(|d| d.1);
        let t = self.tu.get(j)?;
        let cho = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
        let (mut phut, d) = if self.la(j, &["nửa"]) {
            let d = don(j + 1).filter(|d| *d == 60)?;
            j += 2;
            (d / 2, d)
        } else if cho > 0 {
            // "30p", "2h" viết liền.
            let d = DON.iter().find(|d| d.0.iter().any(|k| t[cho..] == **k || t[cho..] == khong_dau(k)))?.1;
            j += 1;
            (t[..cho].parse::<u16>().ok()? as i32 * d, d)
        } else {
            let (n, k) = self.so(j)?;
            let d = don(j + k)?;
            j += k + 1;
            (n * d, d)
        };
        j += self.la(j, &["đồng"]) as usize * 2;
        if d == 60 {
            if self.la(j, &["rưỡi"]) {
                (phut, j) = (phut + 30, j + 1);
            } else if let Some((p, k)) = self.so(j) && self.la(j + k, &PHUT) {
                (phut, j) = (phut + p, j + k + 1);
            }
        }
        let nua = self.la(j, &["nữa"]);
        (sau == 1 || nua).then_some((if d >= NGAY { phut / NGAY } else { phut }, d >= NGAY, j + nua as usize - i))
    }

    fn buoi(&self, i: usize) -> Option<Buoi> {
        [(&["sáng"][..], Buoi::Sang), (&["trưa"], Buoi::Trua), (&["chiều"], Buoi::Chieu), (&["tối"], Buoi::Toi), (&["đêm", "khuya"], Buoi::Dem)].iter().find(|b| self.la(i, b.0)).map(|b| b.1)
    }

    fn ngay(&self, i: usize, nay: i32) -> Option<(Ngay, usize)> {
        let mot = |jd, n| Some((Ngay { jd, lap: false }, n));
        if self.la(i, &["hôm"]) && self.la(i + 1, &["nay"]) {
            return mot(nay, 2);
        }
        if self.la(i, &["nay"]) && (i == 0 || self.buoi(i - 1).is_some()) {
            return mot(nay, 1);
        }
        let co = self.la(i, &["ngày"]) as usize;
        // "gọi Mai lúc 5h": Mai viết hoa giữa câu là tên người.
        if self.la(i + co, &["mai"]) && (i == 0 || self.goc[i + co].starts_with('m')) {
            return mot(nay + 1, co + 1);
        }
        if self.la(i + co, &["mốt"]) || co == 1 && self.la(i + 1, &["kia"]) {
            return mot(nay + 2, co + 1);
        }
        if let Some((thu, mut n)) = self.thu(i) {
            if self.la(i + n, &["tuần"]) && self.la(i + n + 1, &["sau", "tới"]) {
                return mot(nay - nay % 7 + 7 + thu, n + 2);
            }
            n += if self.la(i + n, &["tuần"]) && self.la(i + n + 1, &["này"]) { 2 } else if self.la(i + n, &["này", "tới"]) { 1 } else { 0 };
            return Some((Ngay { jd: nay + (thu - nay % 7).rem_euclid(7), lap: true }, n));
        }
        // "28/12", "28/12/2026", "ngày 28", "ngày 28 tháng 12", "28 tháng 12".
        let so: Vec<Option<i32>> = self.tu.get(i + co)?.split(['/', '-']).map(|p| p.parse::<u16>().ok().map(i32::from)).collect();
        let (_, thang, nam) = ngay_thang(nay);
        let hop = |d: i32, m: i32, y: i32| (1..=12).contains(&m) && (1970..2200).contains(&y) && ngay_thang(jd(d, m, y)) == (d, m, y);
        match so[..] {
            [Some(d), Some(m)] => (0..2).map(|k| nam + k).find(|y| hop(d, m, *y) && jd(d, m, *y) >= nay).and_then(|y| mot(jd(d, m, y), co + 1)),
            [Some(d), Some(m), Some(y)] => {
                let y = if y < 100 { y + 2000 } else { y };
                hop(d, m, y).then(|| mot(jd(d, m, y), co + 1)).flatten()
            }
            _ => {
                let (d, k) = self.so(i + co)?;
                if self.la(i + co + k, &["tháng"]) && let Some((m, l)) = self.so(i + co + k + 1) {
                    return (0..2).map(|k| nam + k).find(|y| hop(d, m, *y) && jd(d, m, *y) >= nay).and_then(|y| mot(jd(d, m, y), co + k + 1 + l));
                }
                if co == 0 {
                    return None;
                }
                (0..3).map(|b| ((thang - 1 + b) % 12 + 1, nam + (thang - 1 + b) / 12)).find(|(m, y)| hop(d, *m, *y) && jd(d, *m, *y) >= nay).and_then(|(m, y)| mot(jd(d, m, y), 1 + k))
            }
        }
    }

    /// Thứ Hai là 0.
    fn thu(&self, i: usize) -> Option<(i32, usize)> {
        if self.la(i, &["chủ"]) && self.la(i + 1, &["nhật"]) {
            return Some((6, 2));
        }
        if self.la(i, &["cn"]) {
            return Some((6, 1));
        }
        let (n, k) = if self.la(i, &["thứ"]) { self.so(i + 1).map(|(n, k)| (n, k + 1))? } else { (self.tu.get(i)?.strip_prefix('t')?.parse().ok()?, 1) };
        (2..=7).contains(&n).then_some((n - 2, k))
    }
}

pub fn hieu(cau: &str, nay: Luc) -> Hieu {
    let goc: Vec<&str> = cau.split_whitespace().collect();
    let tu: Vec<String> = goc.iter().map(|t| t.trim_matches([',', '.', ';', '!', '?', '(', ')', '"']).to_lowercase()).collect();
    let c = Cau { co_dau: khong_dau(cau) != cau.to_lowercase(), goc, tu };
    let n = c.tu.len();
    let mut giu = vec![true; n];
    let (mut gio, mut buoi, mut ngay, mut them) = (None, None, None, None);
    let mut i = 0;
    // "nhắc tôi 6 giờ gọi mẹ"
    if c.la(0, &["nhắc", "nhớ"]) {
        i = 1 + c.la(1, &["tôi", "tui", "t", "mình", "em", "anh", "chị"]) as usize;
        giu[..i].fill(false);
    }
    // Từ đứng ngay sau phần giờ hay ngày.
    let mut sat = usize::MAX;
    while i < n {
        let so = if let Some((v, la_ngay, k)) = c.nua(i).filter(|v| if v.1 { ngay.is_none() } else { them.is_none() && gio.is_none() }) {
            if la_ngay { ngay = Some(Ngay { jd: nay.0 + v, lap: false }) } else { them = Some(v) }
            k
        } else if gio.is_none() && let Some((h, p, ro, k)) = c.gio(i) {
            gio = Some((h, p, ro));
            k
        } else if ngay.is_none() && let Some((d, k)) = c.ngay(i, nay.0) {
            ngay = Some(d);
            k
        } else if buoi.is_none() && let Some(b) = c.buoi(i).filter(|_| sat == i || c.gio(i + 1).is_some() || c.ngay(i + 1, nay.0).is_some()) {
            buoi = Some(b);
            // "ăn tối 7h": vẫn là buổi tối, nhưng chữ "tối" thuộc về việc.
            if i > 0 && c.la(i - 1, &["ăn", "bữa", "cơm"]) {
                i += 1;
                continue;
            }
            1
        } else {
            i += 1;
            continue;
        };
        giu[i..i + so].fill(false);
        for j in (0..i).rev().take_while(|j| c.la(*j, &["lúc", "vào", "hồi"])) {
            giu[j] = false;
        }
        i += so;
        sat = i;
    }
    let viec = c.goc.iter().zip(&giu).filter(|g| *g.1).map(|g| *g.0).collect::<Vec<_>>().join(" ");
    let viec = viec.trim_matches([' ', ',', '.', ';', ':', '-']);
    let mut chu = viec.chars();
    let viec = chu.next().map_or("Hẹn giờ".into(), |d| d.to_uppercase().chain(chu).collect::<String>());

    let duoc = |jd: i32, phut: i32| Hieu::Duoc((jd + phut.div_euclid(NGAY), phut.rem_euclid(NGAY)), viec.clone());
    if let Some(p) = them {
        return duoc(nay.0, nay.1 + p);
    }
    let hom_nay = ngay.is_none_or(|d| d.jd == nay.0 && !d.lap);
    let phut = match (gio, buoi) {
        (Some((h, p, ro)), b) => {
            let h = match b {
                Some(Buoi::Sang) if h == 12 => 0,
                Some(Buoi::Trua) if h < 10 => h + 12,
                Some(Buoi::Chieu) if h < 12 => h + 12,
                Some(Buoi::Toi) if h <= 12 => h + 12,
                // "1 giờ đêm nay" là rạng sáng mai.
                Some(Buoi::Dem) if h <= 5 => h + 24,
                Some(Buoi::Dem) if h <= 12 => h + 12,
                None if !ro && h < 12 => {
                    // Không nói sáng hay chiều: hôm nay thì lấy lần tới gần nhất, ngày khác thì 1 tới 4 giờ là buổi chiều.
                    if hom_nay && h * 60 + p > nay.1 { h } else if hom_nay && (h + 12) * 60 + p > nay.1 { h + 12 } else if h < 5 { h + 12 } else { h }
                }
                _ => h,
            };
            h * 60 + p
        }
        (None, Some(b)) => [8, 12, 15, 20, 22][b as usize] * 60,
        (None, None) if !hom_nay => 8 * 60,
        _ => return Hieu::ThieuGio,
    };
    match ngay {
        None => duoc(nay.0 + (phut <= nay.1) as i32, phut),
        Some(d) if (d.jd - nay.0) * NGAY + phut > nay.1 => duoc(d.jd, phut),
        Some(d) if d.lap => duoc(d.jd + 7, phut),
        _ => Hieu::DaQua,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thứ Hai 28/12/2026, 10 giờ sáng.
    fn nay() -> Luc {
        (jd(28, 12, 2026), 600)
    }

    #[test]
    fn hieu_cau_tieng_viet() {
        let j = nay().0;
        for (cau, ngay, gio, viec) in [
            ("6 giờ chiều gọi mẹ", 0, 1800, "Gọi mẹ"),
            ("gọi mẹ lúc 6 giờ chiều", 0, 1800, "Gọi mẹ"),
            ("nhắc tôi 6h chiều nay gọi mẹ", 0, 1800, "Gọi mẹ"),
            ("mai 9h họp nhóm", 1, 900, "Họp nhóm"),
            ("9h sáng mai họp nhóm", 1, 900, "Họp nhóm"),
            ("sáng mai 9h30 họp", 1, 930, "Họp"),
            ("chiều mai 3h họp", 1, 1500, "Họp"),
            ("mai 3h họp", 1, 1500, "Họp"),
            ("mai 5h sáng ra sân bay", 1, 500, "Ra sân bay"),
            ("mai 03:15 dậy", 1, 315, "Dậy"),
            ("sau 10 phút tắt bếp", 0, 1010, "Tắt bếp"),
            ("tắt bếp 10 phút nữa", 0, 1010, "Tắt bếp"),
            ("30p nữa lấy đồ giặt", 0, 1030, "Lấy đồ giặt"),
            ("nửa tiếng nữa uống thuốc", 0, 1030, "Uống thuốc"),
            ("1 tiếng rưỡi nữa đón con", 0, 1130, "Đón con"),
            ("sau 2 tiếng 15 phút gọi lại", 0, 1215, "Gọi lại"),
            ("hai tiếng nữa gọi lại", 0, 1200, "Gọi lại"),
            ("3 ngày nữa 9h nộp bài", 3, 900, "Nộp bài"),
            ("20 giờ xem phim", 0, 2000, "Xem phim"),
            ("20:45 xem phim", 0, 2045, "Xem phim"),
            ("7h đi bộ", 0, 1900, "Đi bộ"),
            ("11h ăn cơm", 0, 1100, "Ăn cơm"),
            ("ăn tối 7h với mẹ", 0, 1900, "Ăn tối với mẹ"),
            ("tối nay ăn phở", 0, 2000, "Ăn phở"),
            ("12 giờ trưa ăn cơm", 0, 1200, "Ăn cơm"),
            ("1 giờ trưa ngủ", 0, 1300, "Ngủ"),
            ("12 giờ đêm tắt máy", 1, 0, "Tắt máy"),
            ("6 giờ rưỡi chiều đón con", 0, 1830, "Đón con"),
            ("5 giờ kém 15 chiều đi về", 0, 1645, "Đi về"),
            ("6 giờ 30 phút chiều tập", 0, 1830, "Tập"),
            ("sáu giờ ba mươi chiều tập", 0, 1830, "Tập"),
            ("mười hai giờ trưa ăn cơm", 0, 1200, "Ăn cơm"),
            ("thứ 6 8h30 sáng nộp báo cáo", 4, 830, "Nộp báo cáo"),
            ("thứ sáu tuần sau nộp báo cáo", 11, 800, "Nộp báo cáo"),
            ("t7 đi chợ", 5, 800, "Đi chợ"),
            ("chủ nhật 9h về quê", 6, 900, "Về quê"),
            ("thứ hai 9h họp", 7, 900, "Họp"),
            ("thứ hai 11h họp", 0, 1100, "Họp"),
            ("28/12 14:30 nộp báo cáo", 0, 1430, "Nộp báo cáo"),
            ("1/1 về quê", 4, 800, "Về quê"),
            ("ngày 3 tháng 1 đám cưới 11h", 6, 1100, "Đám cưới"),
            ("ngày 5 đóng tiền nhà", 8, 800, "Đóng tiền nhà"),
            ("mốt 8h đi khám", 2, 800, "Đi khám"),
            ("ngày kia đi khám", 2, 800, "Đi khám"),
            ("6h gọi Mai", 0, 1800, "Gọi Mai"),
            ("6 gio chieu goi me", 0, 1800, "Goi me"),
            ("sang mai 9h hop", 1, 900, "Hop"),
            ("10 phút nữa", 0, 1010, "Hẹn giờ"),
            ("18h, mua sữa.", 0, 1800, "Mua sữa"),
        ] {
            assert_eq!(hieu(cau, nay()), Hieu::Duoc((j + ngay, gio / 100 * 60 + gio % 100), viec.into()), "{cau}");
        }
    }

    #[test]
    fn thieu_gio_va_qua_gio() {
        for cau in ["", "gọi mẹ", "hôm nay mua sữa", "mua 2 cân thịt", "31/2 gì đó", "họp 25h"] {
            assert_eq!(hieu(cau, nay()), Hieu::ThieuGio, "{cau}");
        }
        for cau in ["8 giờ sáng nay họp", "hôm nay 9:00 sáng họp", "1/1/2020 cũ rồi"] {
            assert_eq!(hieu(cau, nay()), Hieu::DaQua, "{cau}");
        }
    }

    #[test]
    fn doi_ngay_gio_hai_chieu() {
        for j in (jd(1, 1, 1990)..jd(1, 1, 2060)).step_by(17) {
            let (d, m, y) = ngay_thang(j);
            assert_eq!(jd(d, m, y), j);
            assert_eq!(tu_giay(ra_giay((j, 1439))), (j, 1439));
        }
        // 31/12/2026 17:00 giờ quốc tế là 0 giờ 01/01/2027 ở Việt Nam.
        assert_eq!(tu_giay(1_798_736_400), (jd(1, 1, 2027), 0));
        let j = nay().0;
        assert_eq!([(j, 1080), (j + 1, 540), (j + 4, 870)].map(|l| ke(l, j)), ["18:00 hôm nay", "09:00 ngày mai", "14:30 thứ Sáu 01/01"]);
    }
}
