//! Đọc nhiệt độ CPU Intel qua driver PawnIO, chạy trong một tiến trình riêng có quyền admin.
//! Chỉ gọi `ioctl_read_msr`, không gọi hàm ghi nào. Đưa ra đúng một con số cho thanh, không nhận lệnh.

use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
use windows::core::{HRESULT, s, w};

use crate::quyen::TIN_NHIET;

type Mo = unsafe extern "system" fn(*mut HANDLE) -> HRESULT;
type Nap = unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT;
type Chay = unsafe extern "system" fn(HANDLE, *const u8, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT;

const NGUONG: u64 = 0x1A2;
const CA_CPU: u64 = 0x1B1;

struct May {
    h: HANDLE,
    chay: Chay,
    nguong: i64,
}

impl May {
    /// Mô-đun có chữ ký của PawnIO nạp thẳng từ bộ nhớ, driver tự kiểm chữ ký.
    fn mo() -> Option<May> {
        unsafe {
            if std::arch::x86_64::__cpuid(0).ebx != u32::from_le_bytes(*b"Genu") {
                return None; // mô-đun này chỉ dành cho Intel
            }
            let d = LoadLibraryW(w!(r"C:\Program Files\PawnIO\PawnIOLib.dll")).ok()?;
            let mo: Mo = std::mem::transmute(GetProcAddress(d, s!("pawnio_open"))?);
            let nap: Nap = std::mem::transmute(GetProcAddress(d, s!("pawnio_load"))?);
            let chay: Chay = std::mem::transmute(GetProcAddress(d, s!("pawnio_execute"))?);
            let mo_dun = include_bytes!("../ngoai/pawnio/IntelMSR.bin");
            let mut h = HANDLE::default();
            mo(&mut h).ok().ok()?;
            nap(h, mo_dun.as_ptr(), mo_dun.len()).ok().ok()?;
            let mut m = May { h, chay, nguong: 0 };
            m.nguong = (m.doc(NGUONG)? >> 16 & 0xFF) as i64;
            Some(m)
        }
    }

    fn doc(&self, thanh_ghi: u64) -> Option<u64> {
        let (mut o, mut n) = (0u64, 0usize);
        unsafe { (self.chay)(self.h, c"ioctl_read_msr".as_ptr().cast(), &thanh_ghi, 1, &mut o, 1, &mut n) }.is_ok().then_some(o)
    }

    fn nhiet(&self) -> Option<i64> {
        do_c(self.nguong, self.doc(CA_CPU)?)
    }
}

/// CPU chỉ cho biết còn cách ngưỡng nóng nhất bao nhiêu độ.
fn do_c(nguong: i64, gia_tri: u64) -> Option<i64> {
    Some(nguong - (gia_tri >> 16 & 0x7F) as i64).filter(|t| (1..=125).contains(t))
}

/// Mỗi giây gửi trung bình ba lần đọc gần nhất. Thanh tắt quá năm giây thì tự thoát.
pub fn chay() {
    unsafe {
        let Ok(_khoa) = CreateMutexW(None, false, w!("ThanhRieng.Nhiet")) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let may = May::mo();
        let (mut vang, mut ba) = (0, Vec::new());
        while vang < 5 {
            match FindWindowW(w!("ThanhRieng.Thanh"), None) {
                Ok(h) => {
                    vang = 0;
                    ba.extend(may.as_ref().and_then(May::nhiet));
                    if ba.len() > 3 {
                        ba.remove(0);
                    }
                    let tb = if ba.is_empty() { 0 } else { (ba.iter().sum::<i64>() as f32 / ba.len() as f32).round() as usize };
                    let _ = PostMessageW(Some(h), TIN_NHIET, WPARAM(tb), LPARAM(0));
                    if may.is_none() {
                        return;
                    }
                }
                Err(_) => vang += 1,
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tinh_do_c() {
        assert_eq!((do_c(100, 46 << 16), do_c(100, 0x8800_0000 | 40 << 16 | 0xFFFF)), (Some(54), Some(60)));
        assert_eq!((do_c(0, 5 << 16), do_c(255, 0)), (None, None), "so vo ly thi bo");
    }
}
