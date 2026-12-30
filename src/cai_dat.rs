//! Lựa chọn của người dùng, lưu ở `cai-dat.toml` cạnh file chạy.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::{PCWSTR, w};

use crate::mau::{self, Bang, HONG, Mau, NEN, Nen};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoCuc {
    #[default]
    #[serde(rename = "mot-thanh")]
    MotThanh,
    #[serde(rename = "ba-cum")]
    BaCum,
}

/// Viên thuốc lơ lửng dưới mép trên màn hình, hay treo liền vào mép như tai thỏ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dang {
    #[default]
    VienThuoc,
    Treo,
}

/// Viên thuốc làm gì trong một lúc nào đó.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cach {
    Hien,
    /// Thu thành vạch mảnh sát mép trên, đưa chuột lên thì mở ra.
    Vach,
    An,
}

/// Những phần người dùng chọn hiện hay ẩn được. Thứ tự này là thứ tự trong trang Cài đặt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phan {
    ThoiTiet,
    Nhac,
    Start,
    Tim,
    App,
    Khay,
    /// Nút kho: những thứ đã chép và ảnh đã chụp. Tắt thì thôi ghi lại.
    Kho,
    Cpu,
    Gpu,
    Mang,
    Wifi,
    Loa,
    AmLich,
    Gio,
    ThongBao,
    /// Nút ngôi nhà, về màn hình desktop.
    Desktop,
    /// Bản cũ ghi "ẩn viên thuốc khi rảnh" ở đây; giờ là `CaiDat::ranh`.
    Vien,
    Claude,
    Codex,
    Antigravity,
    DeepSeek,
    /// Nhớ thông số máy 30 ngày.
    LichSu,
}

/// Cùng thứ tự với `han_muc::TEN`.
pub const PHAN_AI: [Phan; 4] = [Phan::Claude, Phan::Codex, Phan::Antigravity, Phan::DeepSeek];

/// Các khối số trên thanh, chọn được nằm bên trái hay bên phải.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Khoi {
    Mang,
    Gpu,
    /// Hạn mức AI.
    Ai,
    Cpu,
}

/// Theo thứ tự bị bớt đi khi thanh chật.
pub const KHOI: [Khoi; 4] = [Khoi::Mang, Khoi::Gpu, Khoi::Ai, Khoi::Cpu];

