//! Một số app (Telegram, trình duyệt, app có nội dung cần bảo vệ) đặt cờ không cho chụp màn hình
//! lên cửa sổ của chúng (`WDA_EXCLUDEFROMCAPTURE` hoặc `WDA_MONITOR`), nên ảnh chụp bỏ trống hoặc đen
//! chỗ ấy. Trước khi chép màn hình, gỡ tạm cờ ngay trong tiến trình của app đó, chụp xong trả lại
//! y như cũ. Chỉ đụng tới tiến trình 64-bit mở được, không sửa file nào.

use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND, LPARAM, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW, GetProcAddress,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx, VirtualProtectEx,
};
use windows::Win32::System::Threading::{
    CreateRemoteThread, GetCurrentProcessId, IsWow64Process, OpenProcess, PROCESS_CREATE_THREAD, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowDisplayAffinity, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::{BOOL, PCWSTR, s, w};

/// `(chỗ của SetWindowDisplayAffinity trong DLL, tên file DLL)` ở tiến trình này.
/// Chỗ trong DLL giống nhau mọi tiến trình cùng kiến trúc, nên cộng với gốc DLL bên kia ra hàm bên đó.
fn ham_va_dll() -> Option<(usize, String)> {
    unsafe {
        let dll = GetModuleHandleW(w!("user32.dll")).ok()?;
        let ham = GetProcAddress(dll, s!("SetWindowDisplayAffinity"))?;
        let dia = ham as usize;
        let mut goc = HMODULE::default();
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(dia as *const u16), &mut goc).ok()?;
        let mut ten = [0u16; 260];
        let n = GetModuleFileNameW(Some(goc), &mut ten) as usize;
        if n == 0 || n >= ten.len() {
            return None;
        }
        let duong = String::from_utf16_lossy(&ten[..n]);
        Some((dia - goc.0 as usize, duong.rsplit(['\\', '/']).next()?.to_string()))
    }
}

/// Gốc của DLL tên `ten` trong tiến trình `pid`.
unsafe fn goc_dll(pid: u32, ten: &str) -> Option<usize> {
    unsafe {
        let chup = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid).ok()?;
        let mut e: MODULEENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<MODULEENTRY32W>() as u32;
        let mut goc = None;
        let mut con = Module32FirstW(chup, &mut e).is_ok();
        while con {
            let ten_e = String::from_utf16_lossy(&e.szModule);
            if ten_e.trim_end_matches('\0').eq_ignore_ascii_case(ten) {
                goc = Some(e.modBaseAddr as usize);
                break;
            }
            con = Module32NextW(chup, &mut e).is_ok();
        }
        let _ = CloseHandle(chup);
        goc
    }
}

/// Mẩu mã x64 gọi `SetWindowDisplayAffinity(hwnd, muc)`: `mov rdx, muc; jmp qword ptr [rip+0]; địa chỉ hàm`.
/// `hwnd` đi vào qua tham số luồng.
fn ma_goi(ham: usize, muc: u32) -> [u8; 24] {
    let mut ma = [0u8; 24];
    ma[..2].copy_from_slice(&[0x48, 0xBA]);
    ma[2..10].copy_from_slice(&(muc as u64).to_le_bytes());
    ma[10..16].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    ma[16..24].copy_from_slice(&(ham as u64).to_le_bytes());
    ma
}

