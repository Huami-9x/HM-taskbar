//! Lịch sử máy 30 ngày: mỗi phút một dòng 32 byte. Gom trong RAM, sáu giờ mới ghi xuống ổ đĩa một lần (chừng 11 KB),
//! thêm lúc thoát app, lúc tắt máy và lúc người dùng mở trang xem.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::may;
use crate::tien_trinh::Do;

pub const FILE: &str = "lich-su.bin";
/// Trang quản lý máy nhờ app chính ghi nốt phần còn trong RAM.
pub const TIN_GHI: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 18;
/// Có nhớ lịch sử không, và nhiệt độ CPU mới nhất (0 là không đo).
pub static BAT: AtomicBool = AtomicBool::new(false);
pub static NHIET: AtomicU32 = AtomicU32::new(0);

const DAI: usize = 32;
const TEN: usize = 23;
const TRONG: u8 = 255;
const NGAY: u32 = 24 * 60;
static CHO: Mutex<Vec<Dong>> = Mutex::new(Vec::new());

/// Trung bình của một phút.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dong {
    /// Tính từ 1/1/1970, giờ quốc tế.
    pub phut: u32,
    /// CPU, RAM, GPU phần trăm, nhiệt độ CPU; `TRONG` là không có số.
    pub so: [u8; 4],
    /// App ngốn CPU nhất trong phút đó và nó dùng bao nhiêu; máy rảnh thì trống.
    pub cua: u8,
    pub app: String,
}

impl Dong {
    fn byte(&self) -> [u8; DAI] {
        let mut o = [0; DAI];
        o[..4].copy_from_slice(&self.phut.to_le_bytes());
        o[4..8].copy_from_slice(&self.so);
        o[8] = self.cua;
        let ten = &self.app.as_bytes()[..self.app.floor_char_boundary(TEN)];
        o[9..9 + ten.len()].copy_from_slice(ten);
        o
    }

    fn tu(o: &[u8]) -> Dong {
        let ten = o[9..DAI].split(|b| *b == 0).next().unwrap_or_default();
        Dong { phut: u32::from_le_bytes([o[0], o[1], o[2], o[3]]), so: [o[4], o[5], o[6], o[7]], cua: o[8], app: String::from_utf8_lossy(ten).into_owned() }
    }
}

pub fn phut_nay() -> u32 {
    (SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) / 60) as u32
}

/// Mỗi phút ghi nhớ một dòng.
pub fn chay() {
    std::thread::spawn(|| {
        let _ = tia(&duong(), phut_nay());
        let mut d = Do::default();
        let mut luc = Instant::now();
        d.doc(&Default::default());
        loop {
            let giay = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() % 60);
            std::thread::sleep(Duration::from_secs(60 - giay));
            if !BAT.load(Relaxed) {
                continue;
            }
            let ds = d.doc(&Default::default());
            // Máy vừa ngủ dậy hay vừa bật lại công tắc: khoảng vừa rồi không phải một phút.
            if luc.elapsed() > Duration::from_secs(90) {
                luc = Instant::now();
                continue;
            }
            luc = Instant::now();
            let ls = may::LICH_SU.lock().unwrap().clone();
            if ls.is_empty() {
                continue;
            }
            let tb = |f: &dyn Fn(&may::So) -> Option<u32>| {
                let co: Vec<u32> = ls.iter().filter_map(f).collect();
                if co.is_empty() { TRONG } else { (co.iter().sum::<u32>() / co.len() as u32).min(100) as u8 }
            };
            // Lấy rồi xoá: ngừng đo thì phút sau để trống, không chép mãi số cũ.
            let nhiet = NHIET.swap(0, Relaxed);
            let nhat = ds.iter().max_by(|a, b| a.so.cpu.total_cmp(&b.so.cpu)).filter(|n| n.so.cpu >= 3.0);
            let dong = Dong {
                phut: phut_nay().saturating_sub(1),
                so: [tb(&|s| Some(s.cpu)), tb(&|s| Some(s.ram)), tb(&|s| s.gpu.map(|g| g.dung)), if nhiet == 0 { TRONG } else { nhiet.min(120) as u8 }],
                cua: nhat.map_or(0, |n| n.so.cpu.round() as u8),
                app: nhat.map_or(String::new(), |n| n.ten.clone()),
            };
            let mut cho = CHO.lock().unwrap();
            cho.push(dong);
            let day = cho.len() >= 360;
            drop(cho);
            if day {
                ghi_ra();
            }
        }
    });
}

fn duong() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(FILE)
}

/// Ghi phần còn trong RAM. Không ghi được (ổ đầy) thì giữ lại cho lần sau, nhiều nhất 30 ngày.
pub fn ghi_ra() {
    let mut cho = CHO.lock().unwrap();
    if !cho.is_empty() && noi_vao(&duong(), &cho).is_ok() {
        cho.clear();
    }
    let thua = cho.len().saturating_sub(30 * NGAY as usize);
    cho.drain(..thua);
}

fn noi_vao(file: &Path, ds: &[Dong]) -> std::io::Result<()> {
    let mut f = OpenOptions::new().create(true).truncate(false).write(true).open(file)?;
    // Mất điện giữa chừng để lại nửa dòng thì bỏ nửa đó, không thì mọi dòng sau lệch hết.
    let dai = f.metadata()?.len() / DAI as u64 * DAI as u64;
    f.set_len(dai)?;
    f.seek(SeekFrom::Start(dai))?;
    f.write_all(&ds.iter().flat_map(Dong::byte).collect::<Vec<_>>())
}