pub const WIN: &str = "windows";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaiDat {
    pub bo_cuc: BoCuc,
    /// Mã trong `NEN`, hoặc "windows".
    pub nen: String,
    /// "#RRGGBB", hoặc "windows".
    pub nhan: String,
    /// Tên trong `thoi_tiet::NOI`; trống thì không hỏi thời tiết.
    pub noi: String,
    /// Giấu taskbar Windows và đặt thanh vào chỗ đó.
    pub che_taskbar: bool,
    /// Hiện thông báo ở viên thuốc và giấu bảng thông báo của Windows.
    pub thong_bao: bool,
    /// Phím PrtSc và Win+Shift+S mở thanh chụp của app thay cho Snipping Tool.
    pub phim_chup: bool,
    /// Ctrl+Shift+Esc mở trang quản lý máy của app thay cho Task Manager.
    pub phim_may: bool,
    /// Đo nhiệt độ CPU bằng tiến trình quyền admin. Chỉ bật khi Windows đã hỏi và người dùng đồng ý.
    pub nhiet: bool,
    /// App khác gọi Task Manager thì mở trang quản lý máy. Đúng sai theo registry, xem `quyen::dang_thay`.
    pub thay_win: bool,
    /// Tự chạy lúc đăng nhập. Đúng sai theo Task Scheduler, xem `quyen::la_tu_chay`.
    pub tu_chay: bool,
    /// Tìm file bằng cách đọc thẳng bảng file của ổ đĩa, cần quyền admin. Tắt thì đi từng thư mục.
    pub tim_admin: bool,
    /// Nút Start trên thanh mở menu của app thay cho Start của Windows.
    pub menu_start: bool,
    /// App ghim trong menu Start của app, riêng với taskbar. Trống là chưa lấy từ Start của Windows.
    pub ghim_start: Option<Vec<String>>,
    /// App ghim trên thanh. Trống là theo taskbar của Windows, tới khi người dùng tự ghim hay bỏ ghim.
    pub ghim_thanh: Option<Vec<String>>,
    pub dang: Dang,
    /// Viên thuốc lúc không có gì mới, lúc có cửa sổ phóng to ở dưới, và lúc có app chiếm cả màn hình.
    pub ranh: Cach,
    pub phong_to: Cach,
    pub toan_man: Cach,
    /// Những khối số nằm bên trái thanh; không có ở đây là bên phải.
    pub trai: Vec<Khoi>,
    /// Thứ tự các AI ở khối hạn mức: bật trước đứng trước, AI đang tắt nằm cuối. AI đầu hiện ở vòng tròn.
    pub ai: Vec<Phan>,
    /// Bản cũ ghi riêng AI ở vòng tròn; giờ là AI đầu của `ai`.
    #[serde(skip_serializing)]
    pub vong_ai: Option<Phan>,
    /// Icon khay đã kéo ra thanh, theo thứ tự từ trái sang, ghi bằng `khay::Icon::khoa`.
    pub khay_ngoai: Vec<String>,
    /// Tâm và cạnh dài của cửa sổ video nổi, theo điểm ảnh. Trống là chưa kéo lần nào.
    pub video_noi: Option<[i32; 3]>,
    /// Những phần đã tắt. Ghi phần tắt chứ không ghi phần bật, để bản sau có phần mới thì nó tự hiện.
    pub an: Vec<Phan>,
    /// Nhóm app trong menu Start. App trong nhóm vẫn nằm ở `ghim_start`, để bản cũ đọc file này vẫn đủ app ghim.
    pub nhom_start: Vec<NhomStart>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NhomStart {
    pub ten: String,
    pub app: Vec<String>,
}

impl Default for CaiDat {
    fn default() -> Self {
        CaiDat { bo_cuc: BoCuc::MotThanh, nen: "tim".into(), nhan: HONG.chuoi(), noi: String::new(), che_taskbar: true, thong_bao: true, phim_chup: true, phim_may: true, nhiet: false, thay_win: false, tu_chay: false, tim_admin: false, menu_start: false, ghim_start: None, ghim_thanh: None, dang: Dang::VienThuoc, ranh: Cach::Hien, phong_to: Cach::Vach, toan_man: Cach::An, trai: Vec::new(), ai: PHAN_AI.to_vec(), vong_ai: None, khay_ngoai: Vec::new(), video_noi: None, an: Vec::new(), nhom_start: Vec::new() }
    }
}

const FILE: &str = "cai-dat.toml";

fn duong() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(FILE)
}

impl CaiDat {
    /// File thiếu hoặc hỏng thì dùng mặc định, không ghi đè lên cho tới khi người dùng đổi gì đó.
    pub fn doc() -> CaiDat {
        Self::doc_tu(&duong())
    }

    /// Cài đặt của app có file chạy ở `exe`.
    #[allow(dead_code)] // chỉ trang quản lý máy dùng
    pub fn doc_canh(exe: &Path) -> CaiDat {
        Self::doc_tu(&exe.with_file_name(FILE))
    }

    fn doc_tu(file: &Path) -> CaiDat {
        let mut c: CaiDat = std::fs::read_to_string(file).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        if !c.hien(Phan::Vien) {
            c.ranh = Cach::An;
            c.an.retain(|p| *p != Phan::Vien);
        }
        if let Some(p) = c.vong_ai.take() {
            c.dua_ai(p, true);
        }
        c.don_ai();
        c
    }

    /// Ghi ra file tạm rồi đổi tên, để mất điện giữa chừng không hỏng file cũ.
    pub fn ghi(&self) -> std::io::Result<()> {
        let tam = duong().with_extension("tam");
        std::fs::write(&tam, toml::to_string(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tam, duong())
    }

    pub fn hien(&self, p: Phan) -> bool {
        !self.an.contains(&p)
    }

    /// Bật hay tắt một phần. AI vừa bật thì đứng sau những AI đang bật.
    pub fn bat_tat(&mut self, p: Phan) {
        if self.hien(p) { self.an.push(p) } else { self.an.retain(|x| *x != p) }
        if PHAN_AI.contains(&p) {
            self.dua_ai(p, false);
        }
    }

    /// Đưa một AI lên đầu hay xuống cuối danh sách.
    pub fn dua_ai(&mut self, p: Phan, dau: bool) {
        self.ai.retain(|x| *x != p);
        self.ai.insert(if dau { 0 } else { self.ai.len() }, p);
        self.don_ai();
    }

    /// AI đang tắt nằm cuối, để AI đầu luôn là cái hiện ở vòng tròn.
    /// AI mà file cài đặt chưa có (bản sau thêm) thì nối vào.
    fn don_ai(&mut self) {
        self.ai.extend(PHAN_AI.into_iter().filter(|p| !self.ai.contains(p)).collect::<Vec<_>>());
        let an = &self.an;
        self.ai.sort_by_key(|p| an.contains(p));
    }

    pub fn nen(&self) -> &'static Nen {
        let ma = if self.nen == WIN { if windows_sang() { "sang" } else { "toi" } } else { &self.nen };
        NEN.iter().find(|n| n.ma == ma).unwrap_or(&NEN[3])
    }