/// Gọi `SetWindowDisplayAffinity(hwnd, muc)` ngay trong tiến trình `h`.
unsafe fn goi(h: HANDLE, ham: usize, hwnd: HWND, muc: u32) -> bool {
    unsafe {
        let ma = ma_goi(ham, muc);
        let mem = VirtualAllocEx(h, None, ma.len(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if mem.is_null() {
            return false;
        }
        let mut xong = false;
        let mut cu = PAGE_PROTECTION_FLAGS(0);
        if WriteProcessMemory(h, mem, ma.as_ptr().cast(), ma.len(), None).is_ok() && VirtualProtectEx(h, mem, ma.len(), PAGE_EXECUTE_READ, &mut cu).is_ok() {
            let dau: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(mem);
            if let Ok(th) = CreateRemoteThread(h, None, 0, Some(dau), Some(hwnd.0 as *const c_void), 0, None) {
                xong = WaitForSingleObject(th, 2000) == WAIT_OBJECT_0;
                let _ = CloseHandle(th);
            }
        }
        let _ = VirtualFreeEx(h, mem, 0, MEM_RELEASE);
        xong
    }
}

extern "system" fn quet(h: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let ds = &mut *(l.0 as *mut Vec<(HWND, u32, u32)>);
        let (mut pid, mut muc) = (0u32, 0u32);
        if IsWindowVisible(h).as_bool()
            && GetWindowDisplayAffinity(h, &mut muc).is_ok()
            && muc != 0
            && GetWindowThreadProcessId(h, Some(&mut pid)) != 0
            && pid != GetCurrentProcessId()
        {
            ds.push((h, pid, muc));
        }
    }
    true.into()
}

/// Các cửa sổ đang bị gỡ cờ. Bỏ ra (hoặc hết phạm vi) thì trả cờ lại ngay.
pub struct MoChe {
    /// (tiến trình, địa chỉ hàm trong tiến trình ấy, cửa sổ, cờ cũ)
    ds: Vec<(HANDLE, usize, HWND, u32)>,
}

impl MoChe {
    pub fn mo() -> MoChe {
        let mut ra = MoChe { ds: Vec::new() };
        let Some((lech, ten_dll)) = ham_va_dll() else { return ra };
        unsafe {
            let mut goc: Vec<(HWND, u32, u32)> = Vec::new();
            let _ = EnumWindows(Some(quet), LPARAM(&raw mut goc as isize));
            let mut theo_pid: Vec<(u32, Vec<(HWND, u32)>)> = Vec::new();
            for (h, pid, muc) in goc {
                match theo_pid.iter_mut().find(|(p, _)| *p == pid) {
                    Some((_, ds)) => ds.push((h, muc)),
                    None => theo_pid.push((pid, vec![(h, muc)])),
                }
            }
            for (pid, ds) in theo_pid {
                let quyen = PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ;
                let Ok(h) = OpenProcess(quyen, false, pid) else { continue };
                let mut wow = BOOL(0);
                let ham = (IsWow64Process(h, &mut wow).is_ok() && !wow.as_bool()).then(|| goc_dll(pid, &ten_dll).map(|b| b + lech)).flatten();
                let Some(ham) = ham else {
                    let _ = CloseHandle(h);
                    continue;
                };
                let mut giu = false;
                for (hwnd, muc) in ds {
                    let mut bay_gio = 0u32;
                    if goi(h, ham, hwnd, 0) && GetWindowDisplayAffinity(hwnd, &mut bay_gio).is_ok() && bay_gio == 0 {
                        ra.ds.push((h, ham, hwnd, muc));
                        giu = true;
                    }
                }
                if !giu {
                    let _ = CloseHandle(h);
                }
            }
        }
        ra
    }
}

impl Drop for MoChe {
    fn drop(&mut self) {
        for (h, ham, hwnd, muc) in self.ds.drain(..) {
            unsafe {
                let _ = goi(h, ham, hwnd, muc);
                let _ = CloseHandle(h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ma_goi_dung_be() {
        let m = ma_goi(0x1122334455667788, 0x11);
        assert_eq!(m[..2], [0x48, 0xBA]);
        assert_eq!(m[2..10], 0x11u64.to_le_bytes());
        assert_eq!(m[10..16], [0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(m[16..24], 0x1122334455667788u64.to_le_bytes());
    }

    #[test]
    fn ham_nam_trong_dll() {
        let (lech, ten) = ham_va_dll().expect("khong tim thay SetWindowDisplayAffinity");
        assert!(lech > 0 && lech < 0x10000000, "lech {lech}");
        assert!(ten.eq_ignore_ascii_case("user32.dll") || ten.eq_ignore_ascii_case("win32u.dll"), "ten {ten}");
    }
}
