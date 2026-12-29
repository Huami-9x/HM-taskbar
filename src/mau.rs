//! Bảng màu: nền, 48 màu nhấn của Windows, và phép chỉnh màu cho chữ luôn dễ đọc.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mau(pub u32);

impl Mau {
    pub fn tu_chuoi(s: &str) -> Option<Mau> {
        let h = s.strip_prefix('#').filter(|h| h.len() == 6)?;
        u32::from_str_radix(h, 16).ok().map(Mau)
    }
    pub fn chuoi(self) -> String {
        format!("#{:06X}", self.0)
    }
    pub fn rgb(self) -> [f32; 3] {
        [16, 8, 0].map(|b| ((self.0 >> b) & 0xFF) as f32)
    }
    /// Pha `phan` (0 tới 1) của `kia` vào màu này.
    pub fn pha(self, kia: Mau, phan: f32) -> Mau {
        let (a, b) = (self.rgb(), kia.rgb());
        let c = |i: usize| (a[i] + (b[i] - a[i]) * phan).round() as u32;
        Mau(c(0) << 16 | c(1) << 8 | c(2))
    }
}

pub struct Nen {
    pub ma: &'static str,
    pub ten: &'static str,
    pub nen: Mau,
    pub nen2: Mau,
    pub vien: Mau,
    pub chu: Mau,
    pub phu: Mau,
}

const fn nen(ma: &'static str, ten: &'static str, m: [u32; 5]) -> Nen {
    Nen { ma, ten, nen: Mau(m[0]), nen2: Mau(m[1]), vien: Mau(m[2]), chu: Mau(m[3]), phu: Mau(m[4]) }
}

pub const NEN: [Nen; 5] = [
    nen("toi", "Tối", [0x202020, 0x2F2F2F, 0x4A4A4A, 0xFFFFFF, 0xC8C8C8]),
    nen("sang", "Sáng", [0xF3F3F3, 0xE4E4E4, 0xC9C9C9, 0x1B1B1B, 0x555555]),
    nen("den", "Đen", [0x000000, 0x1C1C1C, 0x383838, 0xFFFFFF, 0xBDBDBD]),
    nen("tim", "Tím đen", [0x170A1C, 0x26132D, 0x432A4B, 0xFBF6FC, 0xBBA9C2]),
    nen("xanh", "Xanh đêm", [0x0B1626, 0x16263C, 0x2C4260, 0xF4F8FD, 0xA9BACF]),
];

pub const HONG: Mau = Mau(0xFF64B5);

/// 48 màu nhấn trong Cài đặt Windows, đã đối chiếu với uxtheme.dll.
#[rustfmt::skip]
pub const WINDOWS: [u32; 48] = [
    0xFFB900, 0xFF8C00, 0xF7630C, 0xCA5010, 0xDA3B01, 0xEF6950, 0xD13438, 0xFF4343, 0xE74856, 0xE81123, 0xEA005E, 0xC30052,
    0xE3008C, 0xBF0077, 0xC239B3, 0x9A0089, 0x0078D4, 0x0063B1, 0x8E8CD8, 0x6B69D6, 0x8764B8, 0x744DA9, 0xB146C2, 0x881798,
    0x0099BC, 0x2D7D9A, 0x00B7C3, 0x038387, 0x00B294, 0x018574, 0x00CC6A, 0x10893E, 0x7A7574, 0x5D5A58, 0x68768A, 0x515C6B,
    0x567C73, 0x486860, 0x498205, 0x107C10, 0x767676, 0x4C4A48, 0x69797E, 0x4A5459, 0x647C64, 0x525E54, 0x847545, 0x7E735F,
];

fn sang_toi(m: Mau) -> f32 {
    let [r, g, b] = m.rgb().map(|v| {
        let v = v / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn tuong_phan(a: Mau, b: Mau) -> f32 {
    let (x, y) = (sang_toi(a), sang_toi(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Đen hay trắng, cái nào đọc rõ hơn trên nền `m`.
pub fn chu_tren(m: Mau) -> Mau {
    if tuong_phan(m, Mau(0)) >= tuong_phan(m, Mau(0xFFFFFF)) { Mau(0) } else { Mau(0xFFFFFF) }
}

/// Giữ nguyên màu đã chọn nếu đủ rõ trên nền; không thì pha dần với trắng hoặc đen cho tới 4,5:1.
pub fn hop_nen(m: Mau, n: &Nen) -> Mau {
    let dich = chu_tren(n.nen);
    (0..=20).map(|i| m.pha(dich, i as f32 / 20.0)).find(|c| tuong_phan(*c, n.nen).min(tuong_phan(*c, n.nen2)) >= 4.5).unwrap_or(dich)
}

/// Mọi màu một cửa sổ cần. `dam` là màu nhấn đúng như đã chọn (nút, mảng lớn), `nhan` là bản dễ đọc (chữ, nét mảnh).
#[derive(Clone, Copy, PartialEq)]
pub struct Bang {
    pub nen: Mau,
    pub nen2: Mau,
    pub vien: Mau,
    pub chu: Mau,
    pub phu: Mau,
    pub nhan: Mau,
    pub dam: Mau,
    pub xuong: Mau,
    pub len: Mau,
    /// Nhiệt độ: mát, ấm, nóng. Cố định, không theo màu nhấn.
    pub nhiet: [Mau; 3],
}

pub fn bang(n: &Nen, nhan: Mau) -> Bang {
    Bang { nen: n.nen, nen2: n.nen2, vien: n.vien, chu: n.chu, phu: n.phu, nhan: hop_nen(nhan, n), dam: nhan, xuong: hop_nen(Mau(0x6FE3A5), n), len: hop_nen(Mau(0x7DB7FF), n), nhiet: [0x22C55E, 0xFFB800, 0xFF4343].map(|c| hop_nen(Mau(c), n)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moi_chu_deu_de_doc_tren_moi_nen() {
        let mut so = 0;
        let mut dat = |a: Mau, b: Mau, ten: &str| {
            assert!(tuong_phan(a, b) >= 4.5, "{ten}: {} tren {} = {:.2}", a.chuoi(), b.chuoi(), tuong_phan(a, b));
            so += 1;
        };
        for n in &NEN {
            for m in WINDOWS.into_iter().map(Mau).chain([HONG, Mau(0), Mau(0xFFFFFF)]) {
                let b = bang(n, m);
                for nen in [b.nen, b.nen2] {
                    for chu in [b.chu, b.phu, b.nhan, b.xuong, b.len].into_iter().chain(b.nhiet) {
                        dat(chu, nen, n.ten);
                    }
                }
                dat(chu_tren(b.dam), b.dam, "nut");
            }
        }
        assert_eq!(so, 5 * 51 * 17);
    }

    #[test]
    fn mau_trong_anh_nguoi_dung_giu_nguyen() {
        assert_eq!(hop_nen(HONG, &NEN[3]), HONG);
        assert_eq!(Mau::tu_chuoi("#FF64B5"), Some(HONG));
        assert_eq!((Mau::tu_chuoi("FF64B5"), Mau::tu_chuoi("#12"), Mau::tu_chuoi("#GGGGGG")), (None, None, None));
        assert_eq!(HONG.chuoi(), "#FF64B5");
    }
}
