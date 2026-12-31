//! Cài đặt, bốn trang: giao diện, thành phần hiện trên thanh, viên thuốc, và những phần thay cho Windows.

use crate::cai_dat::{BoCuc, Cach, CaiDat, Dang, Khoi, Phan, WIN, nhan_windows};
use crate::mau::{HONG, Mau, NEN, WINDOWS, chu_tren};
use crate::ve::{Can, Khung, Net, O, o};

pub const RONG: f32 = 724.0;
pub const CAO: f32 = 812.0;
/// Phần trên cùng nắm kéo được cửa sổ.
pub const DAU: f32 = 80.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chon {
    Dong,
    /// Sang trang khác của Cài đặt.
    Trang(usize),
    BoCuc(BoCuc),
    /// 0 là theo Windows, sau đó theo thứ tự `NEN`.
    Nen(usize),
    /// 0 là theo Windows, 1 là hồng, sau đó theo thứ tự `WINDOWS`.
    Nhan(usize),
    Noi,
    Chup,
    Che,
    Bao,
    Nhiet,
    PhimMay,
    ThayWin,
    TuChay,
    MenuStart,
    Dang(Dang),
    Ranh(Cach),
    PhongTo(Cach),
    ToanMan(Cach),
    /// Hiện hay ẩn một phần.
    Phan(Phan),
    /// Đổi một khối số sang bên kia của thanh.
    Ben(Khoi),
    /// AI hiện ở vòng tròn trên thanh.
    VongAi(Phan),
    TimAdmin,
}

impl Chon {
    pub fn ap(self, c: &mut CaiDat) {
        match self {
            Chon::BoCuc(b) => c.bo_cuc = b,
            Chon::Nen(i) => c.nen = if i == 0 { WIN } else { NEN[i - 1].ma }.into(),
            Chon::Nhan(i) => c.nhan = mau_nhan(i).map_or(WIN.into(), Mau::chuoi),
            Chon::Che => c.che_taskbar = !c.che_taskbar,
            Chon::Chup => c.phim_chup = !c.phim_chup,
            Chon::Bao => c.thong_bao = !c.thong_bao,
            Chon::Nhiet => c.nhiet = !c.nhiet,
            Chon::PhimMay => c.phim_may = !c.phim_may,
            Chon::ThayWin => c.thay_win = !c.thay_win,
            Chon::TuChay => c.tu_chay = !c.tu_chay,
            Chon::MenuStart => c.menu_start = !c.menu_start,
            Chon::Dang(d) => c.dang = d,
            Chon::Ranh(x) => c.ranh = x,
            Chon::PhongTo(x) => c.phong_to = x,
            Chon::ToanMan(x) => c.toan_man = x,
            Chon::Phan(p) => c.bat_tat(p),
            Chon::Ben(n) if c.trai.contains(&n) => c.trai.retain(|x| *x != n),
            Chon::Ben(n) => c.trai.push(n),
            // Chọn AI đang tắt thì bật nó lên luôn.
            Chon::VongAi(p) => {
                c.an.retain(|x| *x != p);
                c.dua_ai(p, true);
            }
            Chon::TimAdmin => c.tim_admin = !c.tim_admin,
            Chon::Dong | Chon::Noi | Chon::Trang(_) => {}
        }
    }

    fn dang(self, c: &CaiDat) -> bool {
        let mut thu = c.clone();
        self.ap(&mut thu);
        thu == *c
    }
}

fn mau_nhan(i: usize) -> Option<Mau> {
    match i {
        0 => None,
        1 => Some(HONG),
        _ => Some(Mau(WINDOWS[i - 2])),
    }
}

type K<'a> = Khung<'a, Chon>;

