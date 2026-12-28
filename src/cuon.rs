//! Chụp cuộn trang: lăn chuột trong vùng đã chọn, chụp từng nhịp rồi ghép thành một ảnh dài. Ảnh chỉ nằm trong RAM.
//! Cách giữ phần đầu và chân trang đứng yên theo SkyfSnap (MIT, Copyright (c) 2027 @skyf.vn); cách tìm chỗ nối thì viết lại.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};
use windows::core::Result;

use crate::anh_chup::{Tam, cao, chup, rong};

/// Ảnh dài hơn nữa thì nhiều app không mở nổi, mà RAM cũng tốn vài trăm MB.
const CAO_NHAT: usize = 20_000;

/// Hai dòng khác nhau bao nhiêu, trung bình mỗi kênh màu, xem ở 64 chỗ.
fn khac(a: &[u8], b: &[u8]) -> u32 {
    let buoc = (a.len() / 4 / 64).max(1) * 4;
    let (mut tong, mut so) = (0, 0);
    for i in (0..a.len()).step_by(buoc) {
        tong += (0..3).map(|k| a[i + k].abs_diff(b[i + k]) as u32).sum::<u32>();
        so += 3;
    }
    tong / so
}

struct Ghep {
    /// Byte mỗi dòng.
    dong: usize,
    truoc: Vec<u8>,
    ra: Vec<u8>,
    /// Số dòng đứng yên ở đầu và ở chân, biết được sau lần lăn đầu tiên.
    yen: Option<(usize, usize)>,
}

impl Ghep {
    fn moi(rong: usize, dau: Vec<u8>) -> Ghep {
        Ghep { dong: rong * 4, truoc: dau, ra: Vec::new(), yen: None }
    }

    /// Thêm một nhịp. Trả về false khi trang không cuộn thêm, hoặc không nhận ra chỗ nối.
    fn them(&mut self, nay: Vec<u8>) -> bool {
        let n = self.dong;
        let cao = nay.len() / n;
        let d = |t: &[u8], y: usize| y * n..(y + 1) * n.min(t.len());
        let giong = |a: usize, b: usize| khac(&self.truoc[d(&self.truoc, a)], &nay[d(&nay, b)]) <= 2;
        let (dau, chan) = self.yen.unwrap_or_else(|| {
            let nua = cao * 35 / 100;
            let dau = (0..nua).take_while(|y| giong(*y, *y)).count();
            (dau, (0..nua).take_while(|y| giong(cao - 1 - y, cao - 1 - y)).count())
        });
        let cuoi = cao - chan;
        // Độ dời đúng làm mọi dòng của phần chung khớp nhau. So cả phần chung chứ không so một dải,
        // vì trang có nhiều khoảng trắng thì dải nào cũng giống dải nào.
        let mut tot: Option<(u32, usize)> = None;
        for doi in 0..(cuoi - dau) * 85 / 100 {
            let han = tot.map_or(u32::MAX, |t| t.0);
            let (mut tong, so) = (0u32, (cuoi - dau - doi) as u32);
            for y in dau..cuoi - doi {
                tong += khac(&self.truoc[d(&self.truoc, y + doi)], &nay[d(&nay, y)]) * 1000 / so;
                if tong >= han {
                    break;
                }
            }
            if tong < han {
                tot = Some((tong, doi));
            }
        }
        // Quá 6 trên 255 trung bình mỗi điểm là không phải cùng một nội dung.
        let Some((_, doi)) = tot.filter(|t| t.0 < 6000 && t.1 > 0) else { return false };
        if self.yen.is_none() {
            self.yen = Some((dau, chan));
            self.ra = self.truoc[..cuoi * n].to_vec();
        }
        self.ra.extend_from_slice(&nay[(cuoi - doi) * n..cuoi * n]);
        self.truoc = nay;
        true
    }

    /// Ảnh dài, có chân trang ở cuối.
    fn xong(mut self) -> Vec<u8> {
        match self.yen {
            None => self.truoc,
            Some((_, chan)) => {
                self.ra.extend_from_slice(&self.truoc[self.truoc.len() - chan * self.dong..]);
                self.ra
            }
        }
    }
}

/// Chờ trang cuộn xong rồi chụp: hai lần chụp liền nhau giống hệt thì coi là đã đứng yên.
fn chup_yen(r: &RECT) -> Result<Vec<u8>> {
    let tu = Instant::now();
    let mut cu = chup(r)?.diem().to_vec();
    loop {
        std::thread::sleep(Duration::from_millis(60));
        let nay = chup(r)?.diem().to_vec();
        if nay == cu || tu.elapsed() > Duration::from_millis(700) {
            return Ok(nay);
        }
        cu = nay;
    }
}

