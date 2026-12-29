//! Hạn mức của các AI: đã dùng bao nhiêu phần trăm, bao giờ được làm mới; DeepSeek thì còn bao nhiêu tiền.
//! Claude Code và Codex: đọc những gì hai app đó tự ghi ra máy. Antigravity và DeepSeek: chỉ hỏi khi người dùng bấm,
//! và một lần lúc mở app, bằng chính lệnh của chúng. Không mở file đăng nhập, không đọc khoá API, không ghi gì xuống ổ đĩa.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Data::Json::JsonObject;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS};
use windows::core::{HSTRING, h};

#[derive(Clone, Debug, PartialEq)]
pub struct Muc {
    /// "5 giờ", "Tuần", "30 ngày".
    pub ten: String,
    /// Phần trăm đã dùng.
    pub dung: u32,
    /// Lúc được làm mới, giây tính từ 1970 theo giờ quốc tế. Không rõ thì là `i64::MAX`.
    pub lam_moi: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ai {
    pub ten: &'static str,
    /// DeepSeek thì trống: nó tính tiền theo lượng dùng.
    pub muc: Vec<Muc>,
    /// "còn 8.15 CNY".
    pub tien: String,
    /// Số này lấy lúc nào, cùng đơn vị với `lam_moi`.
    pub luc: i64,
}

impl Muc {
    /// Phần trăm còn lại.
    pub fn con(&self) -> u32 {
        100u32.saturating_sub(self.dung)
    }
}

impl Ai {
    /// Phần trăm còn lại của mức 5 giờ, nhiều nhóm thì lấy nhóm gần hết nhất. AI không có mức 5 giờ thì xét mọi mức.
    pub fn con_lai(&self) -> u32 {
        let it_nhat = |chi_5_gio: bool| self.muc.iter().filter(|m| !chi_5_gio || m.ten.ends_with("5 giờ")).map(Muc::con).min();
        it_nhat(true).or_else(|| it_nhat(false)).unwrap_or(0)
    }

    /// Hạn mức tuần đã đỏ: còn 20% trở xuống. Mức tuần riêng của một model ("Tuần, Opus") không tính, vì model khác vẫn dùng được.
    pub fn tuan_do(&self) -> bool {
        self.muc.iter().any(|m| (m.ten == "Tuần" || m.ten.ends_with(", tuần")) && m.con() <= 20)
    }