const PHAN: [(Phan, &str); 16] = [
    (Phan::ThoiTiet, "Thời tiết"),
    (Phan::Nhac, "Nhạc đang phát"),
    (Phan::Start, "Nút Start"),
    (Phan::Tim, "Tìm kiếm"),
    (Phan::App, "App ghim và đang mở"),
    (Phan::Khay, "Khay biểu tượng"),
    (Phan::Kho, "Clipboard và ảnh chụp"),
    (Phan::Cpu, "CPU và RAM"),
    (Phan::Gpu, "GPU và VRAM"),
    (Phan::Mang, "Tốc độ mạng"),
    (Phan::Wifi, "Kết nối mạng"),
    (Phan::Loa, "Âm lượng"),
    (Phan::AmLich, "Âm lịch"),
    (Phan::Gio, "Giờ và ngày"),
    (Phan::ThongBao, "Thông báo"),
    (Phan::Desktop, "Về màn hình desktop"),
];

pub fn ve(k: &mut K, c: &CaiDat, trang: usize, loi: Option<&str>) {
    let (goc, bo) = if c.bo_cuc == BoCuc::MotThanh { (14.0, 8.0) } else { (24.0, 22.0) };
    let m = k.m;
    k.v.dac(o(0.0, 0.0, RONG, CAO), goc, m.nen);
    k.v.vien(o(0.0, 0.0, RONG, CAO), goc, 1.0, m.vien);
    let mut x = 17.0;
    for (i, ten) in ["Giao diện", "Thành phần", "Viên thuốc", "Windows"].into_iter().enumerate() {
        let (n, net) = (Chon::Trang(i), if i == trang { Net::Dam } else { Net::Thuong });
        let r = o(x, 28.0, k.v.rong(ten, 18.0, Net::Dam) + 32.0, 44.0);
        k.bam(n, r, bo);
        k.v.chu(ten, r, 18.0, net, Can::Giua, if i == trang { m.chu } else { m.phu });
        if i == trang {
            k.v.dac(o(x + 16.0, 69.0, r.right - r.left - 32.0, 3.0), 1.5, m.nhan);
        }
        vong_phim(k, n, r, bo);
        x = r.right + 8.0;
    }
    let x = o(646.0, 28.0, 44.0, 44.0);
    k.bam(Chon::Dong, x, bo);
    k.v.hinh('\u{E8BB}', x, 14.0, m.chu);
    vong_phim(k, Chon::Dong, x, bo);

    match trang {
        0 => giao_dien(k, c, bo),
        1 => thanh_phan(k, c, bo),
        2 => vien_thuoc(k, c, bo),
        _ => windows(k, c, bo),
    }
    let ghi = match trang {
        0 => Some("Chữ và nét mảnh tự chỉnh đậm nhạt một chút cho dễ đọc."),
        1 => Some("Claude và Codex tự cập nhật. Antigravity và DeepSeek cập nhật khi mở app hoặc khi bạn bấm."),
        _ => None,
    };
    if let Some(t) = loi.or(ghi) {
        k.v.chu(t, o(33.0, 766.0, 658.0, 20.0), 14.0, if loi.is_some() { Net::Dam } else { Net::Thuong }, Can::Trai, if loi.is_some() { m.nhan } else { m.phu });
    }
    k.v.chu(concat!("v", env!("CARGO_PKG_VERSION")), o(33.0, 786.0, 658.0, 18.0), 12.0, Net::Thuong, Can::Phai, m.phu);
}

