//! Danh sách tên mọi file, và cách đọc nó trong một lượt như Everything: xin Windows đưa thẳng bảng file của ổ NTFS.
//! Việc đó cần quyền admin nên nằm ở `thanh-rieng-may.exe tim`. Tiến trình ấy không nhận lệnh, không ghi ổ đĩa: đọc
//! xong thì gửi danh sách qua một ống chỉ người đang dùng máy đọc được, rồi tự thoát.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::mpsc::{SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, FSCTL_GET_NTFS_VOLUME_DATA, MFT_ENUM_DATA_V0, NTFS_VOLUME_DATA_BUFFER};
use windows::Win32::System::Pipes::*;
use windows::core::{HSTRING, Owned, Result};

use crate::quyen;
use crate::tien_trinh::exe_cua;

pub const THU_MUC: u8 = 1;
/// Nằm trong chỗ của Windows hay của app: xếp sau file của người dùng.
pub const HE_THONG: u8 = 2;
/// Mục không có cha: gốc của một ổ, hoặc mục lạc không nối được về gốc.
pub const KHONG: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Muc {
    pub cha: u32,
    pub dau: u32,
    pub dai: u16,
    pub co: u8,
}

/// Tên nằm nối nhau trong một chuỗi dài, mỗi mục nhớ mục cha: một triệu file chừng 40 MB.
#[derive(Debug, Default, PartialEq)]
pub struct Kho {
    pub chu: String,
    pub muc: Vec<Muc>,
}

impl Kho {
    pub fn ten(&self, m: &Muc) -> &str {
        &self.chu[m.dau as usize..m.dau as usize + m.dai as usize]
    }

    pub fn duong(&self, mut i: u32) -> String {
        let mut ds = Vec::new();
        while i != KHONG {
            let m = &self.muc[i as usize];
            ds.push(self.ten(m));
            i = m.cha;
        }
        ds.reverse();
        ds.join("\\")
    }

    pub fn them(&mut self, cha: u32, ten: &str, co: u8) -> u32 {
        self.muc.push(Muc { cha, dau: self.chu.len() as u32, dai: ten.len() as u16, co });
        self.chu.push_str(ten);
        self.muc.len() as u32 - 1
    }

    pub fn gop(&mut self, k: Kho) {
        let (muc, chu) = (self.muc.len() as u32, self.chu.len() as u32);
        self.muc.extend(k.muc.into_iter().map(|m| Muc { cha: if m.cha == KHONG { KHONG } else { m.cha + muc }, dau: m.dau + chu, ..m }));
        self.chu.push_str(&k.chu);
    }
}

/// Thư mục mà bên trong toàn đồ của Windows, của app hay của bộ công cụ.
pub fn la_he_thong(ten: &str) -> bool {
    ["windows", "program files", "program files (x86)", "programdata", "appdata", "$recycle.bin", "system volume information", "node_modules", "target"].iter().any(|t| ten.eq_ignore_ascii_case(t)) || ten.starts_with('.')
}

/// "C:\\Windows". File trong đó hay mang hai tên (một ở kho cập nhật WinSxS) mà bảng file chỉ đưa ra một, thường là tên
/// ở WinSxS. Vì vậy phần này không lấy từ bảng mà đi thư mục, mất 0,2 giây.
pub fn cho_windows() -> String {
    std::env::var("SystemRoot").unwrap_or_default()
}

/// "C:", "D:"… những ổ cứng nằm trong máy.
pub fn cac_o() -> Vec<String> {
    let co = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| co >> i & 1 != 0).map(|i| format!("{}:", (b'A' + i) as char)).filter(|o| unsafe { GetDriveTypeW(&HSTRING::from(format!("{o}\\"))) } == 3).collect()
}

// ---- đọc bảng file ----

/// Thư mục gốc của ổ NTFS luôn mang số này. Dưới 24 là file riêng của NTFS.
const GOC: usize = 5;
const RIENG: usize = 24;
/// Số thứ tự của dòng nằm ở 6 byte đầu, 2 byte sau là số lần dùng lại.
const SO_DONG: u64 = (1 << 48) - 1;
const LUONG: u64 = 4;

