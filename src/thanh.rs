//! Hình của thanh, hai bố cục. Số đo theo mẫu đã duyệt `mau-giao-dien/mau-giao-dien.html`.

use std::sync::Arc;

use windows::Win32::Foundation::FILETIME;

use crate::cai_dat::{BoCuc, KHOI, Khoi, Phan};
use crate::gio_ngay;
use crate::han_muc::Ai;
use crate::he_thong::{HeThong, Noi};
use crate::hinh::Anh;
use crate::mau::{Bang, Mau, chu_tren};
use crate::may::{Gpu, So, toc_do};
use crate::thoi_tiet::{ThoiTiet, Troi};
use crate::ve::{Can, Khung, Net, O, Ve, o};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nut {
    ThoiTiet,
    /// Ảnh bìa và tên bài.
    Nhac,
    Lui,
    Phat,
    Toi,
    Start,
    Tim,
    /// App thứ mấy trong `DuLieu::app`.
    App(u16),
    /// Những app không đủ chỗ hiện.
    Them,
    Khay,
    /// Icon khay người dùng đã kéo ra thanh, thứ mấy trong `DuLieu::icon`.
    Icon(u16),
    /// Clipboard và ảnh đã chụp.
    Kho,
    Mang,
    Loa,
    Gio,
    ThongBao,
    /// Ngôi nhà: về màn hình desktop, bấm lần nữa thì các cửa sổ hiện lại.
    Desktop,
    /// Cụm CPU và RAM, bấm vào ra bảng thông số.
    Cpu,
    Gpu,
    /// Hạn mức AI, bấm vào thì hỏi lại.
    Ai,
}

/// Một nút app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppHien {
    pub hinh: Option<Arc<Anh>>,
    pub mo: bool,
    pub dang: bool,
    /// App đang gọi người dùng (nháy trên taskbar Windows).
    pub goi: bool,
}

/// Bài đang phát.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NhacHien {
    pub ten: String,
    pub nghe_si: String,
    pub bia: Option<Arc<Anh>>,
    pub dang: bool,
    pub tua: bool,
    /// Giây thứ mấy, trên bao nhiêu giây.
    pub cho: Option<(u32, u32)>,
}

/// Mọi thứ thanh đang hiện. Chỉ khi giá trị này đổi mới vẽ lại.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DuLieu {
    pub gio: String,
    pub ngay: String,
    pub thu: &'static str,
    /// Ngày âm và nhãn dưới nó.
    pub am: [String; 2],
    pub cpu: Option<u32>,
    pub ram: u32,
    pub gpu: Option<Gpu>,
    /// Nhiệt độ CPU, chỉ có khi bật tiến trình đo.
    pub nhiet: Option<u32>,
    pub mang: [String; 2],
    pub troi: Option<ThoiTiet>,
    pub co_noi: bool,
    pub nhac: Option<NhacHien>,
    pub app: Vec<AppHien>,
    pub ht: HeThong,
    /// Có nút mở khay icon không.
    pub khay: bool,
    /// Phần trăm hạn mức còn lại của các AI, hoặc số tiền còn lại nếu không có phần trăm. Cái đầu hiện ở vòng tròn.
    pub ai: Vec<Cot>,
    /// Những phần người dùng đã tắt.
    pub an: Vec<Phan>,
    /// Những khối số người dùng chọn nằm bên trái.
    pub trai: Vec<Khoi>,
    /// Icon khay đã kéo ra thanh.
    pub icon: Vec<Option<Arc<Anh>>>,
}

impl DuLieu {
    pub fn dat_so(&mut self, s: &So) {
        (self.cpu, self.ram, self.gpu) = (Some(s.cpu), s.ram, s.gpu);
        self.mang = [toc_do(s.xuong), toc_do(s.len)];
    }

    fn co(&self, p: Phan) -> bool {
        !self.an.contains(&p)
    }
}

/// Chiều cao cửa sổ, gồm cả khoảng hở với mép dưới.
pub fn cao(b: BoCuc) -> f32 {
    match b {
        BoCuc::MotThanh => 60.0,
        BoCuc::BaCum => 70.0,
    }
}

type K<'a> = Khung<'a, Nut>;

/// Vẽ cả thanh, trả về chỗ ba nhóm trái, giữa, phải chiếm theo chiều ngang.
/// Chật thì bớt tốc độ mạng, GPU, hạn mức AI, CPU rồi mới bớt biểu tượng app.
pub fn ve(k: &mut K, b: BoCuc, rong: f32, d: &DuLieu, keo: Option<(usize, f32)>) -> [(f32, f32); 3] {
    // `du` là khoảng hở sau khối số cuối cùng mà bố cục này không cần chừa.
    let (y, bo, nua, du) = match b {
        BoCuc::MotThanh => (5.0, 8.0, rong / 2.0 - 18.0 - 12.0, 0.0),
        BoCuc::BaCum => (7.0, 22.0, rong / 2.0 - 16.0 - 28.0 - 14.0 - 12.0, 14.0),
    };
    let (rt, rong_gio) = (rong_thoi_tiet(k, d), rong_gio(k, d));
    if d.co(Phan::Desktop) && rong_nut(d, 0) + rong_gio + 17.0 + rong_giua(0, d) / 2.0 > nua {
        // Màn hình quá hẹp: bớt nút về desktop, vẫn còn phím Win+D.
        let mut d = d.clone();
        d.an.push(Phan::Desktop);
        return ve(k, b, rong, &d, keo);
    }
    // Màn hình hẹp thì bớt icon khay đã kéo ra; phần bớt vẫn xem được trong khay.
    let khay = (0..=d.icon.len()).rev().find(|n| rong_nut(d, *n) + rong_gio + 17.0 + rong_giua(0, d) / 2.0 <= nua).unwrap_or(0);
    let phai = rong_nut(d, khay) + rong_gio;
    let them = KHOI.map(|n| rong_khoi(k, b, n, d));
    let tong = |them: &[f32; 4], trai: bool| (0..4).filter(|i| d.trai.contains(&KHOI[*i]) == trai).map(|i| them[i]).sum::<f32>();
    let (hien, n) = xep(nua, [rt + if tong(&them, true) > 0.0 { 17.0 - du } else { 0.0 }, phai + 17.0 - du], them, d);
    let them: [f32; 4] = std::array::from_fn(|i| if hien[i] { them[i] } else { 0.0 });
    let (so_trai, so_phai) = ((tong(&them, true) - du).max(0.0), (tong(&them, false) - du).max(0.0));
    // Chỗ của các khối số bên trái, kể cả vạch ngăn trước chúng.
    let rk = if so_trai > 0.0 { 17.0 + so_trai } else { 0.0 };
    let rg = rong_giua(n, d);
    let ben_trai = |k: &mut K, x: f32| {
        thoi_tiet(k, x, y, bo, d);
        if rk > 0.0 {
            if rt > 0.0 {
                ke_trai(k, x + rt, y);
            }
            khoi(k, b, (x + rt + 17.0, y, bo), true, them, d);
        }
        x + rt + rk
    };
    let co_truoc = rt > 0.0 || rk > 0.0;
    match b {
        BoCuc::MotThanh => {
            let r = o(8.0, 0.0, rong - 16.0, 54.0);
            k.v.dac(r, 14.0, k.m.nen);
            k.v.vien(r, 14.0, 1.0, k.m.vien);
            let trai = ben_trai(k, 18.0);
            let giua = nut_giua(k, rong / 2.0, y, bo, d, n, keo);
            let rn = rong_nhac(d, giua.0 - 12.0 - trai);
            nhac(k, trai, y, bo, rn, d, co_truoc);
            let mut x = gio(k, rong - 18.0, y, bo, d);
            x = nut_phai(k, x, y, bo, d, khay);
            if phai > 0.0 && so_phai > 0.0 {
                x = ke(k, x, 27.0);
            }
            x -= so_phai;
            khoi(k, b, (x, y, bo), false, them, d);
            [(18.0, (trai + rn).max(18.0)), giua, (x, rong - 18.0)]
        }
        BoCuc::BaCum => {
            let dau_giua = (rong - rg) / 2.0 - 14.0;
            let rn = rong_nhac(d, dau_giua - 12.0 - 44.0 - rt - rk);
            let trai = (rt + rk + rn).max(0.0);
            nen_cum(k, 16.0, trai);
            let x = ben_trai(k, 30.0);
            nhac(k, x, y, bo, rn, d, co_truoc);
            nen_cum(k, dau_giua, rg);
            nut_giua(k, rong / 2.0, y, bo, d, n, keo);
            let ke_co = so_phai > 0.0 && phai > 0.0;
            // Không còn gì để vẽ thì vẫn chừa một ô trống, để có chỗ bấm chuột phải mở Cài đặt.
            let trong = if trai + rg + so_phai + phai == 0.0 { 44.0 } else { 0.0 };
            let rp = so_phai + phai + trong + if ke_co { 17.0 } else { 0.0 };
            let dau = rong - 16.0 - 28.0 - rp;
            nen_cum(k, dau, rp);
            khoi(k, b, (dau + 14.0, y, bo), false, them, d);
            let p = gio(k, rong - 30.0, y, bo, d);
            let p = nut_phai(k, p, y, bo, d, khay);
            if ke_co {
                ke(k, p, 29.0);
            }
            [(16.0, 16.0 + trai + 28.0), (dau_giua, dau_giua + rg + 28.0), (dau, rong - 16.0)]
        }
    }
}

