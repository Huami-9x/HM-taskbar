//! Thả file vào viên thuốc, thanh hay bảng để cất tạm lên kệ, và kéo file từ kệ ra chỗ khác.
//! File gốc nằm yên: kệ chỉ nhớ đường dẫn, kéo ra là chép.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use windows::Win32::Foundation::{HWND, POINTL, S_OK};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Ref, Result, implement};

use crate::{App, app};

/// Đang kéo từ kệ ra: thả lại vào app thì không tính.
static DANG_RA: AtomicBool = AtomicBool::new(false);

const TEP: FORMATETC = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };

/// Đường dẫn các file đang được kéo.
fn cac_tep(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut g) = d.GetData(&TEP) else { return Vec::new() };
        let tha = HDROP(g.u.hGlobal.0);
        let ds = (0..DragQueryFileW(tha, u32::MAX, None))
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(tha, i, None) as usize + 1];
                let n = DragQueryFileW(tha, i, Some(&mut b)) as usize;
                String::from_utf16_lossy(&b[..n])
            })
            .collect();
        ReleaseStgMedium(&mut g);
        ds
    }
}

#[implement(IDropTarget)]
struct Dich(AtomicU32);

impl IDropTarget_Impl for Dich_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, hieu: *mut DROPEFFECT) -> Result<()> {
        let co = !DANG_RA.load(Relaxed) && d.as_ref().is_some_and(|d| unsafe { d.QueryGetData(&TEP) } == S_OK);
        // Chỉ nhận kiểu chép hay lối tắt: nhận kiểu dời đi thì bên kia có thể xoá file gốc.
        let cho = unsafe { *hieu };
        let nhan = [DROPEFFECT_COPY, DROPEFFECT_LINK].into_iter().find(|e| co && cho.contains(*e)).unwrap_or(DROPEFFECT_NONE);
        self.0.store(nhan.0, Relaxed);
        unsafe { *hieu = nhan };
        if nhan != DROPEFFECT_NONE {
            app(|a| a.keo_qua(true));
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, hieu: *mut DROPEFFECT) -> Result<()> {
        unsafe { *hieu = DROPEFFECT(self.0.load(Relaxed)) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        app(|a| a.keo_qua(false));
        Ok(())
    }

    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, hieu: *mut DROPEFFECT) -> Result<()> {
        let nhan = DROPEFFECT(self.0.load(Relaxed));
        unsafe { *hieu = nhan };
        let tep = d.as_ref().filter(|_| nhan != DROPEFFECT_NONE).map(cac_tep).unwrap_or_default();
        app(|a| {
            a.keo_qua(false);
            if !tep.is_empty() {
                a.cat_vao_ke(tep);
            }
        });
        Ok(())
    }
}

/// Cho phép thả file vào cửa sổ này. Luồng phải gọi `OleInitialize` trước.
pub fn nhan_tep(h: HWND) {
    let d: IDropTarget = Dich(AtomicU32::new(0)).into();
    let _ = unsafe { RegisterDragDrop(h, &d) };
}

fn goi_tep(tep: &[String]) -> Result<IDataObject> {
    unsafe {
        let ds: Vec<*const ITEMIDLIST> = tep.iter().map(|t| ILCreateFromPathW(&HSTRING::from(t)).cast_const()).filter(|p| !p.is_null()).collect();
        // Qua mảng mục của Explorer thì các file nằm ở nhiều thư mục khác nhau cũng gói chung được.
        let d = SHCreateShellItemArrayFromIDLists(&ds).and_then(|m| m.BindToHandler(None, &BHID_DataObject));
        ds.into_iter().for_each(|p| ILFree(Some(p)));
        d
    }
}

/// Bắt đầu kéo các file này; trở về khi người dùng đã thả. Không gọi trong lúc đang giữ `App`.
pub fn keo_ra(h: HWND, tep: &[String]) {
    let Ok(d) = goi_tep(tep) else { return };
    DANG_RA.store(true, Relaxed);
    let _ = unsafe { SHDoDragDrop(Some(h), &d, None, DROPEFFECT_COPY | DROPEFFECT_LINK) };
    DANG_RA.store(false, Relaxed);
}

impl App {
    fn keo_qua(&mut self, co: bool) {
        self.vien.keo = co;
        self.xem_vien();
        if co {
            self.xem_ke();
        }
    }

    pub fn cat_vao_ke(&mut self, tep: Vec<String>) {
        let n = tep.len();
        let ten = tep[0].rsplit('\\').next().unwrap_or_default().to_string();
        self.so.d.cat(tep);
        self.luu_so();
        if !self.xem_ke() {
            self.nhan(&if n == 1 { format!("Đã cất {ten}") } else { format!("Đã cất {n} file") }, "Mở bảng thông báo, chọn Kệ file để kéo ra", "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dong_goi_roi_doc_lai() {
        unsafe { OleInitialize(None) }.unwrap();
        let f = [std::env::temp_dir().join("thử kéo 1.txt"), std::env::temp_dir()].map(|p| p.to_string_lossy().trim_end_matches('\\').to_string());
        std::fs::write(&f[0], "x").unwrap();
        let ds = cac_tep(&goi_tep(&[f[0].clone(), "C:\\khong co file nay.txt".into(), f[1].clone()]).unwrap());
        std::fs::remove_file(&f[0]).unwrap();
        // Đường dẫn tạm có thể là kiểu ngắn (NGUYEN~1), nên chỉ so tên.
        let ten = |t: &String| t.rsplit('\\').next().unwrap().to_lowercase();
        assert_eq!(ds.iter().map(ten).collect::<Vec<_>>(), f.iter().map(ten).collect::<Vec<_>>());
    }
}
