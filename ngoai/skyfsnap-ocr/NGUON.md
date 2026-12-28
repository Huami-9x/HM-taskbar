# Bộ đọc chữ tiếng Việt của SkyfSnap

- Nguồn: https://github.com/SKYF-Solutions/SkyfSnap, thư mục `crates/skyfsnap-ocr`, bản `c97c024d3b97167b0e06ffabb751a8dd9bfdd33c` (25/12/2026).
- Mã: MIT, xem `LICENSE`. Mô hình `model/vie.lstm` của Tesseract (tessdata_fast): Apache 2.0, xem `model/LICENSE`.
- Giữ nguyên mọi file trong `src` và `model`. Chỉ viết lại `Cargo.toml` để đứng riêng được.
- Đã đọc hết mã: Rust thuần, không gọi mạng, không đọc ghi file, cấm mã `unsafe`.