/// Nối các dòng của bảng file thành cây. Dòng của thư mục cha có thể tới sau dòng của con.
struct Gom {
    kho: Kho,
    /// Số trong bảng file ra chỗ trong `kho`. Trong lúc gom thì `Muc::cha` cũng là số trong bảng file.
    cho: Vec<u32>,
}

impl Gom {
    fn moi(o: &str) -> Gom {
        let mut g = Gom { kho: Kho::default(), cho: vec![KHONG; RIENG] };
        g.cho[GOC] = g.kho.them(KHONG, o, THU_MUC);
        g
    }

    /// Nhận một loạt dòng `USN_RECORD_V2` nối nhau.
    fn nhan(&mut self, mut b: &[u8]) {
        let so = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let ngan = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
        while b.len() >= 60 {
            let dai = so(b, 0);
            if dai < 60 || dai > b.len() {
                return;
            }
            let (dong, sau) = b.split_at(dai);
            b = sau;
            // 6 byte đầu là số trong bảng, 2 byte sau là số lần dùng lại. Bảng nhiều hơn 4 tỉ dòng thì chưa có ổ nào.
            let (n, cha) = (so(dong, 8), so(dong, 16));
            let ten = dong.get(ngan(dong, 58)..ngan(dong, 58) + ngan(dong, 56));
            // Hai luồng đọc hai khúc liền nhau thì đưa tới vài dòng trùng ở chỗ giáp.
            let da = self.cho.get(n).is_some_and(|c| *c != KHONG);
            let Some(ten) = ten.filter(|_| ngan(dong, 4) == 2 && n >= RIENG && !da) else { continue };
            let ten: Vec<u16> = ten.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let co = if so(dong, 52) as u32 & FILE_ATTRIBUTE_DIRECTORY.0 != 0 { THU_MUC } else { 0 };
            if self.cho.len() <= n {
                self.cho.resize(n + 1, KHONG);
            }
            self.cho[n] = self.kho.them(cha as u32, &String::from_utf16_lossy(&ten), co);
        }
    }

    /// `bo` là thư mục ở gốc ổ mà những thứ bên trong thì không lấy.
    fn xong(self, bo: &str) -> Kho {
        let Gom { mut kho, cho } = self;
        for m in &mut kho.muc[1..] {
            m.cha = cho.get(m.cha as usize).copied().unwrap_or(KHONG);
        }
        let Kho { chu, muc } = &mut kho;
        // 0 là chưa xem, 1 là đang trên đường đi lên, 2 là xong.
        let mut xem = vec![0u8; muc.len()];
        xem[0] = 2;
        let mut duong = Vec::new();
        for i in 1..muc.len() {
            let mut j = i;
            while j != KHONG as usize && xem[j] == 0 {
                xem[j] = 1;
                duong.push(j);
                j = muc[j].cha as usize;
            }
            // Gặp gốc hay một mục đã nối về gốc thì cả đường này nối được. Còn lại là mục lạc hoặc đi vòng tròn.
            let mut cha = Some(j).filter(|j| *j != KHONG as usize && xem[*j] == 2 && (*j == 0 || muc[*j].cha != KHONG));
            for j in duong.drain(..).rev() {
                xem[j] = 2;
                let la_bo = |c: usize| muc[c].cha == 0 && chu[muc[c].dau as usize..][..muc[c].dai as usize].eq_ignore_ascii_case(bo);
                if let Some(c) = cha.filter(|c| !la_bo(*c)) {
                    let ten = &chu[muc[j].dau as usize..muc[j].dau as usize + muc[j].dai as usize];
                    let rieng = muc[j].co & THU_MUC != 0 && la_he_thong(ten);
                    muc[j].co |= muc[c].co & HE_THONG | if rieng { HE_THONG } else { 0 };
                    cha = Some(j);
                } else {
                    (muc[j].cha, cha) = (KHONG, None);
                }
            }
        }
        kho
    }
}

fn mo_o(o: &str) -> Option<Owned<HANDLE>> {
    unsafe { Some(Owned::new(CreateFileW(&HSTRING::from(format!(r"\\.\{o}")), FILE_GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, Default::default(), None).ok()?)) }
}

