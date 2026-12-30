//! Xếp và gom nhóm app ghim trong menu Start. Phần này chỉ tính trên danh sách, không đụng tới cửa sổ.

use crate::cai_dat::{CaiDat, NhomStart};

/// Ô nhóm trong danh sách của Start mang dấu này, theo sau là app đầu của nhóm.
pub const DAU_NHOM: &str = "nhom:";
pub const TEN: &str = "Nhóm";

/// Thả icon vào đâu.
#[derive(Clone, Debug, PartialEq)]
pub enum Dich {
    /// Ngay trước ô này; `None` là cuối danh sách.
    Truoc(Option<String>),
    /// Gom chung với ô này.
    Vao(String),
    /// Ra khỏi nhóm đang mở.
    Ra,
}

fn giong(o: &NhomStart, ma: &str) -> bool {
    let muc = ma.strip_prefix(DAU_NHOM).unwrap_or(ma);
    o.app.iter().any(|a| a.eq_ignore_ascii_case(muc))
}

/// Các ô ở mục "Đã ghim": ô có một app là icon thường, từ hai app là nhóm.
pub fn cac_o(c: &CaiDat) -> Vec<NhomStart> {
    let ghim = c.ghim_start.as_deref().unwrap_or_default();
    let mut ra: Vec<NhomStart> = Vec::new();
    for m in ghim {
        if ra.iter().any(|o| giong(o, m)) {
            continue;
        }
        ra.push(match c.nhom_start.iter().find(|n| giong(n, m)) {
            // Bản cũ có thể đã bỏ ghim vài app mà không biết tới nhóm.
            Some(n) => NhomStart { ten: n.ten.clone(), app: n.app.iter().filter(|a| ghim.iter().any(|g| g.eq_ignore_ascii_case(a))).cloned().collect() },
            None => NhomStart { ten: String::new(), app: vec![m.clone()] },
        });
    }
    ra
}

/// Ghi lại vào cài đặt. Ô chỉ còn một app thì thành icon thường.
pub fn ghi(c: &mut CaiDat, o: Vec<NhomStart>) {
    c.ghim_start = Some(o.iter().flat_map(|o| o.app.clone()).collect());
    c.nhom_start = o.into_iter().filter(|o| o.app.len() > 1).collect();
}

/// Nhóm có app này.
pub fn nhom_cua<'a>(o: &'a [NhomStart], ma: &str) -> Option<&'a NhomStart> {
    o.iter().find(|o| o.app.len() > 1 && giong(o, ma))
}

/// Lấy một app, hay cả nhóm, ra khỏi chỗ cũ. Để lại ô rỗng cho các ô khác khỏi đổi số thứ tự.
fn lay(o: &mut [NhomStart], ma: &str) -> NhomStart {
    match o.iter_mut().find(|o| giong(o, ma)) {
        Some(o) if ma.starts_with(DAU_NHOM) => std::mem::take(o),
        Some(o) => {
            o.app.retain(|a| !a.eq_ignore_ascii_case(ma));
            NhomStart { ten: String::new(), app: vec![ma.into()] }
        }
        None => NhomStart { ten: String::new(), app: vec![ma.into()] },
    }
}

pub fn bo(o: &mut Vec<NhomStart>, ma: &str) {
    lay(o, ma);
    o.retain(|o| !o.app.is_empty());
}

/// `mo` là một app của nhóm đang mở; `None` là đang ở danh sách ngoài.
pub fn tha(o: &mut Vec<NhomStart>, mo: Option<&str>, ma: &str, dich: &Dich) {
    let cho = |o: &[NhomStart], k: &str| o.iter().position(|o| giong(o, k));
    let nhom = mo.and_then(|m| cho(o, m));
    match (dich, nhom) {
        (Dich::Truoc(k), Some(n)) => {
            let ds = &mut o[n].app;
            if k.as_deref().is_some_and(|k| k.eq_ignore_ascii_case(ma)) {
                return;
            }
            ds.retain(|a| !a.eq_ignore_ascii_case(ma));
            let i = k.as_ref().and_then(|k| ds.iter().position(|a| a.eq_ignore_ascii_case(k))).unwrap_or(ds.len());
            ds.insert(i, ma.into());
        }
        (Dich::Truoc(k), None) => {
            let i = k.as_ref().and_then(|k| cho(o, k)).unwrap_or(o.len());
            let x = lay(o, ma);
            o.insert(i, x);
        }
        (Dich::Vao(k), _) => {
            let Some(i) = cho(o, k) else { return };
            let x = lay(o, ma);
            o[i].app.extend(x.app);
            if o[i].ten.is_empty() {
                o[i].ten = TEN.into();
            }
        }
        (Dich::Ra, Some(n)) => {
            let x = lay(o, ma);
            o.insert(n + 1, x);
        }
        (Dich::Ra, None) => {}
    }
    o.retain(|o| !o.app.is_empty());
}

