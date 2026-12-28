//! Gắn icon và tên vào ba file chạy, bằng windres có sẵn trong bộ công cụ GNU.

use std::{env, fs, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=dong-goi/icon.ico");
    let (goc, ra, ban) = (env::var("CARGO_MANIFEST_DIR").unwrap(), env::var("OUT_DIR").unwrap(), env::var("CARGO_PKG_VERSION").unwrap());
    let so = ban.replace('.', ",") + ",0";
    for (file, ten) in [("thanh-rieng", "Thanh riêng"), ("thanh-rieng-canh", "Thanh riêng (canh taskbar)"), ("thanh-rieng-may", "Thanh riêng (quản lý máy)")] {
        let (rc, o) = (format!("{ra}/{file}.rc"), format!("{ra}/{file}.o"));
        let hinh = format!("{goc}/dong-goi/icon.ico").replace('\\', "/");
        fs::write(&rc, format!("1 ICON \"{hinh}\"\n1 VERSIONINFO\nFILEVERSION {so}\nPRODUCTVERSION {so}\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"042A04B0\"\nBEGIN\nVALUE \"FileDescription\", \"{ten}\"\nVALUE \"ProductName\", \"Thanh riêng\"\nVALUE \"FileVersion\", \"{ban}\"\nVALUE \"ProductVersion\", \"{ban}\"\nEND\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x42A, 0x4B0\nEND\nEND\n")).unwrap();
        let xong = Command::new("windres").args(["--codepage=65001", &rc, "-O", "coff", "-o", &o]).status().expect("can windres cua mingw-w64 trong PATH");
        assert!(xong.success(), "windres loi voi {rc}");
        println!("cargo:rustc-link-arg-bin={file}={o}");
    }
}