/// Đọc bảng file của một ổ, "C:", bằng nhiều luồng, mỗi luồng một khúc. Không phải NTFS hay không có quyền thì thôi, app
/// sẽ tự đi ổ đó.
fn doc_o(o: &str) -> Option<Kho> {
    let mut v = NTFS_VOLUME_DATA_BUFFER::default();
    unsafe { DeviceIoControl(*mo_o(o)?, FSCTL_GET_NTFS_VOLUME_DATA, None, 0, Some((&raw mut v).cast()), size_of_val(&v) as u32, Some(&mut 0), None) }.ok()?;
    let khuc = (v.MftValidDataLength as u64 / v.BytesPerFileRecordSegment.max(1) as u64).div_ceil(LUONG).max(1);
    let (mut g, bo) = (Gom::moi(o), cho_windows());
    std::thread::scope(|s| {
        let (gui, nhan) = sync_channel(16);
        let ds: Vec<_> = (0..LUONG).map(|i| { let gui = gui.clone(); s.spawn(move || doc_khuc(o, i * khuc, if i + 1 == LUONG { u64::MAX } else { (i + 1) * khuc }, gui)) }).collect();
        drop(gui);
        nhan.into_iter().for_each(|b: Vec<u8>| g.nhan(&b));
        ds.into_iter().all(|d| d.join().is_ok_and(|x| x.is_some()))
    })
    .then(|| g.xong(bo.strip_prefix(o).unwrap_or_default().trim_matches('\\')))
}

/// Các dòng từ số `tu` tới trước số `den`. `None` là hỏng giữa chừng.
fn doc_khuc(o: &str, tu: u64, den: u64, gui: SyncSender<Vec<u8>>) -> Option<()> {
    let h = mo_o(o)?;
    let mut tu = MFT_ENUM_DATA_V0 { StartFileReferenceNumber: tu, LowUsn: 0, HighUsn: i64::MAX };
    while tu.StartFileReferenceNumber & SO_DONG < den {
        let (mut n, mut b) = (0, vec![0u8; 1 << 18]);
        match unsafe { DeviceIoControl(*h, FSCTL_ENUM_USN_DATA, Some((&raw const tu).cast()), size_of_val(&tu) as u32, Some(b.as_mut_ptr().cast()), b.len() as u32, Some(&mut n), None) } {
            Err(e) if e.code() == ERROR_HANDLE_EOF.to_hresult() => return Some(()),
            Err(_) => return None,
            Ok(()) => {}
        }
        // Đầu mỗi lượt là chỗ bắt đầu của lượt sau.
        let sau = u64::from_le_bytes(b[..8].try_into().unwrap());
        if n < 8 || sau & SO_DONG <= tu.StartFileReferenceNumber & SO_DONG {
            return None;
        }
        tu.StartFileReferenceNumber = sau;
        b.truncate(n as usize);
        b.drain(..8);
        gui.send(b).ok()?;
    }
    Some(())
}

// ---- gửi và nhận ----

const ONG: &str = r"\\.\pipe\ThanhRieng.Tim";

fn gui(k: &Kho, ra: &mut impl Write) -> std::io::Result<()> {
    ra.write_all(&(k.muc.len() as u32).to_le_bytes())?;
    ra.write_all(&(k.chu.len() as u32).to_le_bytes())?;
    for m in &k.muc {
        let mut o = [0; 11];
        o[..4].copy_from_slice(&m.cha.to_le_bytes());
        o[4..8].copy_from_slice(&m.dau.to_le_bytes());
        o[8..10].copy_from_slice(&m.dai.to_le_bytes());
        o[10] = m.co;
        ra.write_all(&o)?;
    }
    ra.write_all(k.chu.as_bytes())
}

/// Danh sách của một ổ; `None` là đã hết, hoặc bên gửi hỏng giữa chừng.
fn nhan(vao: &mut impl Read) -> Option<Kho> {
    let mut o = [0; 8];
    vao.read_exact(&mut o).ok()?;
    let so = |o: &[u8]| u32::from_le_bytes(o.try_into().unwrap());
    let (n, dai) = (so(&o[..4]), so(&o[4..]));
    let mut muc = Vec::new();
    for _ in 0..n {
        let mut o = [0; 11];
        vao.read_exact(&mut o).ok()?;
        muc.push(Muc { cha: so(&o[..4]), dau: so(&o[4..8]), dai: u16::from_le_bytes([o[8], o[9]]), co: o[10] });
    }
    let mut chu = Vec::new();
    vao.take(dai as u64).read_to_end(&mut chu).ok()?;
    let k = Kho { chu: String::from_utf8(chu).ok()?, muc };
    // Sai một chỗ là app sập lúc tìm, nên xem lại hết trước khi dùng.
    let dung = |m: &Muc| (m.cha == KHONG || m.cha < n) && k.chu.get(m.dau as usize..m.dau as usize + m.dai as usize).is_some();
    (n > 0 && k.muc.iter().all(dung)).then_some(k)
}