/// Bỏ nhóm: app nằm lại đúng chỗ của nhóm.
pub fn tan(o: &mut Vec<NhomStart>, ma: &str) {
    *o = std::mem::take(o).into_iter().flat_map(|o| if giong(&o, ma) { o.app.into_iter().map(|a| NhomStart { ten: String::new(), app: vec![a] }).collect() } else { vec![o] }).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "a [b c] d" là a, nhóm b c, rồi d.
    fn dung(t: &str) -> CaiDat {
        let mut o: Vec<NhomStart> = Vec::new();
        let mut trong = false;
        for m in t.split(' ') {
            let ten = m.trim_matches(['[', ']']).to_string();
            if trong { o.last_mut().unwrap().app.push(ten) } else { o.push(NhomStart { ten: if m.starts_with('[') { TEN.into() } else { String::new() }, app: vec![ten] }) }
            trong = (trong || m.starts_with('[')) && !m.ends_with(']');
        }
        let mut c = CaiDat::default();
        ghi(&mut c, o);
        c
    }

    fn xem(c: &CaiDat) -> String {
        cac_o(c).iter().map(|o| if o.app.len() > 1 { format!("[{}]", o.app.join(" ")) } else { o.app[0].clone() }).collect::<Vec<_>>().join(" ")
    }

    fn keo(t: &str, mo: Option<&str>, ma: &str, d: Dich) -> String {
        let mut c = dung(t);
        let mut o = cac_o(&c);
        tha(&mut o, mo, ma, &d);
        ghi(&mut c, o);
        xem(&c)
    }

    fn truoc(k: &str) -> Dich {
        Dich::Truoc(Some(k.into()))
    }

    #[test]
    fn xep_o_ngoai() {
        assert_eq!(keo("a b c d", None, "d", truoc("b")), "a d b c");
        assert_eq!(keo("a b c d", None, "a", truoc("c")), "b a c d");
        assert_eq!(keo("a b c", None, "a", Dich::Truoc(None)), "b c a");
        assert_eq!(keo("a b c", None, "b", truoc("b")), "a b c", "tha tai cho");
        assert_eq!(keo("a b", None, "moi", truoc("b")), "a moi b", "keo app chua ghim vao thi ghim luon");
        assert_eq!(keo("a [b c] d", None, "nhom:b", truoc("a")), "[b c] a d");
        assert_eq!(keo("a [b c] d", None, "d", truoc("nhom:b")), "a d [b c]");
    }

    #[test]
    fn gom_va_dua_ra() {
        assert_eq!(keo("a b c", None, "c", Dich::Vao("a".into())), "[a c] b");
        assert_eq!(keo("a [b c] d", None, "A", Dich::Vao("nhom:b".into())), "[b c A] d", "khong phan biet hoa thuong");
        assert_eq!(keo("a [b c]", None, "b", Dich::Vao("nhom:b".into())), "a [c b]", "da o trong nhom thi khong bi nhan doi");
        assert_eq!(keo("a [b c d]", None, "b", truoc("a")), "b a [c d]", "keo tu Tat ca app: ra khoi nhom cu");
        assert_eq!(keo("a", None, "a", Dich::Vao("a".into())), "a");
        assert_eq!(keo("[a b c] d", Some("a"), "c", truoc("a")), "[c a b] d");
        assert_eq!(keo("[a b c] d", Some("a"), "a", Dich::Truoc(None)), "[b c a] d");
        assert_eq!(keo("[a b c] d", Some("a"), "b", truoc("b")), "[a b c] d");
        assert_eq!(keo("[a b c] d", Some("a"), "a", Dich::Ra), "[b c] a d");
        assert_eq!(keo("[a b] d", Some("a"), "a", Dich::Ra), "b a d", "con mot app thi nhom tan");
    }

    #[test]
    fn bo_ghim_va_ban_cu() {
        let mut c = dung("a [b c d] e");
        c.ghim_start.as_mut().unwrap().retain(|m| m != "b");
        assert_eq!(xem(&c), "a [c d] e", "ban cu bo ghim mot app trong nhom");
        let mut o = cac_o(&c);
        bo(&mut o, "c");
        ghi(&mut c, o);
        assert_eq!((xem(&c).as_str(), c.nhom_start.len()), ("a d e", 0));
        let mut o = cac_o(&dung("a [b c] d"));
        tan(&mut o, "nhom:b");
        ghi(&mut c, o);
        assert_eq!((xem(&c).as_str(), c.nhom_start.len()), ("a b c d", 0));
        assert_eq!(nhom_cua(&cac_o(&dung("a [b c]")), "c").map(|n| n.ten.as_str()), Some(TEN));
        assert!(nhom_cua(&cac_o(&dung("a [b c]")), "a").is_none());
    }
}
