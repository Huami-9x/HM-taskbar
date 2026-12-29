//! Tìm file và thư mục theo tên trên mọi ổ cứng, kiểu Everything: gõ tới đâu ra tới đó.
//! Người dùng cho quyền admin thì đọc thẳng bảng file của ổ đĩa (`bang_file`). Chưa cho, hoặc ổ nào không đọc được như
//! thế, thì đi hết các thư mục bằng nhiều luồng: lâu hơn, nhưng không cần quyền gì.
//! Danh sách chỉ nằm trong bộ nhớ, không ghi ra ổ đĩa, và tự bỏ đi khi lâu không tìm.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::CancelIoEx;
use windows::core::HSTRING;

use crate::bang_file::{self, HE_THONG, KHONG, Kho, Muc, THU_MUC, cac_o, cho_windows, la_he_thong};
use crate::gui;
use crate::menu_start::khong_dau;

/// Bao nhiêu kết quả đầu được đưa ra.
pub const TOI_DA: usize = 60;
/// Lâu không tìm thì trả lại bộ nhớ. Để lâu, vì đi lại một vòng tốn hơn nhiều so với giữ.
const NGHI: Duration = Duration::from_secs(4 * 3600);
/// Nhiều thay đổi quá thì đi lại từ đầu, nhanh hơn là chắp vá.
const NHIEU: usize = 50_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Tep {
    pub duong: String,
    pub thu_muc: bool,
}

#[derive(Clone, Debug, Default)]
pub struct KetQua {
    pub cau: String,
    pub ds: Vec<Tep>,
    /// Tất cả có bao nhiêu cái khớp.
    pub tong: usize,
}

pub static KQ: LazyLock<Mutex<KetQua>> = LazyLock::new(Default::default);
static LUONG: LazyLock<Sender<(String, isize, u32)>> = LazyLock::new(|| {
    let (gui, nhan) = channel();
    std::thread::spawn(move || chay(nhan));
    gui
});
/// File mới có từ lúc đi xong các ổ đĩa, và nó có phải thư mục không.
static THEM: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);
/// Đang đi các ổ đĩa thì đây là đã thấy bao nhiêu file, còn không thì là 0.
pub static DA_THAY: AtomicUsize = AtomicUsize::new(0);
/// Đã được phép dùng quyền admin để đọc bảng file.
pub static ADMIN: AtomicBool = AtomicBool::new(false);
/// Danh sách đã cũ quá, cần đi lại từ đầu.
static CU: AtomicBool = AtomicBool::new(false);

/// Tìm ở luồng riêng, có kết quả trong `KQ` thì gửi `tin` cho cửa sổ `h`. Câu trống thì chỉ chuẩn bị trước.
pub fn hoi(cau: &str, h: isize, tin: u32) {
    let _ = LUONG.send((cau.into(), h, tin));
}

