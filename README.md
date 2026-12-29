# HM-taskbar

Một app cho Windows 11 thay taskbar, bảng thông báo, công cụ chụp màn hình và Task Manager. Viết bằng Rust, gọi thẳng Windows, giao diện tiếng Việt.

App không sửa file nào của Windows. Tắt app thì taskbar cũ hiện lại.

![Bảng thông báo, lịch âm dương và nút chỉnh nhanh](anh/bang.png)

![Viên thuốc: thông báo và trình phát nhạc](anh/vien.png)

## Có gì

- **Thanh dưới màn hình:** app ghim và app đang mở, khay icon (kéo ra thanh được), thời tiết, nhạc, CPU, RAM, GPU, tốc độ mạng, giờ có giây, âm lịch. Hai bố cục, nhiều màu, chọn được phần nào hiện.
- **Viên thuốc** ở mép trên: thông báo, nhạc, âm lượng (lăn chuột để chỉnh). Bấm vào ra bảng thông báo, nhắc việc, ghi chú, kệ để file tạm, Wi-Fi, Bluetooth, độ sáng.
- **Video nổi:** bấm cụm nhạc trên thanh thì video đang phát hiện trong một cửa sổ nhỏ luôn nằm trên cùng, kéo và đổi cỡ được. Thu nhỏ trình duyệt thì video vẫn chạy.
- **Chụp màn hình** bằng `PrtSc`: vẽ, làm mờ, đọc chữ tiếng Việt, chụp cuộn trang, quay video.
- **Quản lý máy** bằng `Ctrl+Shift+Esc`: tiến trình, biểu đồ, app chạy cùng Windows, tìm app đang giữ file.
- **Menu Start** (tắt sẵn): tìm app và mọi file trên các ổ NTFS.
- **Hạn mức AI:** Claude Code, Codex, Antigravity.

## Cài

1. Tải `HM-taskbar-…-cai-dat.exe` ở mục [Releases](../../releases).
2. Bộ cài chưa có chữ ký số nên Windows có thể cảnh báo "Windows protected your PC". Bấm **More info**, rồi **Run anyway** nếu bạn tin nguồn này.
3. Chuột phải vào thanh, chọn **Cài đặt** để đổi bố cục, màu và bật tự chạy.

Cần Windows 11 bản 64-bit. Mới thử trên một máy, một màn hình.

Gỡ như app thường trong Settings của Windows. Nếu mất taskbar mà app không chạy, mở **HM-taskbar - trả lại taskbar Windows** trong menu Start.

## Quyền admin

App chính không chạy bằng quyền admin. Ba phần dưới đây cần quyền này, mặc định đều tắt, và Windows sẽ hỏi khi bạn bật:

- Đo nhiệt độ CPU: cần CPU Intel và driver [PawnIO](https://pawnio.eu).
- Mở trang quản lý máy khi app khác gọi Task Manager.
- Tìm file nhanh bằng cách đọc thẳng bảng file của ổ đĩa. Danh sách chỉ nằm trong RAM.

## Dữ liệu của bạn

App không gửi dữ liệu của bạn đi đâu. Nó chỉ tự lên mạng để hỏi thời tiết từ [Open-Meteo](https://open-meteo.com), khi bạn đã chọn nơi. Phần hạn mức Antigravity gọi lệnh `agy` có sẵn trên máy.

## Build

Cần Rust bản `x86_64-pc-windows-gnu`, `windres` của mingw-w64 trong PATH, và NSIS để làm bộ cài.

```
cargo test
cargo build --release
cd dong-goi
makensis -INPUTCHARSET UTF8 cai-dat.nsi
```

## Giấy phép và nguồn

App có dùng lại mã của [PixelPerch](https://github.com/Rover1218/PixelPerch), [SkyfSnap](https://github.com/SKYF-Solutions/SkyfSnap) (MIT), dữ liệu đọc chữ của Tesseract, và mô-đun của [PawnIO](https://github.com/namazso/PawnIO.Modules) (LGPL). Toàn văn ở [dong-goi/GIAY-PHEP.txt](dong-goi/GIAY-PHEP.txt). Smooth, Argus, [Venu](https://github.com/imnakul/venu---Dynamic-Notch-for-Windows) và WinRust chỉ được tham khảo ý tưởng.

Phần mã riêng của app theo giấy phép [MIT](LICENSE). Các phần lấy từ dự án khác giữ giấy phép của họ.
