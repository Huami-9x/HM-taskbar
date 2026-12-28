//! Nhắc việc, ghi chú và kệ file, lưu ở `so-tay.toml` cạnh file chạy. Chỉ ghi ra ổ đĩa khi có đổi.

use std::io::{Error, ErrorKind, Result};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct So {
    /// Đường dẫn các file để tạm trên kệ, mới nhất trước.
    pub ke: Vec<String>,
    /// Việc cần nhắc, gần nhất trước.
    pub nhac: Vec<Nhac>,
    /// Ghi chú, mới sửa trước.
    pub ghi: Vec<Ghi>,
}

/// `luc` ở cả hai loại là giây tính từ 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nhac {
    pub luc: i64,
    pub viec: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ghi {
    pub luc: i64,
    pub chu: String,
}

pub struct SoTay {
    pub d: So,
    da_ghi: So,
    file: PathBuf,
    /// File cũ có đó mà không đọc được, cũng không dời đi được: không ghi đè lên nó.
    khoa: bool,
}

impl SoTay {
    pub fn mo(file: PathBuf) -> SoTay {
        let (d, khoa) = match std::fs::read_to_string(&file) {
            Err(e) => (So::default(), e.kind() != ErrorKind::NotFound),
            Ok(t) => match toml::from_str(&t) {
                Ok(d) => (d, false),
                // Hỏng thì cất riêng ra, để còn cứu được chữ trong đó.
                Err(_) => (So::default(), std::fs::rename(&file, file.with_extension("hong")).is_err()),
            },
        };
        SoTay { da_ghi: d.clone(), d, file, khoa }
    }

    /// Ghi ra file tạm rồi đổi tên, để mất điện giữa chừng không hỏng file cũ.
    pub fn luu(&mut self) -> Result<()> {
        if self.d == self.da_ghi {
            return Ok(());
        }
        if self.khoa {
            return Err(Error::other("không đọc được file so-tay.toml cũ"));
        }
        let tam = self.file.with_extension("tam");
        std::fs::write(&tam, toml::to_string(&self.d).map_err(Error::other)?)?;
        std::fs::rename(tam, &self.file)?;
        self.da_ghi = self.d.clone();
        Ok(())
    }
}

impl So {
    pub fn them_nhac(&mut self, n: Nhac) {
        let i = self.nhac.partition_point(|x| x.luc <= n.luc);
        self.nhac.insert(i, n);
    }

    /// Lấy ra những việc đã tới giờ.
    pub fn toi_gio(&mut self, nay: i64) -> Vec<Nhac> {
        let n = self.nhac.iter().take_while(|n| n.luc <= nay).count();
        self.nhac.drain(..n).collect()
    }

    /// Để file lên kệ, cái mới lên đầu, trùng thì không thêm lần nữa.
    pub fn cat(&mut self, tep: Vec<String>) {
        self.ke.retain(|k| !tep.iter().any(|t| t.eq_ignore_ascii_case(k)));
        self.ke.splice(0..0, tep);
    }

    /// Sửa xong một ghi chú: trống thì bỏ, có đổi thì đưa lên đầu.
    pub fn sua_ghi(&mut self, i: usize, chu: String, luc: i64) {
        let Some(g) = self.ghi.get(i) else { return };
        if chu.trim().is_empty() {
            self.ghi.remove(i);
        } else if g.chu != chu {
            self.ghi.remove(i);
            self.ghi.insert(0, Ghi { luc, chu });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luu_doc_va_file_hong() {
        let f = std::env::temp_dir().join("thanh-rieng-thu-so-tay.toml");
        let _ = std::fs::remove_file(&f);
        let mut s = SoTay::mo(f.clone());
        s.luu().unwrap();
        assert!(!f.exists(), "khong doi thi khong ghi ra o dia");
        for luc in [30, 10, 20] {
            s.d.them_nhac(Nhac { luc, viec: format!("việc \"{luc}\"\n") });
        }
        s.d.cat(vec![r"C:\a b\ảnh.png".into()]);
        s.d.ghi.push(Ghi { luc: 1, chu: "dòng một\n\ndòng 'hai' = \\ [x]".into() });
        s.luu().unwrap();
        assert_eq!(SoTay::mo(f.clone()).d, s.d);
        let luc = |f: &PathBuf| std::fs::metadata(f).unwrap().modified().unwrap();
        let truoc = luc(&f);
        s.luu().unwrap();
        assert_eq!(luc(&f), truoc, "khong doi thi khong ghi lai");
        assert_eq!((s.d.toi_gio(20).iter().map(|n| n.luc).collect::<Vec<_>>(), s.d.nhac.len()), (vec![10, 20], 1));

        std::fs::write(&f, "ghi = hỏng").unwrap();
        let mut s = SoTay::mo(f.clone());
        assert_eq!((s.d == So::default(), std::fs::read_to_string(f.with_extension("hong")).unwrap().as_str()), (true, "ghi = hỏng"));
        s.d.cat(vec!["x".into()]);
        s.luu().unwrap();
        for d in ["toml", "hong"] {
            std::fs::remove_file(f.with_extension(d)).unwrap();
        }
    }

    #[test]
    fn ke_va_ghi_chu() {
        let mut s = So::default();
        s.cat(["a", "b"].map(Into::into).into());
        s.cat(["B", "c"].map(Into::into).into());
        assert_eq!(s.ke, ["B", "c", "a"]);
        s.ghi = [(1, "một"), (2, "hai"), (3, "ba")].map(|(luc, c)| Ghi { luc, chu: c.into() }).into();
        s.sua_ghi(1, "hai".into(), 9);
        assert_eq!(s.ghi[1].luc, 2, "khong doi chu thi dung yen");
        s.sua_ghi(1, "hai mới".into(), 9);
        s.sua_ghi(1, " \n".into(), 10);
        assert_eq!(s.ghi, [(9, "hai mới"), (3, "ba")].map(|(luc, c)| Ghi { luc, chu: c.into() }));
    }
}