/// Thư mục Windows không cho sửa giờ xem, nên đọc nó thì Windows ghi lại giờ đó.
#[cfg(test)]
static CO_DAU: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Mở một thư mục để đọc. Máy nào bật ghi "giờ xem lần cuối" thì đi hết ổ đĩa là ghi lại hàng trăm nghìn thư mục,
/// nên xin Windows đừng ghi giờ cho lần mở này.
fn mo_thu_muc(duong: &str) -> Option<HANDLE> {
    let ten = HSTRING::from(format!("\\\\?\\{duong}\\"));
    let mo = |quyen: u32| unsafe { CreateFileW(&ten, quyen, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }.ok();
    if let Some(h) = mo(FILE_LIST_DIRECTORY.0 | FILE_WRITE_ATTRIBUTES.0) {
        let _ = unsafe { SetFileTime(h, None, Some(&FILETIME { dwLowDateTime: u32::MAX, dwHighDateTime: u32::MAX }), None) };
        return Some(h);
    }
    #[cfg(test)]
    CO_DAU.lock().unwrap().push(duong.into());
    mo(FILE_LIST_DIRECTORY.0)
}

/// Mọi thứ nằm ngay trong một thư mục: `f(tên, cờ, có đi vào trong được không)`.
fn doc(duong: &str, b: &mut [u64], mut f: impl FnMut(&str, u8, bool)) {
    let Some(h) = mo_thu_muc(duong) else { return };
    while unsafe { GetFileInformationByHandleEx(h, FileFullDirectoryInfo, b.as_mut_ptr().cast(), size_of_val(b) as u32) }.is_ok() {
        let mut i = 0;
        loop {
            let d = unsafe { &*b.as_ptr().byte_add(i).cast::<FILE_FULL_DIR_INFO>() };
            let ten = unsafe { std::slice::from_raw_parts(d.FileName.as_ptr(), d.FileNameLength as usize / 2) };
            let co = |c: FILE_FLAGS_AND_ATTRIBUTES| d.FileAttributes & c.0 != 0;
            let thu_muc = co(FILE_ATTRIBUTE_DIRECTORY);
            if !matches!(ten, [46] | [46, 46]) {
                // Lối tắt sang thư mục khác thì không đi vào, kẻo đi vòng tròn. Thư mục OneDrive cũng có cờ này nhưng
                // khác loại; loại đó Windows ghi ở chỗ của EaSize.
                let loi_tat = co(FILE_ATTRIBUTE_REPARSE_POINT) && d.EaSize & 0x2000_0000 != 0;
                let ten = String::from_utf16_lossy(ten);
                // Kho cập nhật của Windows: hơn 40 nghìn thư mục toàn bản sao của file ở System32, và Windows không cho
                // đọc mà không ghi lại giờ xem.
                f(&ten, if thu_muc { THU_MUC } else { 0 }, thu_muc && !loi_tat && !ten.eq_ignore_ascii_case("WinSxS"));
            }
            if d.NextEntryOffset == 0 {
                break;
            }
            i += d.NextEntryOffset as usize;
        }
    }
    let _ = unsafe { CloseHandle(h) };
}

fn vung_doc() -> Vec<u64> {
    vec![0; 8 * 1024]
}

/// Đi hết các thư mục gốc này bằng `luong` luồng.
fn di_het(goc: &[String], luong: usize) -> Kho {
    struct Cho {
        ds: Vec<(u32, String, u8)>,
        dang: usize,
    }
    let mut kho = Kho::default();
    let ds = goc.iter().map(|g| (kho.them(KHONG, g, THU_MUC), g.clone(), if g.rsplit('\\').next().is_some_and(la_he_thong) { HE_THONG } else { 0 })).collect();
    let (kho, cho, bao) = (Mutex::new(kho), Mutex::new(Cho { ds, dang: 0 }), Condvar::new());
    std::thread::scope(|s| {
        for _ in 0..luong.max(1) {
            s.spawn(|| {
                let (mut chu, mut moi, mut b) = (String::new(), Vec::new(), vung_doc());
                loop {
                    let (cha, duong, co_cha) = {
                        let mut c = cho.lock().unwrap();
                        loop {
                            if let Some(v) = c.ds.pop() {
                                c.dang += 1;
                                break v;
                            }
                            if c.dang == 0 {
                                bao.notify_all();
                                return;
                            }
                            c = bao.wait(c).unwrap();
                        }
                    };
                    chu.clear();
                    moi.clear();
                    doc(&duong, &mut b, |ten, co, vao| {
                        let co = co | co_cha | if co & THU_MUC != 0 && la_he_thong(ten) { HE_THONG } else { 0 };
                        moi.push((chu.len(), ten.len(), co, vao));
                        chu.push_str(ten);
                    });
                    DA_THAY.fetch_add(moi.len(), Relaxed);
                    let dau = {
                        let mut k = kho.lock().unwrap();
                        let (dau, goc) = (k.muc.len() as u32, k.chu.len());
                        k.muc.extend(moi.iter().map(|m| Muc { cha, dau: (goc + m.0) as u32, dai: m.1 as u16, co: m.2 }));
                        k.chu.push_str(&chu);
                        dau
                    };
                    let con = moi.iter().enumerate().filter(|m| m.1.3).map(|(i, m)| (dau + i as u32, format!("{duong}\\{}", &chu[m.0..m.0 + m.1]), m.2 & HE_THONG));
                    let mut c = cho.lock().unwrap();
                    c.ds.extend(con);
                    c.dang -= 1;
                    drop(c);
                    bao.notify_all();
                }
            });
        }
    });
    DA_THAY.store(0, Relaxed);
    let mut k = kho.into_inner().unwrap();
    k.chu.shrink_to_fit();
    k.muc.shrink_to_fit();
    k
}

/// Câu tìm đã bỏ dấu và tách ra: từ thường, `ext:pdf;docx`, và mẫu có `*` hay `?` phải khớp cả tên.
struct Cau {
    ca: String,
    tu: Vec<String>,
    duoi: Option<Vec<String>>,
    mau: Vec<String>,
}

/// Bit của `Cau::xem`: qua được phần lọc theo đuôi và mẫu. Các bit dưới là từng từ có trong tên.
const QUA: u32 = 1 << 31;

/// `*` là bao nhiêu chữ cũng được, `?` là đúng một chữ.
fn khop_mau(mau: &str, ten: &str) -> bool {
    let (mut m, mut t, mut lui) = (mau.chars(), ten.chars(), None);
    loop {
        let mut t1 = t.clone();
        match (m.next(), t1.next()) {
            (Some('*'), _) => lui = Some((m.clone(), t.clone())),
            (None, None) => return true,
            (Some(a), Some(b)) if a == '?' || a == b => t = t1,
            // Không khớp thì cho dấu sao gần nhất nuốt thêm một chữ.
            _ => {
                let Some((ms, ts)) = &mut lui else { return false };
                if ts.next().is_none() {
                    return false;
                }
                (m, t) = (ms.clone(), ts.clone());
            }
        }
    }
}

impl Cau {
    fn moi(t: &str) -> Cau {
        let mut c = Cau { ca: String::new(), tu: Vec::new(), duoi: None, mau: Vec::new() };
        for t in khong_dau(t).split_whitespace() {
            if let Some(d) = t.strip_prefix("ext:") {
                c.duoi.get_or_insert_default().extend(d.split([';', ',']).map(|d| d.trim_start_matches('.').to_string()).filter(|d| !d.is_empty()));
            } else if t.contains(['*', '?']) {
                c.mau.push(t.into());
            } else if c.tu.len() < 31 {
                // Mỗi từ một bit, bit cuối là `QUA`.
                c.tu.push(t.into());
            }
        }
        c.ca = c.tu.join(" ");
        c
    }

    fn co_loc(&self) -> bool {
        self.duoi.is_some() || !self.mau.is_empty()
    }

    fn du(&self) -> u32 {
        (1 << self.tu.len()) - 1
    }

    /// Những từ nào có trong tên, và tên có qua phần lọc không. `dem` nhận tên đã bỏ dấu, dùng lại cho đỡ xin bộ nhớ.
    fn xem(&self, ten: &str, co: u8, dem: &mut String) -> u32 {
        dem.clear();
        if ten.is_ascii() {
            dem.push_str(ten);
            dem.make_ascii_lowercase();
        } else {
            *dem = khong_dau(ten);
        }
        let tu = self.tu.iter().enumerate().fold(0, |b, (i, t)| b | (dem.contains(t.as_str()) as u32) << i);
        let duoi = self.duoi.as_ref().is_none_or(|ds| co & THU_MUC == 0 && dem.rsplit_once('.').is_some_and(|d| ds.iter().any(|x| x == d.1)));
        tu | if duoi && self.mau.iter().all(|m| khop_mau(m, dem)) { QUA } else { 0 }
    }

    /// Thiếu từ thì có đáng xem tiếp tên các thư mục chứa nó không. Không lọc gì mà tên chẳng có từ nào thì thôi, kẻo
    /// một thư mục khớp là kéo theo mọi thứ bên trong.
    fn can_xem_cha(&self, b: u32) -> bool {
        b & QUA != 0 && b & self.du() != self.du() && (b != QUA || self.co_loc())
    }

    /// Hạng của tên có đủ mọi từ, số nhỏ đứng trước.
    fn hang(&self, ten: &str, co: u8) -> u8 {
        let ro = match ten.find(&self.ca) {
            Some(0) if matches!(ten.as_bytes().get(self.ca.len()), None | Some(b'.')) => 0,
            Some(0) => 1,
            Some(i) if !ten.as_bytes()[i - 1].is_ascii_alphanumeric() => 2,
            _ => 3,
        };
        ro + them_hang(co)
    }
}

/// Phải nhờ tên thư mục mới đủ từ: xếp sau mọi cái khớp bằng tên.
const NHO_CHA: u8 = 4;

fn them_hang(co: u8) -> u8 {
    if co & HE_THONG != 0 { NHO_CHA + 1 } else { 0 }
}

/// Các mục khớp nhất, xếp theo hạng rồi tên ngắn trước, và tổng số mục khớp.
fn loc(k: &Kho, c: &Cau) -> (Vec<(u8, u16, u32)>, usize) {
    let luong = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let phan = k.muc.len().div_ceil(luong).max(1);
    let gon = |ds: &mut Vec<(u8, u16, u32)>| {
        ds.sort_unstable();
        ds.truncate(TOI_DA * 2);
    };
    let (mut ra, mut tong) = (Vec::new(), 0);
    let mut gop = |(r, t): (Vec<_>, usize)| {
        ra.extend(r);
        tong += t;
    };
    let them = |ra: &mut Vec<_>, x| {
        ra.push(x);
        if ra.len() > 4096 {
            gon(ra);
        }
    };
    // Một từ mà không lọc gì thì tên thư mục không thêm được kết quả nào.
    let hai_luot = c.tu.len() > 1 || c.co_loc() && !c.tu.is_empty();
    let mut bit = vec![0u32; if hai_luot { k.muc.len() } else { 0 }];
    std::thread::scope(|s| {
        let mut bit = bit.chunks_mut(phan);
        let viec: Vec<_> = k
            .muc
            .chunks(phan)
            .enumerate()
            .map(|(i, ds)| {
                let bit = bit.next().unwrap_or_default();
                s.spawn(move || {
                    let (mut ra, mut tong, mut dem) = (Vec::new(), 0, String::new());
                    for (j, m) in ds.iter().enumerate() {
                        let b = c.xem(k.ten(m), m.co, &mut dem);
                        if let Some(x) = bit.get_mut(j) {
                            *x = b;
                        }
                        if m.cha != KHONG && b == c.du() | QUA {
                            tong += 1;
                            them(&mut ra, (c.hang(&dem, m.co), m.dai, (i * phan + j) as u32));
                        }
                    }
                    (ra, tong)
                })
            })
            .collect();
        viec.into_iter().for_each(|v| gop(v.join().unwrap_or_default()));
    });
    std::thread::scope(|s| {
        let bit = &bit;
        let viec: Vec<_> = bit
            .chunks(phan)
            .enumerate()
            .map(|(i, ds)| {
                s.spawn(move || {
                    let (mut ra, mut tong) = (Vec::new(), 0);
                    for (j, b) in ds.iter().enumerate().filter(|x| c.can_xem_cha(*x.1)) {
                        let m = &k.muc[i * phan + j];
                        let (mut b, mut cha) = (*b, m.cha);
                        while cha != KHONG && b & c.du() != c.du() {
                            b |= bit[cha as usize];
                            cha = k.muc[cha as usize].cha;
                        }
                        if m.cha != KHONG && b & c.du() == c.du() {
                            tong += 1;
                            them(&mut ra, (NHO_CHA + them_hang(m.co), m.dai, (i * phan + j) as u32));
                        }
                    }
                    (ra, tong)
                })
            })
            .collect();
        viec.into_iter().for_each(|v| gop(v.join().unwrap_or_default()));
    });
    gon(&mut ra);
    (ra, tong)
}

fn tim(k: &Kho, cau: &str) -> (Vec<Tep>, usize) {
    let c = Cau::moi(cau);
    if c.tu.is_empty() && !c.co_loc() {
        return Default::default();
    }
    let (ds, mut tong) = loc(k, &c);
    let mut ds: Vec<_> = ds.into_iter().map(|(h, dai, i)| (h, dai, k.duong(i), k.muc[i as usize].co & THU_MUC != 0)).collect();
    let mut dem = String::new();
    for (p, thu_muc) in THEM.lock().unwrap().iter() {
        let (cha, ten) = p.rsplit_once('\\').unwrap_or(("", p));
        let co = if cha.split('\\').any(la_he_thong) { HE_THONG } else { 0 };
        let co = co | if *thu_muc { THU_MUC } else { 0 };
        let b = c.xem(ten, co, &mut dem);
        let h = if b == c.du() | QUA {
            Some(c.hang(&dem, co))
        } else {
            (c.can_xem_cha(b) && cha.split('\\').fold(b, |b, t| b | c.xem(t, THU_MUC, &mut dem)) & c.du() == c.du()).then(|| NHO_CHA + them_hang(co))
        };
        if let Some(h) = h {
            tong += 1;
            ds.push((h, ten.len() as u16, p.clone(), *thu_muc));
        }
    }
    ds.sort();
    // Có thể đã xoá hay đổi tên từ lúc đi các ổ đĩa, và file mới có thể trùng với cái đã biết.
    let mut da = HashSet::new();
    let ds = ds.into_iter().filter(|d| da.insert(d.2.to_lowercase()) && std::path::Path::new(&d.2).symlink_metadata().is_ok()).take(TOI_DA).map(|d| Tep { duong: d.2, thu_muc: d.3 }).collect();
    (ds, tong)
}

/// Nghe Windows báo file mới, file đổi tên trên một ổ.
struct Canh(isize, std::thread::JoinHandle<()>);

static NGUNG: AtomicBool = AtomicBool::new(false);

impl Canh {
    fn moi(o: &str) -> Option<Canh> {
        let h = unsafe { CreateFileW(&HSTRING::from(format!("{o}\\")), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }.ok()?;
        let (so, o) = (h.0 as isize, o.to_string());
        Some(Canh(so, std::thread::spawn(move || {
            let mut b = vec![0u32; 32 * 1024];
            while !NGUNG.load(Relaxed) {
                let mut n = 0;
                if unsafe { ReadDirectoryChangesW(HANDLE(so as *mut _), b.as_mut_ptr().cast(), b.len() as u32 * 4, true, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME, Some(&mut n), None, None) }.is_err() {
                    break;
                }
                // Dồn dập quá nên Windows bỏ bớt.
                if n == 0 {
                    CU.store(true, Relaxed);
                }
                ghi_doi(&o, &b, n as usize);
                // Trình duyệt tạo và xoá file liên tục: gom lại mỗi giây xem một lần.
                std::thread::sleep(Duration::from_secs(1));
            }
        })))
    }
}

impl Drop for Canh {
    fn drop(&mut self) {
        let h = HANDLE(self.0 as *mut _);
        while !self.1.is_finished() {
            let _ = unsafe { CancelIoEx(h, None) };
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = unsafe { CloseHandle(h) };
    }
}

fn ghi_doi(o: &str, b: &[u32], n: usize) {
    let mut i = 0;
    while n > 0 && i + 12 <= n {
        let (sau, viec, dai) = (b[i / 4] as usize, b[i / 4 + 1], b[i / 4 + 2] as usize / 2);
        let ten = unsafe { std::slice::from_raw_parts(b.as_ptr().cast::<u16>().add(i / 2 + 6), dai.min((n - i - 12) / 2)) };
        let p = format!("{o}\\{}", String::from_utf16_lossy(ten));
        match FILE_ACTION(viec) {
            FILE_ACTION_ADDED | FILE_ACTION_RENAMED_NEW_NAME => them_moi(p),
            FILE_ACTION_REMOVED | FILE_ACTION_RENAMED_OLD_NAME => _ = THEM.lock().unwrap().remove(&p),
            _ => {}
        }
        if sau == 0 {
            break;
        }
        i += sau;
    }
}

fn them_moi(p: String) {
    let Ok(m) = std::fs::symlink_metadata(&p) else { return };
    // Thư mục vừa được dời tới thì mọi thứ trong nó cũng mới.
    let (mut ds, mut b) = (vec![(p, m.is_dir())], vung_doc());
    while let Some((p, thu_muc)) = ds.pop() {
        if thu_muc {
            doc(&p, &mut b, |ten, co, vao| {
                let q = format!("{p}\\{ten}");
                if vao { ds.push((q, true)) } else { _ = THEM.lock().unwrap().insert(q, co & THU_MUC != 0) }
            });
        }
        let mut t = THEM.lock().unwrap();
        t.insert(p, thu_muc);
        if t.len() > NHIEU {
            CU.store(true, Relaxed);
            return;
        }
    }
}

/// Danh sách file của mọi ổ này.
fn nap(o: &[String], luong: usize) -> Kho {
    let (mut kho, mut da) = (Kho::default(), HashSet::new());
    if ADMIN.load(Relaxed) {
        for k in bang_file::lay(|k| _ = DA_THAY.fetch_add(k.muc.len(), Relaxed)) {
            da.insert(k.ten(&k.muc[0]).to_string());
            kho.gop(k);
        }
        DA_THAY.store(0, Relaxed);
    }
    let mut con: Vec<String> = o.iter().filter(|o| !da.contains(*o)).cloned().collect();
    con.extend(Some(cho_windows()).filter(|w| da.iter().any(|o| w.starts_with(o.as_str()))));
    if !con.is_empty() {
        kho.gop(di_het(&con, luong));
    }
    // Lúc gộp thì chỗ chứa phình gấp đôi, mà danh sách này nằm trong bộ nhớ cả buổi.
    kho.chu.shrink_to_fit();
    kho.muc.shrink_to_fit();
    kho
}

fn chay(nhan: Receiver<(String, isize, u32)>) {
    let mut kho: Option<Kho> = None;
    let mut canh: Vec<Canh> = Vec::new();
    loop {
        let (mut cau, mut h, mut tin) = match nhan.recv_timeout(if kho.is_some() { NGHI } else { Duration::MAX }) {
            Ok(v) => v,
            Err(RecvTimeoutError::Timeout) => {
                kho = None;
                NGUNG.store(true, Relaxed);
                canh.clear();
                THEM.lock().unwrap().clear();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Gõ nhanh thì chỉ tìm câu cuối.
        let mut moi_nhat = |cau: &mut String| while let Ok(v) = nhan.try_recv() { (*cau, h, tin) = v };
        moi_nhat(&mut cau);
        if kho.is_none() {
            NGUNG.store(false, Relaxed);
            let o = cac_o();
            // Nghe trước rồi mới đi, để không sót file nào tạo ra trong lúc đang đi.
            canh = o.iter().filter_map(|o| Canh::moi(o)).collect();
            kho = Some(nap(&o, 6));
            moi_nhat(&mut cau);
        }
        let Some(k) = &kho else { continue };
        let (ds, tong) = tim(k, &cau);
        *KQ.lock().unwrap() = KetQua { cau, ds, tong };
        gui(h, tin);
        // Trả lời trước rồi mới đi lại.
        if CU.swap(false, Relaxed) {
            THEM.lock().unwrap().clear();
            kho = Some(nap(&cac_o(), 3));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goc(ten: &str) -> String {
        let g = std::env::temp_dir().canonicalize().unwrap().join(ten);
        let _ = std::fs::remove_dir_all(&g);
        g.to_string_lossy().trim_start_matches("\\\\?\\").into()
    }

    #[test]
    fn di_va_tim() {
        let g = goc("thanh-rieng-thu-tim");
        for p in ["Hợp đồng\\Hợp đồng thuê nhà.docx", "Hợp đồng\\cũ\\hop dong 2025.pdf", "node_modules\\hop.js", "Ảnh\\Đà Nẵng\\IMG_01.jpg", "shop\\a.txt"] {
            let p = std::path::Path::new(&g).join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        // Lối tắt trỏ ngược về chính nó: có trong danh sách nhưng không đi vào.
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J", &format!("{g}\\vong"), &g]).output().unwrap().status.success());
        let k = di_het(&[g.clone()], 4);
        assert_eq!(k.muc.len(), 1 + 12);
        let ten = |c: &str| tim(&k, c).0.into_iter().map(|t| t.duong[g.len() + 1..].to_string()).collect::<Vec<_>>();
        assert_eq!(ten("hop"), ["Hợp đồng", "Hợp đồng\\cũ\\hop dong 2025.pdf", "Hợp đồng\\Hợp đồng thuê nhà.docx", "shop", "node_modules\\hop.js"], "file cua app xep sau");
        assert_eq!((ten("thuê HỢP"), ten("da nang"), ten("img_01").len()), (vec!["Hợp đồng\\Hợp đồng thuê nhà.docx".into()], vec!["Ảnh\\Đà Nẵng".into()], 1));
        assert_eq!((ten("khong co dau"), ten(" ")), (Vec::<String>::new(), vec![]));
        std::fs::remove_file(format!("{g}\\shop\\a.txt")).unwrap();
        assert_eq!(ten("a.txt").len(), 0, "da xoa thi khong hien nua");
        std::fs::remove_dir_all(g).unwrap();
    }

    /// Lọc theo đuôi, theo `*` `?`, và theo thư mục chứa file.
    #[test]
    fn loc_duoi_va_thu_muc() {
        let g = goc("thanh-rieng-thu-loc");
        for p in ["Hợp đồng\\2025\\Bản ký.PDF", "Hợp đồng\\2025\\ghi.txt", "Hợp đồng\\hop dong 2025.docx", "Khác\\2025.pdf", "Khác\\pdf.tar.gz"] {
            let p = std::path::Path::new(&g).join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        std::fs::create_dir(format!("{g}\\thu muc.pdf")).unwrap();
        let k = di_het(&[g.clone()], 2);
        let xem = |k: &Kho, c: &str| {
            let (ds, tong) = tim(k, c);
            assert_eq!(ds.len(), tong, "{c}");
            ds.into_iter().map(|t| t.duong[g.len() + 1..].to_string()).collect::<Vec<_>>()
        };
        let ten = |c: &str| xem(&k, c);
        assert_eq!(ten("ext:pdf"), ["Khác\\2025.pdf", "Hợp đồng\\2025\\Bản ký.PDF"], "thu muc khong co duoi");
        assert_eq!(ten("EXT:.docx;gz"), ["Khác\\pdf.tar.gz", "Hợp đồng\\hop dong 2025.docx"]);
        assert_eq!(ten("*.pdf"), ["Khác\\2025.pdf", "thu muc.pdf", "Hợp đồng\\2025\\Bản ký.PDF"]);
        assert_eq!((ten("b?n*ký*"), ten("?.pdf").len()), (vec!["Hợp đồng\\2025\\Bản ký.PDF".into()], 0));
        // Từ nằm ở tên thư mục cũng tính, nhưng khớp cả câu trong tên thì đứng trước.
        assert_eq!(ten("hop dong 2025"), ["Hợp đồng\\hop dong 2025.docx", "Hợp đồng\\2025"]);
        assert_eq!(ten("hợp đồng ký"), ["Hợp đồng\\2025\\Bản ký.PDF"]);
        // Có lọc thì tên file không cần chứa từ nào.
        assert_eq!(ten("hop dong 2025 ext:txt"), ["Hợp đồng\\2025\\ghi.txt"]);
        assert_eq!(ten("ext:"), Vec::<String>::new(), "dang go do");
        // File mới có sau lúc đi ổ đĩa cũng theo đúng luật ấy.
        them_moi(format!("{g}\\Hợp đồng\\2025\\ghi.txt"));
        assert_eq!(xem(&Kho::default(), "thanh-rieng-thu-loc hop dong ext:txt"), ["Hợp đồng\\2025\\ghi.txt"]);
        assert_eq!(xem(&Kho::default(), "thanh-rieng-thu-loc ghi"), ["Hợp đồng\\2025\\ghi.txt"]);
        THEM.lock().unwrap().retain(|p, _| !p.starts_with(&g));
        std::fs::remove_dir_all(g).unwrap();
    }

    #[test]
    fn nghe_file_moi() {
        let g = goc("thanh-rieng-thu-nghe");
        std::fs::create_dir_all(format!("{g}\\ngoai\\trong")).unwrap();
        std::fs::write(format!("{g}\\ngoai\\trong\\tr-thu-1.txt"), "").unwrap();
        std::fs::create_dir(format!("{g}\\nghe")).unwrap();
        let canh = Canh::moi(&format!("{g}\\nghe")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(format!("{g}\\nghe\\tr-thu-2.txt"), "").unwrap();
        std::fs::rename(format!("{g}\\ngoai"), format!("{g}\\nghe\\doi ten")).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let ds = tim(&Kho::default(), "tr-thu").0.into_iter().map(|t| t.duong[g.len()..].to_string()).collect::<Vec<_>>();
        assert_eq!(ds, ["\\nghe\\doi ten\\trong\\tr-thu-1.txt", "\\nghe\\tr-thu-2.txt"]);
        NGUNG.store(true, Relaxed);
        drop(canh);
        std::fs::remove_dir_all(g).unwrap();
    }

    /// Người dùng dặn ghi ổ đĩa ít nhất có thể: đi qua thư mục không được đổi giờ xem của nó.
    #[test]
    fn khong_ghi_gio_xem() {
        use std::os::windows::fs::MetadataExt;
        let g = goc("thanh-rieng-thu-gio");
        std::fs::create_dir_all(format!("{g}\\con")).unwrap();
        let cu = 133_000_000_000_000_000u64;
        unsafe {
            let h = CreateFileW(&HSTRING::from(&g), FILE_WRITE_ATTRIBUTES.0, FILE_SHARE_READ, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None).unwrap();
            SetFileTime(h, None, Some(&FILETIME { dwLowDateTime: cu as u32, dwHighDateTime: (cu >> 32) as u32 }), None).unwrap();
            CloseHandle(h).unwrap();
        }
        assert_eq!(di_het(&[g.clone()], 1).muc.len(), 2);
        assert_eq!(std::fs::symlink_metadata(&g).unwrap().last_access_time(), cu);
        std::fs::remove_dir_all(g).unwrap();
    }

    /// Đi hết các ổ của máy này (hay chỉ thư mục `O`) rồi tìm thử, chỉ đọc: cargo test tim_file::tests::may_that --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn may_that() {
        let o = std::env::var("O").map_or_else(|_| cac_o(), |o| vec![o]);
        let t = std::time::Instant::now();
        // `ADMIN=1`: lấy qua phần quyền admin đã cài, như app thật.
        ADMIN.store(std::env::var("ADMIN").is_ok(), Relaxed);
        let k = nap(&o, 6);
        let thu_muc = k.muc.iter().filter(|m| m.co & THU_MUC != 0).count();
        println!("{o:?}: {} muc, {thu_muc} thu muc, {} cai co dau, {:?}, {} MB", k.muc.len(), CO_DAU.lock().unwrap().len(), t.elapsed(), (k.chu.len() + k.muc.len() * size_of::<Muc>()) >> 20);
        let mut nhom = HashMap::<String, usize>::new();
        for d in CO_DAU.lock().unwrap().iter() {
            *nhom.entry(d.split('\\').take(3).collect::<Vec<_>>().join("\\")).or_default() += 1;
        }
        let mut nhom: Vec<_> = nhom.into_iter().collect();
        nhom.sort_by_key(|n| std::cmp::Reverse(n.1));
        println!("  co dau nhieu nhat: {:?}", &nhom[..nhom.len().min(12)]);
        for c in ["a", "cmd", "hop dong", "a e", "ext:pdf", "*.pdf", "windows a ext:dll", "khong-co-file-nao-ten-nay"] {
            let t = std::time::Instant::now();
            let (ds, tong) = tim(&k, c);
            println!("  {c:?}: {tong} khop, dua ra {}, {:?}", ds.len(), t.elapsed());
        }
    }
}
