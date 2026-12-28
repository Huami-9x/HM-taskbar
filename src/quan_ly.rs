#![windows_subsystem = "windows"]
//! File chạy thứ ba: trang quản lý máy, tiến trình đo nhiệt độ CPU, phần đọc bảng file, và phần cài hay gỡ quyền admin.
//! Tách khỏi app chính để app chính không bao giờ cần quyền admin.

#[allow(dead_code)] // phần nhận là của app chính
mod bang_file;
#[allow(dead_code)] // các phần dùng chung với app chính, ở đây chỉ dùng một ít
mod cai_dat;
mod giu_file;
#[allow(dead_code)]
mod hinh;
mod khoi_dong;
#[allow(dead_code)] // phần ghi là của app chính
mod lich_su;
#[allow(dead_code)]
mod mau;
#[allow(dead_code)]
mod may;
mod nhiet;
#[allow(dead_code)] // phần tự chạy là của app chính
mod quyen;
#[allow(dead_code)]
mod tien_trinh;
mod trang_lich_su;
mod trang_may;
#[allow(dead_code)]
mod ve;

use tien_trinh::Id;

fn main() {
    let doi: Vec<String> = std::env::args().skip(1).collect();
    let kq = match doi.first().map_or(quyen::TRANG, String::as_str) {
        quyen::NHIET => {
            nhiet::chay();
            Ok(())
        }
        // Hỏng giữa chừng thì dọn sạch, không để lại nửa vời.
        "dat" => {
            let co = |i: usize| doi.get(i).is_some_and(|v| v == "1");
            quyen::dat(co(1), co(2), co(3)).inspect_err(|_| _ = quyen::go())
        }
        "go" => quyen::go(),
        quyen::TIM => bang_file::chay(),
        "dong" => {
            let ds: Vec<Id> = doi[1..].iter().filter_map(|s| doc_id(s)).collect();
            std::process::exit(tien_trinh::ket_thuc(&ds) as i32);
        }
        // Windows gọi thay Task Manager. Trang hỏng thì mở Task Manager thật, không để người dùng tay trắng.
        quyen::THAY => if !quyen::co_admin() && quyen::chay(quyen::TRANG).is_ok() { Ok(()) } else { trang_may::chay(false).or_else(|_| quyen::task_manager_goc()) },
        v => trang_may::chay(v == "trang-thay"),
    };
    if let Err(e) = kq {
        std::process::exit(e.code().0);
    }
}

/// "1234:133…" là pid và giờ tạo.
fn doc_id(s: &str) -> Option<Id> {
    let (pid, tao) = s.split_once(':')?;
    Some(Id { pid: pid.parse().ok()?, tao: tao.parse().ok()? })
}

#[test]
fn doc_id_trong_lenh() {
    assert_eq!(doc_id("12:34"), Some(Id { pid: 12, tao: 34 }));
    assert_eq!((doc_id("12"), doc_id("a:1"), doc_id("1:-2")), (None, None, None));
}