    /// Qua giờ làm mới thì phần đã dùng về 0, dù app kia chưa ghi số mới.
    fn tai(mut self, nay: i64) -> Ai {
        self.muc.iter_mut().filter(|m| m.lam_moi <= nay).for_each(|m| m.dung = 0);
        self
    }
}

/// Thứ tự này cũng là thứ tự của `Tin::Chon` và của `AI`.
pub const TEN: [&str; 4] = ["Claude", "Codex", "Antigravity", "DeepSeek"];

/// Đang chờ các AI trả lời.
pub static DANG_HOI: AtomicBool = AtomicBool::new(false);

/// Chỉ gồm AI được chọn hiện và có số đọc được.
pub static AI: Mutex<Vec<Ai>> = Mutex::new(Vec::new());

pub enum Tin {
    /// Hiện AI nào.
    Chon([bool; 4]),
    /// Người dùng bấm vào: hỏi lại ngay.
    Hoi,
}

/// `bao` được gọi mỗi khi `AI` đổi.
pub fn chay(bao: impl Fn() + Send + 'static) -> Sender<Tin> {
    let (gui, nhan) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let Some(nha) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return };
        let (file_claude, phien_codex) = (nha.join(".claude.json"), nha.join(r".codex\sessions"));
        let (mut chon, mut hoi_xong, mut con_hoi) = ([false; 4], None, true);
        // Hai AI chỉ hỏi khi bấm: số lần trước, và đã hỏi lúc mở app chưa.
        let (mut agy, mut deepseek, mut lan_dau) = (None, None, [true; 2]);
        // Số đọc lần trước kèm giờ sửa file: file không đổi thì khỏi đọc lại.
        let (mut claude, mut codex) = ((0, None), (0, None));
        loop {
            let tin = if chon == [false; 4] { nhan.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { nhan.recv_timeout(Duration::from_secs(60)) };
            let mut bam = false;
            match tin {
                Ok(Tin::Chon(c)) => chon = c,
                Ok(Tin::Hoi) => bam = true,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let mut doc = |agy: &Option<Ai>, deepseek: &Option<Ai>| {
                let sua = sua_luc(&file_claude);
                if chon[0] && claude.0 != sua {
                    claude = (sua, doc_claude(&file_claude));
                }
                if chon[1] {
                    doc_codex(&phien_codex, &mut codex);
                }
                let nay = giay(SystemTime::now());
                let moi: Vec<Ai> = [&claude.1, &codex.1, agy, deepseek].into_iter().zip(chon).filter_map(|(a, c)| Some(a.clone().filter(|_| c)?.tai(nay))).collect();
                if *AI.lock().unwrap() != moi {
                    *AI.lock().unwrap() = moi;
                    bao();
                }
                (nay, claude.1.as_ref().map(|a| a.luc), sua)
            };
            // Hiện số đang có trước, vì hỏi Claude có thể phải chờ mạng.
            let (nay, luc, sua) = doc(&agy, &deepseek);
            // Bấm dồn dập thì mỗi phút hỏi một lần.
            let bam = bam && hoi_xong.is_none_or(|t| nay - t >= 60);
            let can = [chon[0] && con_hoi && (bam || nen_hoi(nay, luc, sua, hoi_xong)), chon[2] && (bam || lan_dau[0]), chon[3] && (bam || lan_dau[1])];
            if can == [false; 3] {
                continue;
            }
            (lan_dau[0], lan_dau[1]) = (lan_dau[0] && !can[1], lan_dau[1] && !can[2]);
            DANG_HOI.store(true, Relaxed);
            bao();
            // Hỏi cùng lúc cho nhanh. Không trả lời được thì giữ số cũ, kèm giờ của số đó.
            std::thread::scope(|s| {
                let c = can[0].then(|| s.spawn(|| hoi_claude(&nha)));
                let a = can[1].then(|| s.spawn(|| hoi_agy(&nha)));
                let d = can[2].then(|| s.spawn(|| hoi_deepseek(&nha)));
                con_hoi = c.map_or(con_hoi, |c| c.join().unwrap_or(false));
                agy = a.and_then(|a| a.join().ok().flatten()).or(agy.take());
                deepseek = d.and_then(|d| d.join().ok().flatten()).or(deepseek.take());
            });
            if can[0] || bam {
                hoi_xong = Some(giay(SystemTime::now()));
            }
            DANG_HOI.store(false, Relaxed);
            doc(&agy, &deepseek);
            bao();
        }
    });
    gui
}