fn giao_dien(k: &mut K, c: &CaiDat, bo: f32) {
    let m = k.m;
    muc(k, "Bố cục", 95.0);
    for (i, (b, ten)) in [(BoCuc::MotThanh, "Một thanh liền"), (BoCuc::BaCum, "Ba cụm nổi")].into_iter().enumerate() {
        let r = o(33.0 + i as f32 * 337.0, 117.0, 321.0, 156.0);
        let n = Chon::BoCuc(b);
        k.bam(n, r, 14.0);
        k.v.dac(o(r.left + 6.0, r.top + 6.0, 309.0, 106.0), 9.0, m.vien);
        let thanh: &[(f32, f32, f32)] = if b == BoCuc::MotThanh { &[(12.0, 297.0, 5.0)] } else { &[(14.0, 86.0, 10.0), (124.0, 74.0, 10.0), (207.0, 100.0, 10.0)] };
        for &(x, rong, bk) in thanh {
            k.v.dac(o(r.left + x, r.top + 84.0, rong, 20.0), bk, m.nen);
            k.v.dac(o(r.left + x + rong / 2.0 - 18.0, r.top + 92.0, 36.0, 4.0), 2.0, m.nhan);
        }
        k.v.vien(r, 14.0, 1.0, m.vien);
        k.v.chu(ten, o(r.left + 17.0, r.top + 112.0, 240.0, 44.0), 14.0, Net::Dam, Can::Trai, m.chu);
        dau_chon(k, c, n, r, 14.0, o(r.right - 46.0, r.top + 112.0, 44.0, 44.0));
    }

    muc(k, "Màu nền", 307.0);
    for i in 0..=NEN.len() {
        let (ten, hai) = match i {
            0 => ("Theo Windows", (NEN[0].nen, NEN[1].nen)),
            _ => (NEN[i - 1].ten, (NEN[i - 1].nen, NEN[i - 1].vien)),
        };
        o_chon(k, c, Chon::Nen(i), 33.0 + (i % 3) as f32 * 223.5, 329.0 + (i / 3) as f32 * 56.0, bo, ten, hai);
    }

    muc(k, "Màu nhấn", 463.0);
    let w = nhan_windows();
    o_chon(k, c, Chon::Nhan(0), 33.0, 485.0, bo, "Theo Windows", (w, w));
    o_chon(k, c, Chon::Nhan(1), 256.5, 485.0, bo, "Hồng", (HONG, HONG));
    for (i, mau) in WINDOWS.into_iter().map(Mau).enumerate() {
        let r = o(33.0 + (i % 12) as f32 * 55.8, 543.0 + (i / 12) as f32 * 56.0, 44.0, 44.0);
        let n = Chon::Nhan(i + 2);
        k.nut.push((r, n));
        k.v.dac(r, 8.0, mau);
        if k.re == Some(n) {
            k.v.vien(r, 8.0, 2.0, m.chu);
        }
        if n.dang(c) {
            vong_chon(k, n, r, 8.0);
            k.v.hinh('\u{E73E}', r, 16.0, chu_tren(mau));
        }
        vong_phim(k, n, r, 8.0);
    }
}

fn thanh_phan(k: &mut K, c: &CaiDat, bo: f32) {
    muc(k, "Hiện trên thanh", 95.0);
    let mut hang = |ds: &[(Phan, &str)], dau: f32| {
        for (i, (p, ten)) in ds.iter().enumerate() {
            let (x, y) = (33.0 + (i % 2) as f32 * 337.0, dau + (i / 2) as f32 * 52.0);
            let n = match p {
                Phan::Cpu => Khoi::Cpu,
                Phan::Gpu => Khoi::Gpu,
                Phan::Mang => Khoi::Mang,
                _ => {
                    cong_tac(k, Chon::Phan(*p), (x, y), bo, ten, c.hien(*p));
                    continue;
                }
            };
            gat(k, Chon::Phan(*p), o(x, y, 217.0, 44.0), bo, ten, c.hien(*p));
            nut_ben(k, c, n, x + 225.0, y, bo);
        }
    };
    hang(&PHAN, 117.0);
    hang(&[(Phan::Claude, "Claude Code"), (Phan::Codex, "Codex"), (Phan::Antigravity, "Antigravity"), (Phan::DeepSeek, "DeepSeek (số dư)")], 585.0);
    muc(k, "Hạn mức AI còn lại", 559.0);
    nut_ben(k, c, Khoi::Ai, 595.0, 537.0, bo);
    k.v.chu("Hiện ở vòng tròn", o(33.0, 689.0, 150.0, 44.0), 14.0, Net::Thuong, Can::Trai, k.m.chu);
    for (i, (p, ten)) in [(Phan::Claude, "Claude Code"), (Phan::Codex, "Codex"), (Phan::Antigravity, "Antigravity")].into_iter().enumerate() {
        let (n, r) = (Chon::VongAi(p), o(187.0 + i as f32 * 172.0, 689.0, 160.0, 44.0));
        k.bam(n, r, bo);
        k.v.vien(r, bo, 1.0, k.m.vien);
        k.v.chu(ten, o(r.left + 16.0, r.top, 102.0, 44.0), 14.0, Net::Thuong, Can::Trai, k.m.chu);
        dau_chon(k, c, n, r, bo, o(r.right - 42.0, r.top, 40.0, 44.0));
    }
    k.v.chu("AI bật trước đứng trước. Bấm ô AI trên thanh để cập nhật, không tốn token; rê chuột để xem kỹ.", o(33.0, 744.0, 658.0, 20.0), 14.0, Net::Thuong, Can::Trai, k.m.phu);
}

