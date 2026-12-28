//! Tìm app đang giữ một file hay một thư mục, bằng Restart Manager của Windows (thứ các bộ cài dùng để biết phải đóng app nào).

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::RestartManager::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, Result};

/// shortcut: thư mục chỉ xem 3000 file đầu; thư mục lớn hơn thì chỉ thẳng file bị kẹt.
const NHIEU: usize = 3000;

/// Số pid của các tiến trình đang mở nó.
pub fn ai_giu(duong: &Path) -> Result<Vec<u32>> {
    let mut file = Vec::new();
    if duong.is_dir() { gom(duong, &mut file) } else { file.push(duong.to_path_buf()) }
    if file.is_empty() {
        return Ok(Vec::new());
    }
    let ten: Vec<HSTRING> = file.iter().map(|f| HSTRING::from(f.as_os_str())).collect();
    let ten: Vec<PCWSTR> = ten.iter().map(|t| PCWSTR(t.as_ptr())).collect();
    let (mut phien, mut khoa) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
    unsafe {
        ok(RmStartSession(&mut phien, None, PWSTR(khoa.as_mut_ptr())))?;
        let kq = ok(RmRegisterResources(phien, Some(&ten), None, None)).and_then(|_| {
            let (mut can, mut ly_do, mut ds) = (0, 0, Vec::<RM_PROCESS_INFO>::new());
            loop {
                let mut co = ds.len() as u32;
                match RmGetList(phien, &mut can, &mut co, Some(ds.as_mut_ptr()), &mut ly_do) {
                    ERROR_MORE_DATA => ds.resize(can as usize + 8, Default::default()), // giữa hai lần hỏi có thể thêm app
                    e => {
                        ok(e)?;
                        return Ok(ds[..co as usize].iter().map(|p| p.Process.dwProcessId).collect());
                    }
                }
            }
        });
        let _ = RmEndSession(phien);
        kq
    }
}

fn ok(e: WIN32_ERROR) -> Result<()> {
    if e == ERROR_SUCCESS { Ok(()) } else { Err(e.to_hresult().into()) }
}

fn gom(thu_muc: &Path, ra: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(thu_muc).into_iter().flatten().flatten() {
        if ra.len() >= NHIEU {
            return;
        }
        match e.file_type() {
            // Lối tắt sang thư mục khác thì không đi theo.
            Ok(t) if t.is_dir() => gom(&e.path(), ra),
            Ok(t) if t.is_file() => ra.push(e.path()),
            _ => {}
        }
    }
}

#[test]
fn thay_chinh_minh_dang_giu() {
    let d = std::env::temp_dir().join("thanh-rieng-thu-giu");
    std::fs::create_dir_all(d.join("con")).unwrap();
    let f = d.join("con").join("tệp thử.txt");
    let mo = std::fs::File::create(&f).unwrap();
    let minh = std::process::id();
    assert!(ai_giu(&f).unwrap().contains(&minh));
    assert!(ai_giu(&d).unwrap().contains(&minh));
    drop(mo);
    assert!(!ai_giu(&f).unwrap().contains(&minh));
    std::fs::remove_dir_all(d).unwrap();
}