fn giay(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn sua_luc(f: &Path) -> i64 {
    f.metadata().and_then(|m| m.modified()).map_or(0, giay)
}

/// Mỗi lần hỏi, Claude Code ghi chừng 0,6 MB xuống ổ đĩa. Nên chỉ hỏi khi số đã cũ 30 phút và người dùng
/// vừa dùng Claude, tức là file của nó được sửa sau lần hỏi trước.
fn nen_hoi(nay: i64, lay_luc: Option<i64>, sua: i64, hoi_xong: Option<i64>) -> bool {
    const CACH: i64 = 30 * 60;
    let truoc = lay_luc.max(hoi_xong);
    // Chính lần hỏi cũng sửa file đó, ngay sau khi lấy được số.
    truoc.is_none_or(|t| nay - t >= CACH && sua > t + 5)
}

/// Chạy ngầm một lệnh, lấy chữ nó in ra. Lỗi là máy không có lệnh đó; `None` là quá một phút chưa xong.
fn chay_lenh(lenh: &str, chu: &[&OsStr], nha: &Path) -> std::io::Result<Option<String>> {
    let mut c = Command::new(lenh).args(chu).current_dir(nha).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0 | IDLE_PRIORITY_CLASS.0).spawn()?;
    let mut ra = c.stdout.take().unwrap();
    let doc = std::thread::spawn(move || {
        let mut o = Vec::new();
        let _ = ra.read_to_end(&mut o);
        String::from_utf8_lossy(&o).into_owned()
    });
    let tu = Instant::now();
    while c.try_wait().is_ok_and(|x| x.is_none()) {
        if tu.elapsed() > Duration::from_secs(60) {
            // Mạng chậm hay máy vừa ngủ dậy: để lần sau.
            let _ = c.kill();
            let _ = c.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(Some(doc.join().unwrap_or_default()))
}

/// Nhờ Claude Code tự hỏi hạn mức; nó ghi kết quả vào `.claude.json`. Lệnh này không gọi model nên không tốn hạn mức.
/// Trả về false khi không nên hỏi nữa: máy không có Claude Code, hoặc bản mới không còn hiểu lệnh và đã đem hỏi model.
fn hoi_claude(nha: &Path) -> bool {
    let chu = ["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--model", "haiku", "--max-budget-usd", "0.01"];
    match chay_lenh("claude", &chu.map(OsStr::new), nha) {
        Ok(Some(t)) => json(&t).and_then(|j| j.GetNamedNumber(h!("num_turns")).ok()) == Some(0.0),
        Ok(None) => true,
        Err(_) => false,
    }
}

fn hoi_agy(nha: &Path) -> Option<Ai> {
    tach_agy(&chay_lenh("agy", &[OsStr::new("usage")], nha).ok()??, giay(SystemTime::now()))
}

/// Lệnh của bộ điều phối trên máy người dùng tự giữ khoá API và chỉ in ra số dư.
fn hoi_deepseek(nha: &Path) -> Option<Ai> {
    let lenh = nha.join(r"Tools\orchestrator-ai\team.mjs");
    if !lenh.exists() {
        return None;
    }
    tach_deepseek(&chay_lenh("node", &[lenh.as_os_str(), OsStr::new("key")], nha).ok()??, giay(SystemTime::now()))
}

/// Mỗi dòng: nhóm model, khung giờ, phần còn lại, giờ làm mới; cách nhau bằng dấu tab.
fn tach_agy(t: &str, luc: i64) -> Option<Ai> {
    let muc: Vec<Muc> = t
        .lines()
        .filter_map(|d| {
            let o: Vec<&str> = d.split('\t').collect();
            let con: f64 = o.get(2)?.trim().strip_suffix('%')?.parse().ok()?;
            let nhom = o[0].replace(" Models", "").replace(" models", "").replace(" and ", "/");
            let khung = if o[1].contains("Week") { "Tuần" } else if o[1].contains("Five") { "5 giờ" } else { o[1] };
            Some(Muc { ten: format!("{nhom}, {}", khung.to_lowercase()), dung: (100.0 - con).round().clamp(0.0, 100.0) as u32, lam_moi: o.get(3).and_then(|g| tu_iso(g)).unwrap_or(i64::MAX) })
        })
        .collect();
    (!muc.is_empty()).then(|| Ai { ten: TEN[2], muc, tien: String::new(), luc })
}

/// "✓ DeepSeek: còn 8.15 CNY, 0.00 USD". Bỏ ví trống nếu còn ví khác có tiền.
fn tach_deepseek(t: &str, luc: i64) -> Option<Ai> {
    let so = t.split_once("(còn ").map(|x| x.1).or_else(|| t.split_once(": còn ").map(|x| x.1))?;
    let vi: Vec<&str> = so.split([')', '\n']).next()?.split(", ").map(str::trim).collect();
    let co: Vec<&str> = vi.iter().copied().filter(|v| !v.starts_with("0.00")).collect();
    Some(Ai { ten: TEN[3], muc: Vec::new(), tien: format!("còn {}", if co.is_empty() { vi } else { co }.join(", ")), luc })
}

fn doc_claude(f: &Path) -> Option<Ai> {
    tach_claude(&String::from_utf8_lossy(&std::fs::read(f).ok()?))
}

/// Tìm trong năm phiên mới nhất: phiên vừa mở thì chưa có số.
fn doc_codex(d: &Path, nho: &mut (i64, Option<Ai>)) {
    let mut ds = Vec::new();
    gom_phien(d, &mut ds);
    ds.sort_by(|a, b| b.cmp(a));
    let moi = ds.first().map_or(0, |f| f.0);
    if nho.0 == moi {
        return;
    }
    let so = ds.iter().take(5).find_map(|(luc, f)| {
        let mut f = File::open(f).ok()?;
        let dai = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(dai.saturating_sub(1 << 20))).ok()?;
        let mut o = Vec::new();
        f.read_to_end(&mut o).ok()?;
        tach_codex(&String::from_utf8_lossy(&o), *luc)
    });
    *nho = (moi, so);
}

fn gom_phien(d: &Path, ds: &mut Vec<(i64, PathBuf)>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (p, Ok(m)) = (e.path(), e.metadata()) else { continue };
        if m.is_dir() {
            gom_phien(&p, ds);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            ds.push((m.modified().map_or(0, giay), p));
        }
    }
}