fn vien_thuoc(k: &mut K, c: &CaiDat, bo: f32) {
    let m = k.m;
    let ghi = |k: &K, y: f32, ds: &[&str]| {
        for (i, t) in ds.iter().enumerate() {
            k.v.chu(t, o(33.0, y + i as f32 * 22.0, 658.0, 20.0), 14.0, Net::Thuong, Can::Trai, m.phu);
        }
    };
    if c.bo_cuc == BoCuc::BaCum {
        return ghi(k, 100.0, &["Bố cục Ba cụm nổi chỉ hiện viên thuốc ở góc dưới bên phải, khi có thông báo.", "Muốn viên thuốc ở mép trên màn hình thì chọn bố cục Một thanh liền."]);
    }
    muc(k, "Kiểu dáng", 95.0);
    for (i, (d, ten)) in [(Dang::VienThuoc, "Viên thuốc"), (Dang::Treo, "Treo ở mép trên")].into_iter().enumerate() {
        let r = o(33.0 + i as f32 * 337.0, 117.0, 321.0, 156.0);
        let n = Chon::Dang(d);
        k.bam(n, r, 14.0);
        k.v.dac(o(r.left + 6.0, r.top + 6.0, 309.0, 106.0), 9.0, m.vien);
        let (x, y) = (r.left + 160.5, r.top + 6.0);
        if d == Dang::Treo {
            k.v.khoi_treo(o(x - 55.0, y, 110.0, 30.0), 10.0, 14.0, m.nen, m.nen);
        } else {
            k.v.dac(o(x - 55.0, y + 8.0, 110.0, 30.0), 15.0, m.nen);
        }
        k.v.chu("08:34", o(x - 55.0, if d == Dang::Treo { y } else { y + 8.0 }, 110.0, 30.0), 13.0, Net::Dam, Can::Giua, m.chu);
        k.v.vien(r, 14.0, 1.0, m.vien);
        k.v.chu(ten, o(r.left + 17.0, r.top + 112.0, 240.0, 44.0), 14.0, Net::Dam, Can::Trai, m.chu);
        dau_chon(k, c, n, r, 14.0, o(r.right - 46.0, r.top + 112.0, 44.0, 44.0));
    }
    const HIEN: &str = "Vẫn hiện";
    const VACH: &str = "Thu thành vạch mảnh";
    let mut hang = |ten: &str, y: f32, ds: &[(Chon, &str)]| {
        muc(k, ten, y);
        for (i, (n, ten)) in ds.iter().enumerate() {
            let r = o(33.0 + i as f32 * 223.5, y + 22.0, 211.0, 44.0);
            k.bam(*n, r, bo);
            k.v.vien(r, bo, 1.0, m.vien);
            k.v.chu(ten, o(r.left + 16.0, r.top, 160.0, 44.0), 14.0, Net::Thuong, Can::Trai, m.chu);
            dau_chon(k, c, *n, r, bo, o(r.right - 42.0, r.top, 40.0, 44.0));
        }
    };
    hang("Lúc bình thường", 307.0, &[(Chon::Ranh(Cach::Hien), "Hiện giờ và ngày"), (Chon::Ranh(Cach::Vach), VACH), (Chon::Ranh(Cach::An), "Ẩn")]);
    hang("Khi có cửa sổ phóng to", 407.0, &[(Chon::PhongTo(Cach::Hien), HIEN), (Chon::PhongTo(Cach::Vach), VACH), (Chon::PhongTo(Cach::An), "Ẩn")]);
    hang("Khi xem phim, chơi game toàn màn hình", 507.0, &[(Chon::ToanMan(Cach::Hien), HIEN), (Chon::ToanMan(Cach::An), "Ẩn")]);
    ghi(k, 604.0, &["Vạch mảnh nằm sát mép trên, đưa chuột lên đó là viên thuốc mở ra.", "Khi đã thu hay ẩn, viên thuốc vẫn hiện nếu có thông báo, đổi âm lượng hay đang quay video.", "Nếu chọn Ẩn khi toàn màn hình, thông báo cũng chờ tới lúc bạn thoát ra."]);
}