/// Chỗ một khối số cần, kể cả khoảng hở với khối cạnh nó; 0 là không hiện.
fn rong_khoi(k: &K, b: BoCuc, n: Khoi, d: &DuLieu) -> f32 {
    let co = match n {
        Khoi::Mang => d.cpu.is_some() && d.co(Phan::Mang),
        Khoi::Gpu => d.gpu.is_some() && d.co(Phan::Gpu),
        Khoi::Ai => !d.ai.is_empty(),
        Khoi::Cpu => d.cpu.is_some() && d.co(Phan::Cpu),
    };
    match (b, n) {
        _ if !co => 0.0,
        (_, Khoi::Mang) => RONG_MANG + 14.0,
        (BoCuc::BaCum, _) => cot(n, d).iter().map(|c| rong_cot(k, c) + 14.0).sum(),
        (_, Khoi::Gpu) => rong_cum(d.gpu.and_then(|g| g.nhiet)),
        (_, Khoi::Cpu) => rong_cum(d.nhiet),
        (_, Khoi::Ai) => rong_cum(None),
    }
}

/// Những khối số nằm ở một bên, từ `x` sang phải: CPU, GPU, AI rồi tốc độ mạng. `them` là bề rộng theo thứ tự `KHOI`.
fn khoi(k: &mut K, b: BoCuc, (mut x, y, bo): (f32, f32, f32), trai: bool, them: [f32; 4], d: &DuLieu) {
    for n in [Khoi::Cpu, Khoi::Gpu, Khoi::Ai, Khoi::Mang] {
        let rong = them[KHOI.iter().position(|m| *m == n).unwrap()];
        if rong == 0.0 || d.trai.contains(&n) != trai {
            continue;
        }
        let nut = match n {
            Khoi::Mang => {
                mang(k, x + if b == BoCuc::MotThanh { 14.0 } else { 0.0 }, y, d);
                x += rong;
                continue;
            }
            Khoi::Cpu => Nut::Cpu,
            Khoi::Gpu => Nut::Gpu,
            Khoi::Ai => Nut::Ai,
        };
        match (b, n, d.cpu, d.gpu) {
            (BoCuc::BaCum, ..) => {
                k.bam(nut, o(x - 6.0, y, rong - 2.0, 44.0), bo);
                let mut p = x;
                let nhiet = match n {
                    Khoi::Cpu => d.nhiet.map(|t| mau_nhiet(&k.m, t, MOC_CPU)),
                    Khoi::Gpu => d.gpu.and_then(|g| g.nhiet).map(|t| mau_nhiet(&k.m, t, MOC_GPU)),
                    _ => None,
                };
                for c in cot(n, d) {
                    let mau = match c.2 {
                        Some(con) if n == Khoi::Ai => hai_mau(k.m.vien, con),
                        None => (k.m.vien, nhiet.unwrap_or(k.m.nhan)),
                        _ => (k.m.vien, k.m.nhan),
                    };
                    ve_cot(k, &c, p, mau);
                    p += rong_cot(k, &c) + 14.0;
                }
            }
            (_, Khoi::Cpu, Some(c), _) => cum(k, nut, bo, x, y, (c as f32 / 100.0, (k.m.vien, k.m.nhan)), ve_chip, ["CPU", "RAM"], [(&format!("{c}%"), false), (&format!("{}%", d.ram), false)], d.nhiet.map(|t| (t, MOC_CPU))),
            (_, Khoi::Gpu, _, Some(g)) => cum(k, nut, bo, x, y, (g.dung as f32 / 100.0, (k.m.vien, k.m.nhan)), ve_card, ["GPU", "VRAM"], [(&format!("{}%", g.dung), false), (&format!("{}%", g.vram), false)], g.nhiet.map(|t| (t, MOC_GPU))),
            _ => {
                let [mot, hai] = [0, 1].map(|i| d.ai.get(i).cloned().unwrap_or_default());
                // Hết sạch vẫn chừa một chấm đỏ cho dễ thấy.
                cum(k, nut, bo, x, y, mot.2.map_or((0.0, (k.m.vien, k.m.nhan)), |c| ((c as f32 / 100.0).max(0.03), hai_mau(k.m.vien, c))), ve_sao, [mot.0, hai.0], [(&mot.1, mot.3), (&hai.1, hai.3)], None);
            }
        }
        x += rong;
    }
}

/// Các cột số của một khối ở bố cục Ba cụm nổi.
fn cot(n: Khoi, d: &DuLieu) -> Vec<Cot> {
    let ghep = |hai: [Cot; 2], ten, nhiet: Option<u32>| hai.into_iter().chain(nhiet.map(|t| (ten, format!("{t}°C"), None, false))).collect();
    match (n, d.cpu, d.gpu) {
        (Khoi::Cpu, Some(c), _) => ghep([("CPU", c), ("RAM", d.ram)].map(cot_thanh), "Nhiệt CPU", d.nhiet),
        (Khoi::Gpu, _, Some(g)) => ghep([("GPU", g.dung), ("VRAM", g.vram)].map(cot_thanh), "Nhiệt GPU", g.nhiet),
        (Khoi::Ai, ..) => d.ai.clone(),
        _ => Vec::new(),
    }
}