/// Phần chạy quyền admin: đọc mọi ổ, gửi từng ổ khi đọc xong.
pub fn chay() -> Result<()> {
    // Không có ai nhận thì đừng nằm lại trong máy.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(120));
        std::process::exit(1);
    });
    let h = unsafe {
        let mut quyen = PSECURITY_DESCRIPTOR::default();
        // Chỉ tài khoản đang dùng máy được đọc, không ai được ghi vào.
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(format!("D:P(A;;GR;;;{})", quyen::ma_nguoi_dung()?)), SDDL_REVISION_1, &mut quyen, None)?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: quyen.0, bInheritHandle: false.into() };
        let h = CreateNamedPipeW(&HSTRING::from(ONG), PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 1 << 20, 0, 0, Some(&sa));
        LocalFree(Some(HLOCAL(quyen.0)));
        if h.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        h
    };
    let mut ra = BufWriter::with_capacity(1 << 20, unsafe { File::from_raw_handle(h.0) });
    let (gui_di, nhan_ve) = channel();
    for o in cac_o() {
        let gui_di = gui_di.clone();
        std::thread::spawn(move || gui_di.send(doc_o(&o)));
    }
    drop(gui_di);
    if let Err(e) = unsafe { ConnectNamedPipe(h, None) }
        && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
    {
        return Err(e);
    }
    for k in nhan_ve.into_iter().flatten() {
        gui(&k, &mut ra)?;
    }
    ra.flush()?;
    // Đóng ống lúc app chưa đọc hết là mất phần cuối.
    ra.get_ref().sync_all()?;
    Ok(())
}