fn windows(k: &mut K, c: &CaiDat, bo: f32) {
    let m = k.m;
    muc(k, "Nơi xem thời tiết", 95.0);
    let r = o(33.0, 117.0, 321.0, 44.0);
    k.bam(Chon::Noi, r, bo);
    k.v.vien(r, bo, 1.0, m.vien);
    k.v.chu(if c.noi.is_empty() { "Chưa chọn" } else { &c.noi }, o(r.left + 16.0, r.top, 250.0, 44.0), 14.0, Net::Thuong, Can::Trai, m.chu);
    k.v.hinh('\u{E70D}', o(r.right - 46.0, r.top, 44.0, 44.0), 12.0, m.chu);
    vong_phim(k, Chon::Noi, r, bo);
    cong_tac(k, Chon::Chup, (33.0, 169.0), bo, "Chụp bằng PrtSc, Win+Shift+S", c.phim_chup);

    k.v.chu("Thay cho Windows", o(370.0, 83.0, 321.0, 24.0), 16.0, Net::Dam, Can::Trai, m.chu);
    cong_tac(k, Chon::Che, (370.0, 117.0), bo, "Ẩn taskbar của Windows", c.che_taskbar);
    cong_tac(k, Chon::Bao, (370.0, 169.0), bo, "Hiện thông báo trên viên thuốc", c.thong_bao);

    muc(k, "Quản lý máy và khởi động", 239.0);
    cong_tac(k, Chon::Nhiet, (33.0, 261.0), bo, "Đo nhiệt độ CPU (cần admin)", c.nhiet);
    cong_tac(k, Chon::PhimMay, (370.0, 261.0), bo, "Ctrl+Shift+Esc mở Quản lý máy", c.phim_may);
    cong_tac(k, Chon::ThayWin, (33.0, 313.0), bo, "Thay Task Manager (cần admin)", c.thay_win);
    cong_tac(k, Chon::TuChay, (370.0, 313.0), bo, "Khởi động cùng Windows", c.tu_chay);
    cong_tac(k, Chon::Phan(Phan::LichSu), (33.0, 365.0), bo, "Lưu lịch sử máy 30 ngày", c.hien(Phan::LichSu));
    cong_tac(k, Chon::MenuStart, (370.0, 365.0), bo, "Dùng menu Start của app", c.menu_start);
    cong_tac(k, Chon::TimAdmin, (33.0, 417.0), bo, "Tìm file nhanh hơn (cần admin)", c.tim_admin);
    k.v.chu("Đọc thẳng danh sách file của ổ đĩa, giống Everything. Tắt thì vẫn tìm được, chỉ lâu hơn ở lần đầu.", o(33.0, 473.0, 658.0, 20.0), 14.0, Net::Thuong, Can::Trai, m.phu);
}

/// Khối số đang ở bên nào của thanh, bấm thì sang bên kia.
fn nut_ben(k: &mut K, c: &CaiDat, n: Khoi, x: f32, y: f32, bo: f32) {
    k.nut_chu(Chon::Ben(n), o(x, y, 96.0, 44.0), bo, if c.trai.contains(&n) { "Bên trái" } else { "Bên phải" }, false);
}