/// Một cột số ở bố cục Ba cụm nổi: tên, chữ, phần trăm nếu có vạch đo ở dưới, và chữ có đỏ không.
pub type Cot = (&'static str, String, Option<u32>, bool);

pub fn cot_thanh((ten, v): (&'static str, u32)) -> Cot {
    (ten, format!("{v}%"), Some(v), false)
}

fn rong_cot(k: &K, c: &Cot) -> f32 {
    if c.2.is_some() { 46.0 } else { k.v.rong(c.0, 12.0, Net::Thuong).max(k.v.rong(&c.1, 16.0, Net::Dam)) }
}

/// Màu của hạn mức AI: còn 100% thì xanh lá, vơi dần qua vàng và cam, hết thì đỏ. Cố định, không theo màu người dùng chọn.
fn mau_con(con: u32) -> Mau {
    const MOC: [Mau; 3] = [Mau(0xFF1A1A), Mau(0xFFB800), Mau(0x22C55E)];
    let p = con.min(100) as f32 / 50.0;
    let i = (p as usize).min(1);
    MOC[i].pha(MOC[i + 1], p - i as f32)
}

/// Từ mấy độ thì vàng, từ mấy độ thì đỏ. CPU Intel và AMD tự giảm tốc ở khoảng 95 tới 100°C, chơi game thường 65 tới 80°C.
pub const MOC_CPU: [u32; 2] = [80, 90];
/// Card đồ hoạ thường 60 tới 75°C khi chơi game, NVIDIA đặt mức chạy cao nhất ở gần 87°C.
pub const MOC_GPU: [u32; 2] = [75, 85];

pub fn mau_nhiet(m: &Bang, do_c: u32, moc: [u32; 2]) -> Mau {
    m.nhiet[moc.iter().filter(|x| do_c >= **x).count()]
}

/// Màu nền và màu nét của một mức hạn mức. Nền cũng ngả theo màu đó, để lúc gần hết, nét còn ngắn, vẫn thấy đỏ.
fn hai_mau(vien: Mau, con: u32) -> (Mau, Mau) {
    (vien.pha(mau_con(con), 0.3), mau_con(con))
}

fn ve_cot(k: &K, c: &Cot, x: f32, (nen, net): (Mau, Mau)) {
    let r = rong_cot(k, c);
    k.v.chu(c.0, o(x, 13.0, r + 4.0, 15.0), 12.0, Net::Thuong, Can::Trai, k.m.phu);
    k.v.chu(&c.1, o(x, 28.0, r + 4.0, 18.0), 15.0, Net::Dam, Can::Trai, if c.3 { k.m.nhiet[2] } else if c.2.is_some() { k.m.chu } else { net });
    if let Some(v) = c.2 {
        k.v.dac(o(x, 47.0, 46.0, 3.0), 1.5, nen);
        k.v.dac(o(x, 47.0, (46.0 * v.min(100) as f32 / 100.0).max(3.0), 3.0), 1.5, net);
    }
}

/// Chỗ nhóm giữa cần khi hiện `n` biểu tượng app, kèm Start, Tìm và nút "…" nếu còn thừa.
fn rong_giua(n: usize, d: &DuLieu) -> f32 {
    let nut = d.co(Phan::Start) as usize + d.co(Phan::Tim) as usize + n + (n < d.app.len()) as usize;
    (nut as f32 * 48.0 - 4.0).max(0.0)
}

/// Chọn khối số nào còn hiện (theo thứ tự `KHOI`) và mấy biểu tượng app. `nua` là chỗ từ giữa thanh tới mép trong,
/// `cung` là chỗ của những thứ luôn hiện ở bên trái và bên phải.
fn xep(nua: f32, cung: [f32; 2], them: [f32; 4], d: &DuLieu) -> ([bool; 4], usize) {
    let ben = |i: usize| if d.trai.contains(&KHOI[i]) { 0 } else { 1 };
    // Bên này có vừa không khi bỏ `bo` khối đầu và hiện `n` app.
    let vua = |b: usize, bo: usize, n: usize| cung[b] + (bo..4).filter(|i| ben(*i) == b).map(|i| them[i]).sum::<f32>() + rong_giua(n, d) / 2.0 <= nua;
    let app = (0..=d.app.len()).rev().find(|n| vua(0, 4, *n) && vua(1, 4, *n)).unwrap_or(0);
    let bo = [0, 1].map(|b| (0..4).find(|bo| vua(b, *bo, app)).unwrap_or(4));
    (std::array::from_fn(|i| bo[ben(i)] <= i), app)
}

/// Nền một cụm, `rong` là bề rộng những thứ bên trong. Không có gì bên trong thì không vẽ.
fn nen_cum(k: &K, x: f32, rong: f32) {
    if rong <= 0.0 {
        return;
    }
    let r = o(x, 0.0, rong + 28.0, 58.0);
    k.v.dac(r, 29.0, k.m.nen);
    k.v.vien(r, 29.0, 1.0, k.m.vien);
}

/// Vạch ngăn, trả về mép trái của nó.
fn ke(k: &K, x: f32, giua: f32) -> f32 {
    k.v.dac(o(x - 9.0, giua - 13.0, 1.0, 26.0), 0.0, k.m.vien);
    x - 17.0
}

fn chu_thoi_tiet(d: &DuLieu) -> (String, String) {
    match d.troi {
        Some(t) => (format!("{}°C", t.nay), format!("{}° / {}°", t.cao, t.thap)),
        None if d.co_noi => ("--°C".into(), "Đang tải".into()),
        None => ("Thời tiết".into(), "Chọn nơi".into()),
    }
}

/// Tắt thời tiết thì trả về số âm, để nhạc lùi vào đúng chỗ vạch ngăn không còn cần nữa.
fn rong_thoi_tiet(k: &K, d: &DuLieu) -> f32 {
    if !d.co(Phan::ThoiTiet) {
        return -17.0;
    }
    let (a, b) = chu_thoi_tiet(d);
    52.0 + k.v.rong(&a, 14.0, Net::Dam).max(k.v.rong(&b, 12.0, Net::Thuong))
}

fn thoi_tiet(k: &mut K, x: f32, y: f32, bo: f32, d: &DuLieu) -> f32 {
    let r = rong_thoi_tiet(k, d);
    if r < 0.0 {
        return r;
    }
    k.bam(Nut::ThoiTiet, o(x, y, r, 44.0), bo);
    let (a, b) = chu_thoi_tiet(d);
    let t = d.troi;
    let hinh = match t.map(|t| (t.troi, t.ban_ngay)) {
        Some((Troi::Quang, true)) => '\u{E706}',
        Some((Troi::Quang, false)) => '\u{E708}',
        Some((Troi::Dong, _)) => '\u{E945}',
        _ => '\u{E753}',
    };
    let mua = t.is_some_and(|t| t.troi == Troi::Mua);
    k.v.hinh(hinh, o(x + 8.0, y + if mua { 10.0 } else { 13.0 }, 24.0, 18.0), 18.0, k.m.chu);
    if mua {
        for i in 0..3 {
            let cx = x + 15.5 + i as f32 * 5.0;
            k.v.duong((cx, y + 28.5), (cx - 2.0, y + 33.5), 1.5, k.m.len);
        }
    }
    k.v.chu(&a, o(x + 40.0, y + 5.0, r, 18.0), 14.0, Net::Dam, Can::Trai, k.m.chu);
    k.v.chu(&b, o(x + 40.0, y + 23.0, r, 15.0), 12.0, Net::Thuong, Can::Trai, k.m.phu);
    r
}

/// Phần không co được của nhóm nhạc: vạch ngăn, ảnh bìa, ba nút và khoảng cách.
const QUANH_NHAC: f32 = 17.0 + 54.0 + 6.0 + 132.0;

/// Chỗ nhóm nhạc chiếm khi còn trống `cho`; 0 là không có bài nào hoặc không đủ chỗ.
fn rong_nhac(d: &DuLieu, cho: f32) -> f32 {
    if d.nhac.is_none() || !d.co(Phan::Nhac) || cho < QUANH_NHAC + 90.0 { 0.0 } else { cho.min(QUANH_NHAC + 170.0) }
}

pub fn phut(s: u32) -> String {
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// Vạch ngăn đứng sau chỗ `x` ở bên trái.
fn ke_trai(k: &K, x: f32, y: f32) {
    k.v.dac(o(x + 8.0, y + 9.0, 1.0, 26.0), 0.0, k.m.vien);
}

/// Ảnh bìa, tên bài, thời gian và ba nút, có vạch ngăn nếu `co_truoc`. `rong` là số của `rong_nhac`.
fn nhac(k: &mut K, x: f32, y: f32, bo: f32, rong: f32, d: &DuLieu, co_truoc: bool) {
    let Some(n) = d.nhac.as_ref().filter(|_| rong > 0.0) else { return };
    if co_truoc {
        ke_trai(k, x, y);
    }
    let (x, chu) = (x + 17.0, rong - QUANH_NHAC);
    k.bam(Nut::Nhac, o(x, y, 54.0 + chu, 44.0), bo);
    let bia = o(x + 8.0, y + 4.0, 36.0, 36.0);
    match &n.bia {
        Some(a) => k.v.anh(a, bia),
        None => {
            k.v.dac(bia, 6.0, k.m.dam);
            k.v.hinh('\u{EC4F}', bia, 18.0, chu_tren(k.m.dam));
        }
    }
    let t = x + 54.0;
    k.v.chu_gon(&n.ten, o(t, y + 3.0, chu, 20.0), 14.0, Net::Dam, false, k.m.chu);
    if let Some((nay, dai)) = n.cho {
        let (a, b) = (phut(nay), format!("-{}", phut(dai.saturating_sub(nay))));
        let (ra, rb) = (k.v.rong(&a, 12.0, Net::Thuong), k.v.rong(&b, 12.0, Net::Thuong));
        k.v.chu(&a, o(t, y + 23.0, ra + 4.0, 16.0), 12.0, Net::Thuong, Can::Trai, k.m.phu);
        k.v.chu(&b, o(t + chu - rb - 4.0, y + 23.0, rb + 4.0, 16.0), 12.0, Net::Thuong, Can::Phai, k.m.phu);
        let duong = o(t + ra + 8.0, y + 30.0, chu - ra - rb - 16.0, 3.0);
        k.v.dac(duong, 1.5, k.m.vien);
        k.v.dac(O { right: duong.left + (duong.right - duong.left) * nay as f32 / dai.max(1) as f32, ..duong }, 1.5, k.m.nhan);
    } else {
        k.v.chu_gon(&n.nghe_si, o(t, y + 23.0, chu, 16.0), 12.0, Net::Thuong, false, k.m.phu);
    }
    for (i, (nut, h)) in [(Nut::Lui, '\u{E892}'), (Nut::Phat, if n.dang { '\u{E769}' } else { '\u{E768}' }), (Nut::Toi, '\u{E893}')].into_iter().enumerate() {
        let r = o(t + chu + 6.0 + i as f32 * 44.0, y, 44.0, 44.0);
        k.bam(nut, r, bo);
        let mau = if nut == Nut::Phat {
            k.v.dac(o(r.left + 6.0, r.top + 6.0, 32.0, 32.0), 16.0, k.m.dam);
            chu_tren(k.m.dam)
        } else {
            k.m.chu
        };
        k.v.hinh(h, r, 14.0, mau);
    }
}

/// Start, Tìm rồi `n` biểu tượng app.
fn nut_giua(k: &mut K, tam: f32, y: f32, bo: f32, d: &DuLieu, n: usize, keo: Option<(usize, f32)>) -> (f32, f32) {
    let rong = rong_giua(n, d);
    let x = (tam - rong / 2.0).round();
    let mut p = x;
    if d.co(Phan::Start) {
        k.bam(Nut::Start, o(p, y, 44.0, 44.0), bo);
        for (i, j) in [(0.0, 0.0), (13.0, 0.0), (0.0, 13.0), (13.0, 13.0)] {
            k.v.dac(o(p + 10.0 + i, y + 10.0 + j, 11.0, 11.0), 1.0, k.m.nhan);
        }
        p += 48.0;
    }
    if d.co(Phan::Tim) {
        k.bam(Nut::Tim, o(p, y, 44.0, 44.0), bo);
        k.v.hinh('\u{E721}', o(p, y, 44.0, 44.0), 18.0, k.m.chu);
        p += 48.0;
    }
    for (i, a) in d.app[..n].iter().enumerate() {
        let r = o(p, y, 44.0, 44.0);
        k.bam(Nut::App(i as u16), r, bo);
        // Icon đang kéo: chừa ô trống, lát vẽ nó bay theo con trỏ.
        if keo.is_none_or(|(ki, _)| ki != i) {
            if a.goi || a.dang {
                k.v.dac(r, bo, k.m.nen2);
            }
            match &a.hinh {
                Some(h) => k.v.anh(h, o(p + 6.0, y + 5.0, 32.0, 32.0)),
                None => k.v.hinh('\u{ECAA}', o(p, y - 1.0, 44.0, 44.0), 24.0, k.m.phu),
            }
            // Vạch dưới: ngắn là đang mở, dài vừa là đang dùng, dài hết là đang gọi.
            let (dai, m) = if a.goi { (32.0, k.m.nhan) } else if a.dang { (18.0, k.m.nhan) } else { (6.0, k.m.phu) };
            if a.mo {
                k.v.dac(o(p + 22.0 - dai / 2.0, y + 40.0, dai, 3.0), 1.5, m);
            }
        }
        p += 48.0;
    }
    if n < d.app.len() {
        k.bam(Nut::Them, o(p, y, 44.0, 44.0), bo);
        k.v.hinh('\u{E712}', o(p, y, 44.0, 44.0), 18.0, k.m.chu);
    }
    // Icon đang kéo bay theo con trỏ, nhấc lên và nổi trên các icon khác.
    if let Some((ki, kx)) = keo {
        if let Some(a) = d.app.get(ki) {
            let fx = (kx - 22.0).clamp(x, x + rong - 44.0);
            k.v.dac(o(fx, y - 4.0, 44.0, 44.0), bo, k.m.nen2);
            match &a.hinh {
                Some(h) => k.v.anh(h, o(fx + 6.0, y + 1.0, 32.0, 32.0)),
                None => k.v.hinh('\u{ECAA}', o(fx, y - 5.0, 44.0, 44.0), 24.0, k.m.phu),
            }
        }
    }
    (x, x + rong)
}

/// Loa, mạng, kho, khay: nút nào hiện.
fn nut_hien(d: &DuLieu) -> [bool; 4] {
    [d.co(Phan::Loa), d.co(Phan::Wifi), d.co(Phan::Kho), d.khay && d.co(Phan::Khay)]
}

/// Bề rộng nhóm nút khi hiện `khay` icon khay.
fn rong_nut(d: &DuLieu, khay: usize) -> f32 {
    (nut_hien(d).into_iter().filter(|h| *h).count() + khay) as f32 * 44.0
}

pub fn hinh_loa(loa: Option<(u32, bool)>) -> char {
    match loa {
        None | Some((_, true)) => '\u{E74F}',
        Some((0, _)) => '\u{E992}',
        Some((1..=33, _)) => '\u{E993}',
        Some((34..=66, _)) => '\u{E994}',
        Some(_) => '\u{E995}',
    }
}

/// Khay icon, `khay` icon đã kéo ra khỏi đó, kho, mạng, âm lượng, xếp từ phải sang.
fn nut_phai(k: &mut K, phai: f32, y: f32, bo: f32, d: &DuLieu, khay: usize) -> f32 {
    let mang = match d.ht.noi {
        Noi::Mat => '\u{F384}',
        Noi::Day => '\u{E839}',
        Noi::Wifi(_, 0 | 1) => '\u{E872}',
        Noi::Wifi(_, 2) => '\u{E873}',
        Noi::Wifi(_, 3) => '\u{E874}',
        Noi::Wifi(..) => '\u{E701}',
    };
    let mut x = phai;
    for ((n, h), hien) in [(Nut::Loa, hinh_loa(d.ht.loa)), (Nut::Mang, mang), (Nut::Kho, '\u{F0E3}'), (Nut::Khay, '\u{E70E}')].into_iter().zip(nut_hien(d)) {
        if n == Nut::Khay {
            for (i, h) in d.icon.iter().take(khay).enumerate().rev() {
                x -= 44.0;
                k.bam(Nut::Icon(i as u16), o(x, y, 44.0, 44.0), bo);
                icon_khay(k, h, o(x, y, 44.0, 44.0));
            }
        }
        if hien {
            x -= 44.0;
            k.bam(n, o(x, y, 44.0, 44.0), bo);
            k.v.hinh(h, o(x, y, 44.0, 44.0), 18.0, k.m.chu);
        }
    }
    x
}

/// Lưới icon trong khay: số cột, bề rộng, chiều cao.
pub fn co_khay(n: usize) -> (usize, f32, f32) {
    if n == 0 {
        return (1, 200.0, 60.0);
    }
    let cot = ((n as f32 * 1.6).sqrt().ceil() as usize).max(3).min(n.max(3));
    (cot, cot as f32 * 44.0 + 16.0, n.div_ceil(cot) as f32 * 44.0 + 16.0)
}

pub fn ve_khay(k: &mut Khung<usize>, icon: &[Option<Arc<Anh>>]) {
    let (cot, rong, cao) = co_khay(icon.len());
    k.v.dac(o(0.0, 0.0, rong, cao), 14.0, k.m.nen);
    k.v.vien(o(0.0, 0.0, rong, cao), 14.0, 1.0, k.m.vien);
    if icon.is_empty() {
        k.v.chu("Không có biểu tượng nào", o(0.0, 0.0, rong, cao), 14.0, Net::Thuong, Can::Giua, k.m.phu);
    }
    for (i, h) in icon.iter().enumerate() {
        let r = o(8.0 + (i % cot) as f32 * 44.0, 8.0 + (i / cot) as f32 * 44.0, 44.0, 44.0);
        k.bam(i, r, 8.0);
        icon_khay(k, h, r);
    }
}

fn icon_khay<N: Copy + PartialEq>(k: &Khung<N>, h: &Option<Arc<Anh>>, r: O) {
    match h {
        Some(h) => k.v.anh(h, o(r.left + 14.0, r.top + 14.0, 16.0, 16.0)),
        None => k.v.hinh('\u{ECAA}', r, 16.0, k.m.phu),
    }
}

/// Bề rộng ô nhỏ đi theo chuột lúc kéo một icon khay.
pub fn rong_keo(v: &Ve, t: &str) -> f32 {
    v.rong(t, 13.0, Net::Thuong) + 56.0
}

pub fn ve_keo(k: &Khung<()>, h: &Option<Arc<Anh>>, t: &str, rong: f32) {
    let r = o(0.0, 0.0, rong, 44.0);
    k.v.dac(r, 8.0, k.m.nen);
    k.v.vien(r, 8.0, 1.0, k.m.vien);
    icon_khay(k, h, o(0.0, 0.0, 44.0, 44.0));
    k.v.chu(t, o(42.0, 0.0, rong, 44.0), 13.0, Net::Thuong, Can::Trai, k.m.chu);
}

/// Dòng gợi ý khi rê chuột. Trả về bề rộng cần có.
pub fn rong_goi_y(v: &crate::ve::Ve, t: &str) -> f32 {
    t.lines().map(|d| v.rong(d, 13.0, Net::Thuong)).fold(0.0, f32::max) + 24.0
}

pub fn ve_goi_y(k: &Khung<()>, t: &str, rong: f32) {
    let n = t.lines().count() as f32;
    let r = o(0.0, 0.0, rong, n * 18.0 + 14.0);
    k.v.dac(r, 8.0, k.m.nen);
    k.v.vien(r, 8.0, 1.0, k.m.vien);
    for (i, d) in t.lines().enumerate() {
        k.v.chu(d, o(12.0, 7.0 + i as f32 * 18.0, rong - 12.0, 18.0), 13.0, Net::Thuong, Can::Trai, k.m.chu);
    }
}

const RONG_AI: f32 = 348.0;
const AI_DAU: f32 = 30.0;
const AI_MUC: f32 = 32.0;

pub fn co_goi_y_ai(ds: &[Ai]) -> (f32, f32) {
    (RONG_AI, 8.0 + ds.iter().map(|a| AI_DAU + a.muc.len().max(1) as f32 * AI_MUC).sum::<f32>() + 34.0)
}

/// Hạn mức các AI: mỗi mức một thanh, kèm phần trăm còn lại và lúc đặt lại.
pub fn ve_goi_y_ai(k: &Khung<()>, ds: &[Ai], dang_hoi: bool, nay: FILETIME) {
    let (m, (rong, cao)) = (k.m, co_goi_y_ai(ds));
    k.v.dac(o(0.0, 0.0, rong, cao), 12.0, m.nen);
    k.v.vien(o(0.0, 0.0, rong, cao), 12.0, 1.0, m.vien);
    let (trai, dai) = (16.0, rong - 32.0);
    let mut y = 8.0;
    for a in ds {
        k.v.chu(a.ten, o(trai, y, 150.0, AI_DAU), 14.0, Net::Dam, Can::Trai, m.chu);
        k.v.chu(&format!("Cập nhật {}", gio_ngay(a.luc, nay)), o(trai, y, dai, AI_DAU), 12.0, Net::Thuong, Can::Phai, m.phu);
        y += AI_DAU;
        if a.muc.is_empty() {
            k.v.chu("Số dư", o(trai, y, 100.0, 20.0), 13.0, Net::Thuong, Can::Trai, m.chu);
            k.v.chu(a.tien.trim_start_matches("còn "), o(trai, y, dai, 20.0), 13.0, Net::Dam, Can::Phai, m.chu);
            y += AI_MUC;
        }
        for u in &a.muc {
            k.v.chu(&u.ten, o(trai, y, 130.0, 20.0), 13.0, Net::Thuong, Can::Trai, m.chu);
            k.v.chu(&format!("{}%", u.con()), o(trai, y, dai, 20.0), 13.0, Net::Dam, Can::Phai, m.chu);
            if u.lam_moi != i64::MAX && u.dung > 0 {
                k.v.chu(&format!("Đặt lại {}", gio_ngay(u.lam_moi, nay)), o(trai, y, dai - 42.0, 20.0), 12.0, Net::Thuong, Can::Phai, m.phu);
            }
            let thanh = o(trai, y + 21.0, dai, 4.0);
            let (nen, net) = hai_mau(m.vien, u.con());
            k.v.dac(thanh, 2.0, nen);
            k.v.dac(O { right: thanh.left + (dai * u.con() as f32 / 100.0).max(4.0), ..thanh }, 2.0, net);
            y += AI_MUC;
        }
    }
    k.v.chu(if dang_hoi { "Đang cập nhật…" } else { "Số % là phần còn lại. Bấm để cập nhật" }, o(trai, y, dai, 30.0), 12.0, Net::Thuong, Can::Giua, m.phu);
}

/// Chữ số rộng nhất của phông.
const SO_RONG: char = '4';

/// Chữ số trong phông này rộng hẹp khác nhau. Mỗi số một ô bằng nhau thì giây nhảy mà cả thanh vẫn đứng yên.
fn o_so(v: &Ve, c: char, co: f32) -> f32 {
    v.rong(&if c == ':' { c } else { SO_RONG }.to_string().repeat(10), co, Net::Dam) / 10.0
}

pub fn rong_dong_ho(v: &Ve, gio: &str, co: f32) -> f32 {
    gio.chars().map(|c| o_so(v, c, co)).sum()
}

pub fn dong_ho(v: &Ve, gio: &str, mut trai: f32, tren: f32, cao: f32, co: f32, m: Mau) {
    for c in gio.chars() {
        let rong = o_so(v, c, co);
        v.chu(c.encode_utf8(&mut [0; 4]), o(trai, tren, rong, cao), co, Net::Dam, Can::Giua, m);
        trai += rong;
    }
}

/// Bề rộng cột âm lịch và cột giờ; 0 là đã tắt.
fn be_rong_gio(k: &K, d: &DuLieu) -> (f32, f32) {
    let am = if d.co(Phan::AmLich) { k.v.rong(&d.am[0], 14.0, Net::Dam).max(k.v.rong(&d.am[1], 12.0, Net::Thuong)) } else { 0.0 };
    (am, if d.co(Phan::Gio) { rong_dong_ho(k.v, &d.gio, 16.0).max(k.v.rong(&d.ngay, 12.0, Net::Thuong)) } else { 0.0 })
}

/// Bề rộng nút giờ (gồm âm lịch), nút thông báo và nút về desktop.
fn ba_nut_gio(k: &K, d: &DuLieu) -> (f32, f32, f32) {
    let (am, g) = be_rong_gio(k, d);
    let chu = if am + g == 0.0 { 0.0 } else { am + g + 20.0 + if am > 0.0 && g > 0.0 { 18.0 } else { 0.0 } };
    (chu, if d.co(Phan::ThongBao) { 44.0 } else { 0.0 }, if d.co(Phan::Desktop) { 44.0 } else { 0.0 })
}

fn rong_gio(k: &K, d: &DuLieu) -> f32 {
    let (chu, chuong, nha) = ba_nut_gio(k, d);
    chu + chuong + nha
}

/// Âm lịch, giờ, ngày, nút thông báo và nút về desktop, xếp từ phải sang.
fn gio(k: &mut K, phai: f32, y: f32, bo: f32, d: &DuLieu) -> f32 {
    let ((am, g), (chu, chuong, nha)) = (be_rong_gio(k, d), ba_nut_gio(k, d));
    if nha > 0.0 {
        k.bam(Nut::Desktop, o(phai - 44.0, y, 44.0, 44.0), bo);
        k.v.hinh('\u{E80F}', o(phai - 44.0, y, 44.0, 44.0), 18.0, k.m.chu);
    }
    let phai = phai - nha;
    let x = phai - chu - chuong;
    if chuong > 0.0 {
        k.bam(Nut::ThongBao, o(phai - 44.0, y, 44.0, 44.0), bo);
        k.v.hinh('\u{E91C}', o(phai - 44.0, y, 44.0, 44.0), 18.0, k.m.chu);
    }
    if chu > 0.0 {
        k.bam(Nut::Gio, o(x, y, chu, 44.0), bo);
    }
    let cot = |k: &K, x: f32, r: f32, a: &str, co: f32, b: &str, m: Mau| {
        k.v.chu(a, o(x, y + 4.0, r, 20.0), co, Net::Dam, Can::Phai, m);
        k.v.chu(b, o(x, y + 23.0, r, 15.0), 12.0, Net::Thuong, Can::Phai, k.m.phu);
    };
    if am > 0.0 {
        cot(k, x + 10.0, am, &d.am[0], 14.0, &d.am[1], k.m.nhan);
    }
    if g > 0.0 {
        let phai = phai - chuong - 10.0;
        cot(k, phai - g, g, "", 16.0, &d.ngay, k.m.chu);
        dong_ho(k.v, &d.gio, phai - rong_dong_ho(k.v, &d.gio, 16.0), y + 4.0, 20.0, 16.0, k.m.chu);
    }
    x
}

const RONG_MANG: f32 = 96.0;

fn mang(k: &K, x: f32, y: f32, d: &DuLieu) {
    // Tải xuống xanh, tải lên đỏ. Tự vẽ vì nét đậm nhất của phông chữ vẫn mảnh.
    for (i, (huong, m)) in [(1.0, k.m.nhiet[0]), (-1.0, k.m.nhiet[2])].into_iter().enumerate() {
        let yi = y + 5.0 + i as f32 * 17.0;
        let (cx, cy) = (x + 5.0, yi + 9.0);
        let dau = (cx, cy + 5.0 * huong);
        k.v.duong((cx, cy - 5.0 * huong), dau, 2.0, m);
        for ben in [-4.0, 4.0] {
            k.v.duong((cx + ben, cy + huong), dau, 2.0, m);
        }
        k.v.chu(&d.mang[i], o(x + 14.0, yi, 82.0, 17.0), 13.0, Net::Thuong, Can::Trai, k.m.chu);
    }
}

fn rong_cum(nhiet: Option<u32>) -> f32 {
    10.0 + 38.0 + 10.0 + 42.0 + 38.0 + if nhiet.is_some() { 46.0 } else { 0.0 } + 12.0
}

/// Vòng tròn (dài bao nhiêu phần, màu nền và màu nét) kèm hai dòng số, hoặc một dòng khi dòng sau không có tên.
#[allow(clippy::too_many_arguments)]
fn cum(k: &mut K, nut: Nut, bo: f32, x: f32, y: f32, (dai, (nen, net)): (f32, (Mau, Mau)), bieu: fn(&K, f32, f32), ten: [&str; 2], so: [(&str, bool); 2], nhiet: Option<(u32, [u32; 2])>) {
    k.bam(nut, o(x, y, rong_cum(nhiet.map(|n| n.0)), 44.0), bo);
    let tam = (x + 29.0, y + 22.0);
    k.v.cung(tam, 16.0, 1.0, 4.0, nen);
    k.v.cung(tam, 16.0, dai, 4.0, net);
    bieu(k, tam.0, tam.1);
    let mot = ten[1].is_empty();
    for i in 0..if mot { 1 } else { 2 } {
        let yi = y + if mot { 13.0 } else { 4.0 } + i as f32 * 18.0;
        k.v.chu(ten[i], o(x + 58.0, yi, 50.0, 18.0), 13.0, Net::Dam, Can::Trai, if i == 0 { k.m.chu } else { k.m.nhan });
        k.v.chu(so[i].0, o(x + 94.0, yi, 44.0, 18.0), 13.0, Net::Thuong, Can::Phai, if so[i].1 { k.m.nhiet[2] } else { k.m.chu });
    }
    if let Some((n, moc)) = nhiet {
        k.v.chu(&format!("{n}°C"), o(x + 146.0, y + 4.0, 38.0, 18.0), 13.0, Net::Thuong, Can::Phai, mau_nhiet(&k.m, n, moc));
    }
}

fn ve_chip(k: &K, x: f32, y: f32) {
    k.v.vien(o(x - 6.2, y - 6.2, 12.4, 12.4), 2.0, 1.4, k.m.chu);
    for i in [-2.5, 2.5] {
        for (a, b) in [(-8.0, -5.5), (5.5, 8.0)] {
            k.v.duong((x + i, y + a), (x + i, y + b), 1.4, k.m.chu);
            k.v.duong((x + a, y + i), (x + b, y + i), 1.4, k.m.chu);
        }
    }
}

fn ve_card(k: &K, x: f32, y: f32) {
    k.v.duong((x - 7.5, y - 7.0), (x - 7.5, y + 7.0), 1.4, k.m.chu);
    k.v.vien(o(x - 8.2, y - 5.7, 16.9, 9.9), 2.0, 1.4, k.m.chu);
    k.v.cung((x + 1.0, y - 0.75), 2.3, 1.0, 1.4, k.m.chu);
}

/// Ngôi sao bốn cánh.
fn ve_sao(k: &K, x: f32, y: f32) {
    k.v.dien(&[(0.0, -8.0), (2.0, -2.0), (8.0, 0.0), (2.0, 2.0), (0.0, 8.0), (-2.0, 2.0), (-8.0, 0.0), (-2.0, -2.0)].map(|(i, j)| (x + i, y + j)), k.m.chu);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cai_dat::CaiDat;
    use windows::Win32::Foundation::RECT;

    fn day_du() -> DuLieu {
        DuLieu {
            gio: "23:59:59".into(),
            ngay: "28/12/2026".into(),
            thu: "T2",
            am: ["30/12".into(), "Âm, nhuận".into()],
            cpu: Some(100),
            ram: 100,
            gpu: Some(Gpu { dung: 100, vram: 100, nhiet: Some(100) }),
            nhiet: Some(100),
            mang: ["999 KB/s".into(), "99,9 MB/s".into()],
            troi: Some(ThoiTiet { nay: -10, cao: -10, thap: -10, troi: Troi::Mua, ban_ngay: true }),
            co_noi: true,
            nhac: Some(NhacHien { ten: "Một bài có cái tên rất dài để xem có bị cắt gọn không".into(), dang: true, cho: Some((3599, 36_000)), ..Default::default() }),
            app: Vec::new(),
            ht: HeThong { noi: Noi::Wifi("Nhà".into(), 4), loa: Some((100, false)) },
            khay: true,
            ai: vec![cot_thanh(("Claude", 100)), cot_thanh(("Codex", 100))],
            an: Vec::new(),
            trai: Vec::new(),
            icon: Vec::new(),
        }
    }

    /// Tắt phần nào thì đúng nút của phần đó biến mất, không để lại chỗ trống hay nút đè nhau. Tắt hết vẫn không sập.
    #[test]
    fn tat_tung_phan() {
        use Phan::*;
        let v = Ve::mo().unwrap();
        let phan = [ThoiTiet, Nhac, Start, Tim, Khay, Kho, Cpu, Gpu, Mang, Wifi, Loa, AmLich, Gio, ThongBao, Desktop];
        let app = vec![AppHien { mo: true, ..Default::default() }; 5];
        for b in [BoCuc::MotThanh, BoCuc::BaCum] {
            let do_thu = |an: Vec<Phan>, ai: usize| {
                let mut d = DuLieu { app: app.clone(), an, ..day_du() };
                d.ai.truncate(ai);
                let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
                let r = ve(&mut k, b, 3000.0, &d, None);
                assert!(r[0].1 < r[1].0 && r[1].1 < r[2].0 && r[2].1 <= 3000.0, "{b:?} {:?}: {r:?}", d.an);
                for (i, (a, x)) in k.nut.iter().enumerate() {
                    assert!(a.left >= 16.0 && a.right <= 2984.0 && a.right - a.left >= 44.0, "{b:?} {:?} {x:?}", d.an);
                    assert!(k.nut[i + 1..].iter().all(|(c, _)| a.right <= c.left || c.right <= a.left), "{b:?} {:?}: nut chong nhau", d.an);
                }
                (r, k.nut.into_iter().map(|n| n.1).collect::<Vec<_>>())
            };
            let (r, du) = do_thu(vec![], 2);
            let tong = |r: [(f32, f32); 3]| r.iter().map(|c| c.1 - c.0).sum::<f32>();
            for p in phan {
                let (moi, nut) = do_thu(vec![p], 2);
                assert!(tong(moi) < tong(r), "{b:?} {p:?}: khong thu cho lai");
                let mat: &[Nut] = match p {
                    ThoiTiet => &[Nut::ThoiTiet],
                    Nhac => &[Nut::Nhac, Nut::Lui, Nut::Phat, Nut::Toi],
                    Start => &[Nut::Start],
                    Tim => &[Nut::Tim],
                    Khay => &[Nut::Khay],
                    Kho => &[Nut::Kho],
                    Cpu => &[Nut::Cpu],
                    Gpu => &[Nut::Gpu],
                    Wifi => &[Nut::Mang],
                    Loa => &[Nut::Loa],
                    ThongBao => &[Nut::ThongBao],
                    Desktop => &[Nut::Desktop],
                    _ => &[],
                };
                assert_eq!(nut, du.iter().copied().filter(|n| !mat.contains(n)).collect::<Vec<_>>(), "{b:?} {p:?}");
            }
            assert!(!do_thu(vec![AmLich, Gio], 2).1.contains(&Nut::Gio));
            assert!(!do_thu(vec![Cpu, Gpu], 2).1.contains(&Nut::Cpu));
            assert!(!do_thu(vec![], 0).1.contains(&Nut::Ai) && do_thu(vec![], 1).1.contains(&Nut::Ai));
            // Chỉ còn một nhóm, hay không còn gì.
            do_thu(vec![Wifi, Loa, Khay, Kho, AmLich, Gio, ThongBao, Desktop], 2);
            assert_eq!(do_thu(phan.to_vec(), 0).1.len(), 5, "chi con nut app");
            // Màn hình hẹp, bên phải trống, app thật nhiều: nhóm giữa không được lấn sang thời tiết.
            let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
            let r = ve(&mut k, b, 1366.0, &DuLieu { app: vec![AppHien::default(); 24], ai: Vec::new(), an: phan[4..].to_vec(), ..day_du() }, None);
            assert!(r[0].1 < r[1].0 && k.nut.iter().any(|n| n.1 == Nut::Them), "{b:?} {r:?}");
            let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
            let r = ve(&mut k, b, 2560.0, &DuLieu { app: Vec::new(), ai: Vec::new(), an: phan.to_vec(), ..day_du() }, None);
            assert!(k.nut.is_empty() && (b == BoCuc::MotThanh || r[2].1 - r[2].0 >= 72.0), "con cho bam chuot phai: {r:?}");
        }
    }

    /// Chọn khối nào sang trái thì đúng khối đó sang trái; icon khay kéo ra nằm cạnh nút "^". Chật thì bớt, không đè nhau.
    #[test]
    fn khoi_ben_trai_va_icon_khay() {
        let v = Ve::mo().unwrap();
        for b in [BoCuc::MotThanh, BoCuc::BaCum] {
            for rong in [1024.0, 1366.0, 1920.0, 2560.0, 3840.0] {
                for (tat_troi, chon) in (0..32).map(|i| (i & 16 != 0, i & 15)) {
                    let trai: Vec<Khoi> = KHOI.into_iter().enumerate().filter(|(i, _)| chon >> i & 1 != 0).map(|k| k.1).collect();
                    for (app, icon, nhac) in [(5, 3, true), (13, 0, false), (30, 13, true)] {
                        let d = DuLieu { trai: trai.clone(), app: vec![AppHien::default(); app], icon: vec![None; icon], nhac: day_du().nhac.filter(|_| nhac), an: if tat_troi { vec![Phan::ThoiTiet] } else { Vec::new() }, ..day_du() };
                        let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
                        let r = ve(&mut k, b, rong, &d, None);
                        assert!(r[0].0 >= 16.0 && r[0].1 < r[1].0 && r[1].1 < r[2].0 && r[2].1 <= rong, "{b:?} {rong} {trai:?} {app} {icon}: {r:?}");
                        for (i, (a, x)) in k.nut.iter().enumerate() {
                            assert!(r.iter().any(|c| a.left >= c.0 && a.right <= c.1), "{b:?} {rong} {trai:?}: {x:?} nam ngoai nhom");
                            assert!(k.nut[i + 1..].iter().all(|(c, _)| a.right <= c.left || c.right <= a.left), "{b:?} {rong} {trai:?}: nut chong nhau");
                        }
                        for (n, khoi) in [(Nut::Cpu, Khoi::Cpu), (Nut::Gpu, Khoi::Gpu), (Nut::Ai, Khoi::Ai)] {
                            let cho = k.nut.iter().find(|x| x.1 == n).map(|x| x.0);
                            assert!(cho.is_some() || rong < 3800.0 || app > 13, "{b:?} {rong} {trai:?}: du cho ma thieu {n:?}");
                            assert!(cho.is_none_or(|c| (c.right < rong / 2.0) == trai.contains(&khoi)), "{b:?} {rong} {trai:?}: {n:?} sai ben");
                        }
                        let ds: Vec<_> = k.nut.iter().filter_map(|n| match n.1 { Nut::Icon(i) => Some((i, n.0.left)), _ => None }).collect();
                        assert!(ds.len() == icon || rong < 2500.0);
                        let khay = k.nut.iter().find(|n| n.1 == Nut::Khay).unwrap().0.right;
                        assert!(ds.iter().all(|(i, x)| *x == khay + *i as f32 * 44.0), "icon khay xep tu nut ^ sang phai");
                    }
                }
            }
        }
    }

    #[test]
    fn mau_han_muc_tu_xanh_sang_do() {
        assert_eq!([100, 50, 0, 250].map(mau_con), [0x22C55E, 0xFFB800, 0xFF1A1A, 0x22C55E].map(Mau));
        let xanh = |c| mau_con(c).rgb()[1] - mau_con(c).rgb()[0];
        assert!((0..100).all(|c| xanh(c) < xanh(c + 1)), "cang voi cang do");
    }

    #[test]
    fn mau_nhiet_theo_moc() {
        let m = CaiDat::default().bang();
        let [xanh, vang, do_] = m.nhiet;
        assert_eq!([0, 79, 80, 89, 90, 105].map(|t| mau_nhiet(&m, t, MOC_CPU)), [xanh, xanh, vang, vang, do_, do_]);
        assert_eq!([74, 75, 84, 85].map(|t| mau_nhiet(&m, t, MOC_GPU)), [xanh, vang, vang, do_]);
    }

    #[test]
    fn gio_cua_bai_hat() {
        assert_eq!([0, 38, 600, 3599, 3661].map(phut), ["0:00", "0:38", "10:00", "59:59", "1:01:01"]);
    }

    /// Vẽ thanh với nhiều app ghim và bảng hạn mức AI ra điểm ảnh BGRA: `ANH=đường-dẫn cargo test thanh::tests::ve_ra_anh -- --ignored`.
    #[test]
    #[ignore = "ghi file ảnh, chỉ chạy khi cần xem"]
    fn ve_ra_anh() {
        use crate::han_muc::Muc;
        let (v, mut t) = (Ve::mo().unwrap(), crate::anh_chup::Tam::moi(2560, 700).unwrap());
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let ds = crate::ung_dung::moi_app();
        let hinh: Vec<_> = ds.iter().filter_map(|d| crate::hinh::tu_shell(&d.1, 32)).take(40).collect();
        let mau = CaiDat::default().bang();
        let anh = |t: &mut crate::anh_chup::Tam, x, y, w, h, f: &dyn Fn()| {
            let (nho, r) = (crate::anh_chup::Tam::moi(w, h).unwrap(), RECT { left: 0, top: 0, right: w, bottom: h });
            v.len_anh(nho.dc, r, |_| f()).unwrap();
            t.chep(x, y, nho.dc, &r).unwrap();
        };
        for (i, so) in [11, 20, 40].into_iter().enumerate() {
            let app = hinh.iter().take(so).enumerate().map(|(i, h)| AppHien { hinh: Some(h.clone()), mo: i % 3 == 0, dang: i == 3, ..Default::default() }).collect();
            let d = DuLieu { app, nhiet: Some([45, 82, 95][i]), gpu: Some(Gpu { dung: 50, vram: 50, nhiet: Some([60, 78, 88][i]) }), nhac: day_du().nhac.filter(|_| i == 0), trai: [vec![Khoi::Cpu, Khoi::Gpu], Vec::new(), KHOI.to_vec()][i].clone(), icon: hinh.iter().take(i * 3).cloned().map(Some).collect(), ai: [("Claude", [92, 48, 0][i]), ("Codex", [25, 70, 10][i])].map(cot_thanh).map(|c| (c.0, c.1, c.2, i == 0 && c.0 == "Claude")).to_vec(), ..day_du() };
            let y = i as i32 * 64;
            anh(&mut t, 0, y, 2560, 60, &|| _ = ve(&mut Khung::moi(&v, mau, None, None), BoCuc::MotThanh, 2560.0, &d, None));
            anh(&mut t, 0, y + 500, 2560, 64, &|| _ = ve(&mut Khung::moi(&v, mau, None, None), BoCuc::BaCum, 2560.0, &d, None));
        }
        let nay = 1_798_426_800;
        let u = |ten: &str, dung, lam_moi| Muc { ten: ten.into(), dung, lam_moi };
        let ai = |ten, muc, tien: &str| Ai { ten, muc, tien: tien.into(), luc: nay };
        let ds = [ai("Claude", vec![u("5 giờ", 10, nay + 9000), u("Tuần", 24, nay + 450_000)], ""), ai("Codex", vec![u("30 ngày", 13, nay + 1_700_000)], ""), ai("Antigravity", vec![u("Gemini, tuần", 13, nay + 450_000), u("Gemini, 5 giờ", 0, i64::MAX), u("Claude/GPT, tuần", 100, nay + 450_000), u("Claude/GPT, 5 giờ", 0, i64::MAX)], ""), ai("DeepSeek", vec![], "còn 8.13 CNY")];
        let (rong, cao) = co_goi_y_ai(&ds);
        let v100 = (nay + 11_644_473_600) as u64 * 10_000_000;
        for (i, nen) in ["toi", "sang"].into_iter().enumerate() {
            let mau = CaiDat { nen: nen.into(), ..Default::default() }.bang();
            anh(&mut t, i as i32 * 400, 200, rong as i32, cao as i32, &|| ve_goi_y_ai(&Khung::moi(&v, mau, None, None), &ds, false, FILETIME { dwLowDateTime: v100 as u32, dwHighDateTime: (v100 >> 32) as u32 }));
        }
        std::fs::write(std::env::var("ANH").unwrap(), t.diem()).unwrap();
    }

    /// Số dài nhất vẫn không đè nhau; nút không chồng nút.
    #[test]
    fn ba_nhom_khong_de_nhau() {
        let v = Ve::mo().unwrap();
        let day = |c: char| v.rong(&c.to_string().repeat(10), 16.0, Net::Dam);
        let so: Vec<f32> = ('0'..='9').map(day).collect();
        assert!(so.iter().all(|r| *r <= day(SO_RONG)), "o cua dong ho phai vua so rong nhat: {so:?}");
        for b in [BoCuc::MotThanh, BoCuc::BaCum] {
            for rong in [1024.0, 1366.0, 1536.0, 1920.0, 2560.0, 3840.0] {
                let app = |n| vec![AppHien { mo: true, goi: true, ..Default::default() }; n];
                for d in [day_du(), DuLieu { app: app(13), ..day_du() }, DuLieu { app: app(60), ..day_du() }, DuLieu { cpu: None, gpu: None, troi: None, co_noi: false, khay: false, app: app(5), nhac: None, ai: Vec::new(), ..day_du() }] {
                    let mut k = Khung::moi(&v, CaiDat::default().bang(), None, None);
                    let [t, g, p] = ve(&mut k, b, rong, &d, None);
                    let nut_app = k.nut.iter().filter(|n| matches!(n.1, Nut::App(_))).count();
                    assert_eq!(nut_app < d.app.len(), k.nut.iter().any(|n| n.1 == Nut::Them), "thieu cho thi phai co nut them");
                    assert!(rong < 2000.0 || nut_app >= d.app.len().min(13), "{b:?} {rong}: chi hien {nut_app} app");
                    let nut_nhac = [Nut::Nhac, Nut::Lui, Nut::Phat, Nut::Toi].iter().filter(|n| k.nut.iter().any(|x| x.1 == **n)).count();
                    assert!(nut_nhac == 0 || nut_nhac == 4 && d.nhac.is_some());
                    assert!(rong < 1900.0 || d.nhac.is_none() || d.app.len() > 13 || nut_nhac == 4, "{b:?} {rong}: du cho ma khong hien nhac");
                    assert!(t.0 >= 0.0 && t.1 < g.0 && g.1 < p.0 && p.1 <= rong, "{b:?} {rong}: {t:?} {g:?} {p:?}");
                    for (i, (a, _)) in k.nut.iter().enumerate() {
                        assert!(a.right - a.left >= 44.0 && a.bottom - a.top >= 44.0 && a.bottom <= cao(b));
                        for (c, _) in &k.nut[i + 1..] {
                            assert!(a.right <= c.left || c.right <= a.left, "{b:?} {rong}: nut chong nhau");
                        }
                    }
                }
            }
        }
    }
}