/// Chụp cho tới khi hết trang hoặc người dùng bấm Esc. `r` là toạ độ màn hình.
pub fn chup_dai(r: &RECT) -> Result<Tam> {
    let mut cu = POINT::default();
    let mut g = Ghep::moi(rong(r) as usize, chup_yen(r)?);
    let giua = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
    unsafe {
        let _ = GetCursorPos(&mut cu);
        let _ = SetCursorPos(giua.x, giua.y);
        GetAsyncKeyState(VK_ESCAPE.0 as i32); // quên những lần bấm trước đó
    }
    // Bấm Esc lúc nào cũng tính, kể cả khi đã nhả. Dời chuột đi là muốn lấy lại máy: lăn tiếp sẽ cuộn nhầm app khác.
    let dung = || unsafe {
        let mut p = POINT::default();
        GetAsyncKeyState(VK_ESCAPE.0 as i32) != 0 || GetCursorPos(&mut p).is_ok() && (p.x - giua.x).abs() + (p.y - giua.y).abs() > 8
    };
    // Vùng thấp thì lăn ít thôi, kẻo hai nhịp không còn phần chung để nối.
    let nac = if cao(r) < 500 { -120 } else { -360 };
    let mut truot = 0;
    while truot < 2 && g.ra.len() / g.dong < CAO_NHAT && !dung() {
        let lan = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: nac as u32, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() } } };
        unsafe { SendInput(&[lan], size_of::<INPUT>() as i32) };
        std::thread::sleep(Duration::from_millis(80));
        // Giữa chừng không chụp được nữa (khoá máy, hộp UAC) thì giữ phần đã có.
        let Ok(nay) = chup_yen(r) else { break };
        truot = if g.them(nay) { 0 } else { truot + 1 };
    }
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        if (p.x - giua.x).abs() + (p.y - giua.y).abs() <= 8 {
            let _ = SetCursorPos(cu.x, cu.y);
        }
    }
    let ra = g.xong();
    let mut t = Tam::moi(rong(r), (ra.len() / 4) as i32 / rong(r))?;
    t.diem().copy_from_slice(&ra);
    t.diem().chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RONG: usize = 80;

    /// Trang thử: cứ 40 dòng có 6 dòng chữ, còn lại trắng. `dau` và `chan` là phần đứng yên.
    fn khung(cuon: usize, cao: usize, dau: usize, chan: usize) -> Vec<u8> {
        let mut o = Vec::new();
        for y in 0..cao {
            let v = y + cuon;
            for x in 0..RONG {
                let m = if y < dau { 40 } else if y >= cao - chan { 90 } else if v % 40 < 6 { ((v / 40 * 37 + x * 13 + v % 40 * 5) % 200) as u8 } else { 255 };
                o.extend([m, m, m, 255]);
            }
        }
        o
    }

    fn ghep(cuon: &[usize], cao: usize, dau: usize, chan: usize) -> (Vec<bool>, Vec<u8>) {
        let mut g = Ghep::moi(RONG, khung(cuon[0], cao, dau, chan));
        let kq = cuon[1..].iter().map(|c| g.them(khung(*c, cao, dau, chan))).collect();
        (kq, g.xong())
    }

    #[test]
    fn ghep_dung_tung_dong() {
        // Cuộn không đều, có đầu và chân trang đứng yên: ảnh ghép phải y như chụp một lần trang dài.
        let (kq, ra) = ghep(&[0, 90, 170, 300, 305], 240, 20, 12);
        assert_eq!(kq, [true; 4]);
        assert_eq!(ra.len() / RONG / 4, 240 + 305);
        assert!(ra == khung(0, 240 + 305, 20, 12), "khong lap, khong mat dong nao");
        assert!(ghep(&[0, 100], 240, 0, 0).1 == khung(0, 340, 0, 0));
    }

    #[test]
    fn het_trang_hay_trang_khac_thi_dung() {
        let (kq, ra) = ghep(&[0, 100, 100], 240, 0, 0);
        assert_eq!((kq, ra.len() / RONG / 4), (vec![true, false], 340));
        assert_eq!(ghep(&[0, 0], 240, 0, 0).1.len() / RONG / 4, 240, "trang khong cuon duoc thi van co anh");
        let mut g = Ghep::moi(RONG, khung(0, 240, 0, 0));
        let la: Vec<u8> = (0..RONG * 240 * 4).map(|i| (i * 7919 % 251) as u8).collect();
        assert!(!g.them(la), "noi dung khac han thi khong ghep bua");
    }
}