fn cong_tac(k: &mut K, n: Chon, (x, y): (f32, f32), bo: f32, ten: &str, bat: bool) {
    gat(k, n, o(x, y, 321.0, 44.0), bo, ten, bat);
}

/// Phân biệt bằng vị trí nút tròn chứ không chỉ bằng màu.
fn gat(k: &mut K, n: Chon, r: O, bo: f32, ten: &str, bat: bool) {
    let m = k.m;
    k.bam(n, r, bo);
    k.v.vien(r, bo, 1.0, m.vien);
    k.v.chu(ten, o(r.left + 16.0, r.top, 250.0, 44.0), 14.0, Net::Thuong, Can::Trai, m.chu);
    let nut = o(r.right - 58.0, r.top + 12.0, 42.0, 20.0);
    k.v.gat(nut, bat, &m);
    vong_phim(k, n, r, bo);
}

fn muc(k: &K, ten: &str, giua: f32) {
    k.v.chu(ten, o(33.0, giua - 12.0, 400.0, 24.0), 16.0, Net::Dam, Can::Trai, k.m.chu);
}

#[allow(clippy::too_many_arguments)]
fn o_chon(k: &mut K, c: &CaiDat, n: Chon, x: f32, y: f32, bo: f32, ten: &str, hai: (Mau, Mau)) {
    let r = o(x, y, 211.0, 44.0);
    k.bam(n, r, bo);
    k.v.vien(r, bo, 1.0, k.m.vien);
    let tam = (x + 26.0, y + 22.0);
    k.v.tron(tam, 10.0, hai.0, hai.1);
    k.v.cung(tam, 10.5, 1.0, 1.0, k.m.vien);
    k.v.chu(ten, o(x + 47.0, y, 120.0, 44.0), 14.0, Net::Thuong, Can::Trai, k.m.chu);
    dau_chon(k, c, n, r, bo, o(r.right - 46.0, y, 44.0, 44.0));
}

fn dau_chon(k: &K, c: &CaiDat, n: Chon, r: O, bo: f32, dau: O) {
    if n.dang(c) {
        vong_chon(k, n, r, bo);
        k.v.hinh('\u{E73E}', dau, 16.0, k.m.chu);
    }
    vong_phim(k, n, r, bo);
}

fn ngoai(r: O) -> O {
    O { left: r.left - 4.0, top: r.top - 4.0, right: r.right + 4.0, bottom: r.bottom + 4.0 }
}

fn vong_chon(k: &K, n: Chon, r: O, bo: f32) {
    if k.phim != Some(n) {
        k.v.vien(ngoai(r), bo + 4.0, 2.0, k.m.nhan);
    }
}