    pub fn bang(&self) -> Bang {
        let nhan = if self.nhan == WIN { nhan_windows() } else { Mau::tu_chuoi(&self.nhan).unwrap_or(HONG) };
        mau::bang(self.nen(), nhan)
    }
}

fn so_registry(khoa: PCWSTR, ten: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, khoa, ten, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)) }.is_ok().then_some(v)
}

fn windows_sang() -> bool {
    so_registry(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")) == Some(1)
}

/// Windows lưu màu theo thứ tự xanh dương, xanh lá, đỏ.
pub fn nhan_windows() -> Mau {
    so_registry(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor")).map_or(Mau(0x0078D4), |v| Mau((v & 0xFF) << 16 | v & 0xFF00 | v >> 16 & 0xFF))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_theo_thu_tu_bat() {
        use Phan::*;
        let mut c = CaiDat::default();
        c.bat_tat(Codex);
        assert_eq!(c.ai, [Claude, Antigravity, DeepSeek, Codex], "tat Codex thi Agy len thu hai");
        c.bat_tat(Codex);
        assert_eq!((c.ai.clone(), c.hien(Codex)), (vec![Claude, Antigravity, DeepSeek, Codex], true), "bat lai thi dung cuoi");
        c.bat_tat(Claude);
        c.bat_tat(Antigravity);
        c.bat_tat(Claude);
        assert_eq!(c.ai, [DeepSeek, Codex, Claude, Antigravity], "vua bat dung sau cai dang bat, truoc cai dang tat");
        c.bat_tat(Gio);
        assert_eq!((c.ai.len(), c.an), (4, vec![Antigravity, Gio]));
    }

    #[test]
    fn doc_ghi_va_gia_tri_la() {
        let c = CaiDat { bo_cuc: BoCuc::BaCum, nen: "sang".into(), nhan: WIN.into(), noi: "Huế".into(), menu_start: true, ghim_start: Some(vec!["shell:AppsFolder\\a".into()]), ghim_thanh: Some(vec![r"C:\a.lnk".into()]), dang: Dang::Treo, ranh: Cach::Vach, phong_to: Cach::An, toan_man: Cach::Hien, che_taskbar: false, thong_bao: false, phim_chup: false, phim_may: false, nhiet: true, thay_win: true, tu_chay: true, tim_admin: true, trai: vec![Khoi::Cpu, Khoi::Ai], ai: vec![Phan::Antigravity, Phan::Codex, Phan::DeepSeek, Phan::Claude], vong_ai: None, khay_ngoai: vec!["zalo.exe|1".into()], video_noi: Some([-300, 900, 420]), an: vec![Phan::ThoiTiet, Phan::AmLich], nhom_start: vec![NhomStart { ten: "Văn phòng".into(), app: vec!["a".into(), "b".into()] }] };
        assert_eq!(toml::from_str::<CaiDat>(&toml::to_string(&c).unwrap()).unwrap(), c);
        assert_eq!(toml::from_str::<CaiDat>("bo_cuc = 'ba-cum'").unwrap(), CaiDat { bo_cuc: BoCuc::BaCum, ..Default::default() });
        let f = std::env::temp_dir().join("thanh-rieng-cai-dat-cu.toml");
        std::fs::write(&f, "an = ['vien', 'gio']").unwrap();
        let cu = CaiDat::doc_tu(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!((cu.ranh, cu.an), (Cach::An, vec![Phan::Gio]), "ban cu tat vien thuoc thi van tat");
        std::fs::write(&f, "vong_ai = 'antigravity'\nan = ['claude']").unwrap();
        let cu = CaiDat::doc_tu(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(cu.ai, [Phan::Antigravity, Phan::Codex, Phan::DeepSeek, Phan::Claude], "ban cu chon AI nao cho vong tron thi van the");
        assert!(!toml::to_string(&cu).unwrap().contains("vong_ai"));
        let la = CaiDat { nen: "khong co".into(), nhan: "do".into(), ..Default::default() };
        assert_eq!((la.nen().ma, la.bang().dam), ("tim", HONG));
    }
}