/// Bỏ phần quá 30 ngày. Để dành tới 35 ngày mới làm một lần cho đỡ ghi.
fn tia(file: &Path, nay: u32) -> std::io::Result<()> {
    let mut dau = [0; 4];
    File::open(file)?.read_exact(&mut dau)?;
    if u32::from_le_bytes(dau) + 35 * NGAY < nay {
        let tam = file.with_extension("tam");
        std::fs::write(&tam, doc(file, nay - 30 * NGAY).iter().flat_map(Dong::byte).collect::<Vec<_>>())?;
        std::fs::rename(tam, file)?;
    }
    Ok(())
}

/// Các phút từ `tu` tới giờ.
pub fn doc(file: &Path, tu: u32) -> Vec<Dong> {
    std::fs::read(file).unwrap_or_default().chunks_exact(DAI).map(Dong::tu).filter(|d| d.phut >= tu).collect()
}

pub type Cot = [Option<f32>; 4];

/// Chia khoảng [tu, tu + cot * buoc) thành các cột, mỗi cột là trung bình của những phút có số.
pub fn gom(ds: &[Dong], tu: u32, buoc: u32, cot: usize) -> Vec<Cot> {
    let mut tong = vec![[(0u32, 0u32); 4]; cot];
    for d in ds {
        if let Some(t) = d.phut.checked_sub(tu).and_then(|p| tong.get_mut((p / buoc) as usize)) {
            for (t, s) in t.iter_mut().zip(d.so).filter(|x| x.1 != TRONG) {
                *t = (t.0 + s as u32, t.1 + 1);
            }
        }
    }
    tong.into_iter().map(|c| c.map(|(t, n)| (n > 0).then(|| t as f32 / n as f32))).collect()
}

/// Trung bình và cao nhất của từng số trong cả khoảng.
pub fn tong_ket(ds: &[Dong]) -> [Option<(u32, u32)>; 4] {
    std::array::from_fn(|i| {
        let co = || ds.iter().map(|d| d.so[i]).filter(|s| *s != TRONG).map(u32::from);
        let n = co().count() as u32;
        (n > 0).then(|| ((co().sum::<u32>() + n / 2) / n, co().max().unwrap_or(0)))
    })
}

/// App ngốn CPU nhiều nhất: tên, số phút đứng đầu, trung bình lúc đó. Ngốn tổng cộng nhiều hơn thì xếp trước.
pub fn ngon(ds: &[Dong]) -> Vec<(String, u32, f32)> {
    let mut m = std::collections::HashMap::<&str, (u32, u32)>::new();
    for d in ds.iter().filter(|d| !d.app.is_empty()) {
        let e = m.entry(&d.app).or_default();
        *e = (e.0 + 1, e.1 + d.cua as u32);
    }
    let mut v: Vec<_> = m.into_iter().map(|(t, (n, c))| (t.to_string(), n, c as f32 / n as f32)).collect();
    v.sort_by(|a, b| (b.1 as f32 * b.2).total_cmp(&(a.1 as f32 * a.2)).then_with(|| a.0.cmp(&b.0)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(phut: u32, cpu: u8, app: &str, cua: u8) -> Dong {
        Dong { phut, so: [cpu, 50, TRONG, TRONG], cua, app: app.into() }
    }

    #[test]
    fn ghi_doc_va_tia() {
        let f = std::env::temp_dir().join("thanh-rieng-thu-lich-su.bin");
        let _ = std::fs::remove_file(&f);
        let nay = 100 * NGAY;
        assert!(tia(&f, nay).is_err() && doc(&f, 0).is_empty());
        let dai = d(nay - 36 * NGAY, 10, "Trình duyệt có tên rất dài", 9);
        noi_vao(&f, std::slice::from_ref(&dai)).unwrap();
        // Nửa dòng do mất điện.
        OpenOptions::new().append(true).open(&f).unwrap().write_all(&[1, 2, 3]).unwrap();
        noi_vao(&f, &[d(nay - 5, 20, "Chrome", 12), d(nay - 4, 30, "", 0)]).unwrap();
        let ds = doc(&f, 0);
        assert_eq!((ds.len(), &ds[1], ds[0].so), (3, &d(nay - 5, 20, "Chrome", 12), dai.so));
        assert!(dai.app.starts_with(&ds[0].app) && ds[0].app.len() > 18, "{}", ds[0].app);
        assert_eq!(doc(&f, nay - 4).len(), 1);
        tia(&f, nay).unwrap();
        assert_eq!(doc(&f, 0), ds[1..]);
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn gom_va_xep_hang() {
        let ds = [d(100, 10, "A", 5), d(101, 20, "A", 5), d(110, 90, "B", 80), d(300, 1, "", 0)];
        let c = gom(&ds, 100, 10, 3);
        assert_eq!(c.iter().map(|c| c[0]).collect::<Vec<_>>(), [Some(15.0), Some(90.0), None]);
        assert_eq!(c[0], [Some(15.0), Some(50.0), None, None]);
        assert_eq!(tong_ket(&ds), [Some((30, 90)), Some((50, 50)), None, None]);
        assert_eq!(ngon(&ds), [("B".into(), 1, 80.0), ("A".into(), 2, 5.0)]);
        assert_eq!((gom(&[], 0, 5, 2), ngon(&[]).len()), (vec![[None; 4]; 2], 0));
    }
}