/// Khối `{…}` đứng ngay sau `khoa`, tìm từ cuối lên. Cả file có khoá trùng nhau và nội dung hội thoại
/// nên không đọc hết, chỉ lấy đúng khối cần.
fn khoi<'a>(t: &'a str, khoa: &str) -> Option<&'a str> {
    let t = t[t.rfind(khoa)? + khoa.len()..].trim_start();
    if !t.starts_with('{') {
        return None;
    }
    let (mut sau, mut trong_chu, mut thoat) = (0, false, false);
    for (i, c) in t.bytes().enumerate() {
        match c {
            _ if thoat => thoat = false,
            b'\\' => thoat = true,
            b'"' => trong_chu = !trong_chu,
            b'{' if !trong_chu => sau += 1,
            b'}' if !trong_chu => {
                sau -= 1;
                if sau == 0 {
                    return Some(&t[..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn json(t: &str) -> Option<JsonObject> {
    JsonObject::Parse(&HSTRING::from(t)).ok()
}

fn tach_claude(t: &str) -> Option<Ai> {
    let j = json(khoi(t, "\"cachedUsageUtilization\":")?)?;
    let u = j.GetNamedObject(h!("utilization")).ok()?;
    let muc = [("five_hour", "5 giờ"), ("seven_day", "Tuần"), ("seven_day_opus", "Tuần, Opus"), ("seven_day_sonnet", "Tuần, Sonnet")]
        .into_iter()
        .filter_map(|(khoa, ten)| {
            let m = u.GetNamedObject(&HSTRING::from(khoa)).ok()?;
            let lam_moi = m.GetNamedString(h!("resets_at")).ok().and_then(|t| tu_iso(&t.to_string_lossy())).unwrap_or(i64::MAX);
            Some(Muc { ten: ten.into(), dung: m.GetNamedNumber(h!("utilization")).ok()?.round().min(100.0) as u32, lam_moi })
        })
        .collect();
    Some(Ai { ten: TEN[0], muc, tien: String::new(), luc: (j.GetNamedNumber(h!("fetchedAtMs")).ok()? / 1000.0) as i64 }).filter(|a: &Ai| !a.muc.is_empty())
}

fn tach_codex(mut t: &str, luc: i64) -> Option<Ai> {
    const KHOA: &str = "\"rate_limits\":";
    loop {
        let dau = t.rfind(KHOA)?;
        if let Some(j) = khoi(&t[dau..], KHOA).and_then(json)
            // Codex còn báo hạn mức của vài model riêng.
            && j.GetNamedString(h!("limit_id")).map_or(true, |i| i == "codex")
        {
            let muc: Vec<Muc> = [h!("primary"), h!("secondary")]
                .into_iter()
                .filter_map(|khoa| {
                    let m = j.GetNamedObject(khoa).ok()?;
                    let so = |k: &HSTRING| m.GetNamedNumber(k).ok();
                    Some(Muc { ten: ten_khung(so(h!("window_minutes"))? as i64), dung: so(h!("used_percent"))?.round().min(100.0) as u32, lam_moi: so(h!("resets_at")).map_or(i64::MAX, |v| v as i64) })
                })
                .collect();
            if !muc.is_empty() {
                return Some(Ai { ten: TEN[1], muc, tien: String::new(), luc });
            }
        }
        t = &t[..dau];
    }
}

fn ten_khung(phut: i64) -> String {
    match phut {
        10080 => "Tuần".into(),
        p if p % 1440 == 0 => format!("{} ngày", p / 1440),
        p => format!("{} giờ", p / 60),
    }
}

/// "2026-12-26T11:30:00+00:00" ra giây tính từ 1970. Claude luôn ghi giờ quốc tế.
fn tu_iso(t: &str) -> Option<i64> {
    let so = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let (nam, thang, ngay) = (so(0, 4)?, so(5, 7)?, so(8, 10)?);
    // Số ngày từ 01/01/1970, năm tính từ tháng ba để ngày nhuận nằm cuối.
    let (n, m) = if thang > 2 { (nam, thang - 3) } else { (nam - 1, thang + 9) };
    let ngay = 365 * n + n / 4 - n / 100 + n / 400 + (153 * m + 2) / 5 + ngay - 1 - 719_468;
    Some(ngay * 86_400 + so(11, 13)? * 3600 + so(14, 16)? * 60 + so(17, 19)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"{"C:/a":{"x":"}\"{"},"cachedUsageUtilization": {
  "fetchedAtMs": 1798273126685,
  "utilization": {"five_hour": {"utilization": 34.4, "resets_at": "2026-12-26T11:30:00.123+00:00"}, "seven_day": {"utilization": 3, "resets_at": null}, "seven_day_opus": null, "la": {"ten": "a}b"}}
},"sau":{"y":1}}"#;
    const CODEX: &str = r#"{"noi dung":"chu \"rate_limits\":{ trong hoi thoai"}
{"payload":{"rate_limits":{"limit_id":"codex","primary":{"used_percent":9.0,"window_minutes":43200,"resets_at":1800164535},"secondary":{"used_percent":70.6,"window_minutes":300,"resets_at":null}}}}
{"payload":{"rate_limits":{"limit_id":"codex_khac","primary":{"used_percent":99.0,"window_minutes":300,"resets_at":1}}}}
{"payload":{"rate_limits":{"limit_id":"codex","primary":{"used_per"#;

    #[test]
    fn doc_hai_kieu_file() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let m = |ten: &str, dung, lam_moi| Muc { ten: ten.into(), dung, lam_moi };
        let c = tach_claude(CLAUDE).unwrap();
        assert_eq!(c, Ai { ten: "Claude", muc: vec![m("5 giờ", 34, 1_798_284_600), m("Tuần", 3, i64::MAX)], tien: String::new(), luc: 1_798_273_126 });
        assert_eq!((c.con_lai(), c.tai(1_798_284_600).con_lai()), (66, 100), "qua gio lam moi thi day lai");
        assert_eq!([0, 100, 130].map(|dung| m("", dung, 0).con()), [100, 0, 0]);
        let x = tach_codex(CODEX, 7).unwrap();
        assert_eq!((x.con_lai(), x), (29, Ai { ten: "Codex", muc: vec![m("30 ngày", 9, 1_800_164_535), m("5 giờ", 71, i64::MAX)], tien: String::new(), luc: 7 }));
        assert_eq!((tach_claude("{}"), tach_codex("\"rate_limits\":{\"limit_id\":null", 0), tach_codex("", 0)), (None, None, None));
        assert_eq!((ten_khung(10080), ten_khung(1440), ten_khung(300)), ("Tuần".into(), "1 ngày".into(), "5 giờ".into()));
    }

    #[test]
    fn ngoai_thanh_hien_muc_5_gio() {
        let ai = |ds: &[(&str, u32)]| Ai { ten: "", muc: ds.iter().map(|(t, dung)| Muc { ten: t.to_string(), dung: *dung, lam_moi: 0 }).collect(), tien: String::new(), luc: 0 };
        let con = |ds: &[(&str, u32)]| ai(ds).con_lai();
        let tuan_do = |ds: &[(&str, u32)]| ai(ds).tuan_do();
        assert_eq!([79, 80, 100].map(|d| tuan_do(&[("5 giờ", 0), ("Tuần", d)])), [false, true, true]);
        assert!(!tuan_do(&[("5 giờ", 100), ("Tuần", 10), ("Tuần, Opus", 100)]), "chi xet muc tuan chung");
        assert!(tuan_do(&[("Gemini, tuần", 10), ("Gemini, 5 giờ", 0), ("Claude/GPT, tuần", 95)]));
        assert_eq!(con(&[("5 giờ", 20), ("Tuần", 64)]), 80);
        assert_eq!(con(&[("Gemini, tuần", 90), ("Gemini, 5 giờ", 14), ("Claude/GPT, 5 giờ", 30)]), 70, "nhieu nhom thi lay nhom gan het nhat");
        assert_eq!(con(&[("30 ngày", 9), ("Tuần", 40)]), 60, "khong co muc 5 gio");
    }

    #[test]
    fn doc_agy_va_deepseek() {
        let t = "Gemini Models\tWeekly Limit Remaining\t90%\t2027-01-02T05:38:14Z\nGemini Models\tFive Hour Limit Remaining\t85.6%\t\nClaude and GPT models\tWeekly Limit Remaining\t100%\t\nla\n";
        let a = tach_agy(t, 7).unwrap();
        assert_eq!(a.muc.iter().map(|m| (m.ten.as_str(), m.dung)).collect::<Vec<_>>(), [("Gemini, tuần", 10), ("Gemini, 5 giờ", 14), ("Claude/GPT, tuần", 0)]);
        assert_eq!((a.muc[0].lam_moi, a.muc[1].lam_moi, a.con_lai()), (1_798_868_294, i64::MAX, 86));
        assert_eq!(tach_agy("Please sign in", 7), None);
        let d = |t| tach_deepseek(t, 0).map(|a| a.tien);
        assert_eq!(d("✓ DeepSeek: còn 8.15 CNY, 0.00 USD\n").as_deref(), Some("còn 8.15 CNY"));
        assert_eq!(d("✗ DeepSeek: sắp hết hoặc hết tiền (còn 0.00 USD), nạp tại https://platform.deepseek.com/top_up").as_deref(), Some("còn 0.00 USD"));
        assert_eq!((d("✗ DeepSeek: chưa có API key"), d("")), (None, None));
    }

    #[test]
    fn gio_iso() {
        assert_eq!(["1970-01-01T00:00:00Z", "2024-02-29T23:59:59+00:00", "2027-01-01T00:00:00.5+00:00", "hong", ""].map(tu_iso), [Some(0), Some(1_709_251_199), Some(1_798_761_600), None, None]);
    }

    #[test]
    fn luc_nao_thi_hoi_claude() {
        let t = 1_000_000;
        assert!(nen_hoi(t, None, 0, None), "chua co so nao");
        assert!(nen_hoi(t, Some(t - 1800), t - 100, None));
        assert!(!nen_hoi(t, Some(t - 1799), t - 100, None), "so con moi");
        assert!(!nen_hoi(t, Some(t - 90_000), t - 90_000 + 5, None), "tu lan truoc chua ai dung Claude");
        assert!(!nen_hoi(t, Some(t - 90_000), t - 100, Some(t - 100)), "vua hoi ma khong ra so moi");
        assert!(!nen_hoi(t, None, t - 1, Some(t - 100)), "hoi roi ma van chua co so");
    }

    /// Số thật trên máy, chỉ đọc file: cargo test han_muc_that -- --ignored --nocapture
    #[test]
    #[ignore]
    fn han_muc_that() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let nha = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        let (t, mut codex) = (Instant::now(), (0, None));
        doc_codex(&nha.join(r".codex\sessions"), &mut codex);
        println!("{:?}\n{codex:?}\ntrong {:?}", doc_claude(&nha.join(".claude.json")), t.elapsed());
        let t = Instant::now();
        println!("{:?}\n{:?}\ntrong {:?}", hoi_agy(&nha), hoi_deepseek(&nha), t.elapsed());
    }
}