/// Nhờ phần quyền admin đọc bảng file. Ổ nào không có trong kết quả thì phải tự đi.
pub fn lay(mut moi_o: impl FnMut(&Kho)) -> Vec<Kho> {
    if quyen::chay(quyen::TIM).is_err() {
        return Vec::new();
    }
    let luc = Instant::now();
    let ong = loop {
        match File::open(ONG) {
            Ok(f) => break f,
            Err(_) if luc.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(30)),
            Err(_) => return Vec::new(),
        }
    };
    // Phần mềm khác có thể dựng sẵn ống cùng tên để đưa dữ liệu giả: chỉ nghe đúng file nằm trong Program Files.
    let mut ai = 0;
    let _ = unsafe { GetNamedPipeServerProcessId(HANDLE(ong.as_raw_handle()), &mut ai) };
    if !exe_cua(ai).is_some_and(|e| e.eq_ignore_ascii_case(&quyen::ban_cai().to_string_lossy())) {
        return Vec::new();
    }
    let mut ong = BufReader::with_capacity(1 << 20, ong);
    std::iter::from_fn(|| nhan(&mut ong).inspect(&mut moi_o)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dong(n: u64, cha: u64, thu_muc: bool, ten: &str) -> Vec<u8> {
        let ten: Vec<u8> = ten.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let dai = (60 + ten.len()).next_multiple_of(8);
        let mut o = vec![0u8; dai];
        o[..4].copy_from_slice(&(dai as u32).to_le_bytes());
        o[4] = 2;
        // Hai byte cao là số lần dùng lại, không được lẫn vào số trong bảng.
        o[8..16].copy_from_slice(&(n | 7 << 48).to_le_bytes());
        o[16..24].copy_from_slice(&(cha | 9 << 48).to_le_bytes());
        o[52] = if thu_muc { 0x10 } else { 0x20 };
        o[56] = ten.len() as u8;
        o[58] = 60;
        o[60..60 + ten.len()].copy_from_slice(&ten);
        o
    }

    #[test]
    fn noi_thanh_cay_va_gui_di() {
        let mut g = Gom::moi("D:");
        let ds = [
            dong(5, 5, true, "."),
            dong(11, 5, true, "$Extend"),
            dong(30, 11, false, "$ObjId"),
            // Con tới trước cha.
            dong(40, 41, false, "Hợp đồng.docx"),
            dong(41, 5, true, "Công việc"),
            dong(50, 51, false, "lac.txt"),
            dong(60, 61, true, "vong 1"),
            dong(61, 60, true, "vong 2"),
            dong(62, 61, false, "trong vong.txt"),
            dong(70, 71, false, "a.js"),
            dong(71, 41, true, "node_modules"),
            dong(80, 81, false, "cmd.exe"),
            dong(81, 82, true, "WinSxS"),
            dong(82, 5, true, "WINDOWS"),
            dong(83, 82, false, "a.ini"),
            dong(84, 41, true, "Windows"),
            dong(85, 84, false, "b.ini"),
        ];
        g.nhan(&ds[..6].concat());
        g.nhan(&ds[6..].concat());
        let k = g.xong("Windows");
        let thay = |k: &Kho| k.muc.iter().enumerate().filter(|m| m.1.cha != KHONG).map(|(i, m)| (k.duong(i as u32), m.co)).collect::<Vec<_>>();
        let dung = [("D:\\Công việc\\Hợp đồng.docx", 0), ("D:\\Công việc", THU_MUC), ("D:\\Công việc\\node_modules\\a.js", HE_THONG), ("D:\\Công việc\\node_modules", THU_MUC | HE_THONG), ("D:\\WINDOWS", THU_MUC | HE_THONG), ("D:\\Công việc\\Windows", THU_MUC | HE_THONG), ("D:\\Công việc\\Windows\\b.ini", HE_THONG)].map(|d| (d.0.to_string(), d.1));
        assert_eq!(thay(&k), dung);

        let mut b = Vec::new();
        gui(&k, &mut b).unwrap();
        gui(&k, &mut b).unwrap();
        let mut vao = &b[..];
        let (mut mot, hai) = (nhan(&mut vao).unwrap(), nhan(&mut vao).unwrap());
        assert_eq!((&mot, nhan(&mut vao)), (&k, None));
        mot.gop(hai);
        assert_eq!(thay(&mot), [dung.clone(), dung].concat());
        // Đứt giữa chừng hay dữ liệu hỏng thì bỏ, không sập.
        for n in 0..b.len() / 2 {
            assert_eq!(nhan(&mut &b[..n]), None);
        }
        for i in 0..b.len() / 2 {
            let mut x = b[..b.len() / 2].to_vec();
            x[i] ^= 0xFF;
            if let Some(k) = nhan(&mut &x[..]) {
                k.muc.iter().for_each(|m| _ = k.ten(m));
            }
        }
    }

    /// Dòng cụt hay sai độ dài thì dừng, không đọc quá cuối.
    #[test]
    fn dong_hong() {
        let d = dong(40, 5, false, "abc.txt");
        for n in 0..d.len() {
            Gom::moi("C:").nhan(&d[..n]);
        }
        for i in 0..60 {
            let mut x = d.clone();
            (x[i], x[11]) = (0xFF, 0);
            Gom::moi("C:").nhan(&x);
        }
    }

    /// Đọc thật các ổ, phải chạy quyền admin: file.exe bang_file::tests::may_that --ignored --nocapture
    #[test]
    #[ignore]
    fn may_that() {
        for o in cac_o() {
            let t = Instant::now();
            let Some(k) = doc_o(&o) else {
                println!("{o} khong doc duoc bang file, {:?}", t.elapsed());
                continue;
            };
            let lac = k.muc.iter().filter(|m| m.cha == KHONG).count() - 1;
            println!("{o} {} muc, {lac} lac, {:?}, {} MB", k.muc.len(), t.elapsed(), (k.chu.len() + k.muc.len() * size_of::<Muc>()) >> 20);
            for ten in ["notepad.exe", "cmd.exe", "kernel32.dll"] {
                let ds: Vec<_> = k.muc.iter().enumerate().filter(|m| m.1.cha != KHONG && k.ten(m.1).eq_ignore_ascii_case(ten)).map(|m| k.duong(m.0 as u32)).collect();
                println!("   {ten}: {:?}", &ds[..ds.len().min(6)]);
            }
        }
    }
}