fn vong_phim(k: &K, n: Chon, r: O, bo: f32) {
    if k.phim == Some(n) {
        k.v.vien(ngoai(r), bo + 4.0, 2.0, k.m.chu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ve::{Huong, Ve, di};

    #[test]
    fn moi_lua_chon_deu_ap_dung_duoc_va_nam_trong_trang() {
        let v = Ve::mo().unwrap();
        let mut c = CaiDat::default();
        for (trang, so) in [2 + 6 + 2 + 48, 20 + 4 + 3, 2 + 3 + 3 + 2, 11].into_iter().enumerate() {
            if trang == 2 {
                c.bo_cuc = BoCuc::MotThanh;
            }
            let mut k = Khung::moi(&v, c.bang(), None, None);
            ve(&mut k, &c, trang, None);
            let nut = k.nut;
            assert_eq!(nut.len(), 5 + so);
            for (i, (r, n)) in nut.iter().enumerate() {
                assert!(r.left >= 16.0 && r.right <= RONG - 24.0 && r.bottom <= CAO - 24.0, "{n:?}");
                assert!(r.right - r.left >= 44.0 && r.bottom - r.top >= 44.0, "{n:?}");
                assert!(nut[i + 1..].iter().all(|(q, _)| r.right <= q.left || q.right <= r.left || r.bottom <= q.top || q.bottom <= r.top), "{n:?} de len nut khac");
                let cu = c.clone();
                n.ap(&mut c);
                assert!(if [Chon::Chup, Chon::Che, Chon::Bao, Chon::Nhiet, Chon::PhimMay, Chon::ThayWin, Chon::TuChay, Chon::MenuStart, Chon::TimAdmin].contains(n) || matches!(n, Chon::Phan(_) | Chon::Ben(_)) { c != cu } else { n.dang(&c) }, "{n:?}");
                assert_eq!(toml::from_str::<CaiDat>(&toml::to_string(&c).unwrap()).unwrap(), c);
            }
        }
        assert_eq!((c.an.len(), c.ai[0]), (21 - 3, Phan::Antigravity), "phan nao cung tat duoc, AI duoc chon cho vong tron thi hien lai");
        c.bo_cuc = BoCuc::BaCum;
        let mut k = Khung::moi(&v, c.bang(), None, None);
        ve(&mut k, &c, 2, None);
        assert_eq!(k.nut.len(), 5, "ba cum noi khong co gi de chon o trang nay");
        Chon::Phan(Phan::Gio).ap(&mut c);
        assert!(c.hien(Phan::Gio) && !c.hien(Phan::Nhac));
    }

    #[test]
    fn di_bang_ban_phim() {
        let v = Ve::mo().unwrap();
        let c = CaiDat::default();
        let nut = [0, 1, 2, 3].map(|t| {
            let mut k = Khung::moi(&v, c.bang(), None, None);
            ve(&mut k, &c, t, None);
            k.nut
        });
        let d = |t: usize, tu, h| di(&nut[t], Some(tu), h).unwrap();
        assert_eq!(di(&nut[0], None, Huong::Sau), Some(Chon::Trang(0)));
        assert_eq!((d(3, Chon::Trang(0), Huong::Truoc), d(3, Chon::TimAdmin, Huong::Sau)), (Chon::TimAdmin, Chon::Trang(0)));
        assert_eq!(d(1, Chon::Trang(1), Huong::Sau), Chon::Trang(2));
        assert_eq!((d(0, Chon::Nhan(2), Huong::Xuong), d(0, Chon::Nhan(14), Huong::Len)), (Chon::Nhan(14), Chon::Nhan(2)));
        assert_eq!((d(0, Chon::Nen(1), Huong::Xuong), d(3, Chon::Che, Huong::Xuong)), (Chon::Nen(4), Chon::Bao));
        assert_eq!(d(1, Chon::Phan(Phan::ThoiTiet), Huong::Xuong), Chon::Phan(Phan::Start));
        assert_eq!(d(2, Chon::Ranh(Cach::Vach), Huong::Xuong), Chon::PhongTo(Cach::Vach));
    }

    /// Vẽ trang số `TRANG` ra điểm ảnh BGRA: `ANH=đường-dẫn cargo test bang_cai_dat::tests::ve_ra_anh -- --ignored`.
    #[test]
    #[ignore = "ghi file ảnh, chỉ chạy khi cần xem"]
    fn ve_ra_anh() {
        let (v, c) = (Ve::mo().unwrap(), CaiDat { dang: Dang::Treo, trai: vec![Khoi::Gpu], ..Default::default() });
        let trang = std::env::var("TRANG").map_or(2, |t| t.parse().unwrap());
        let mut a = crate::anh_chup::Tam::moi(RONG as i32, CAO as i32).unwrap();
        let mut k = Khung::moi(&v, c.bang(), None, None);
        v.len_anh(a.dc, windows::Win32::Foundation::RECT { left: 0, top: 0, right: RONG as i32, bottom: CAO as i32 }, |_| ve(&mut k, &c, trang, None)).unwrap();
        std::fs::write(std::env::var("ANH").unwrap(), a.diem()).unwrap();
    }
}
