# HM-taskbar

Một app cho Windows 11 thay taskbar, bảng thông báo, công cụ chụp màn hình và Task Manager. Viết bằng Rust, gọi thẳng Windows, giao diện tiếng Việt.

App không sửa file nào của Windows. Tắt app thì taskbar cũ hiện lại.

![Thanh dưới màn hình: một thanh liền nền tím, nền tối, và ba cụm nổi](anh/thanh.png)

Ảnh trong trang này do chính app vẽ ra, với dữ liệu mẫu.

## Có gì

### Thanh dưới màn hình

App ghim và app đang mở, khay icon (kéo ra thanh được), thời tiết, nhạc, CPU, RAM, GPU, tốc độ mạng, giờ có giây, âm lịch. Bấm hình ngôi nhà ở góc phải để về desktop, bấm lần nữa thì cửa sổ hiện lại.

Nhiệt độ đổi màu theo mức nóng: CPU vàng từ 80°C, đỏ từ 90°C; GPU vàng từ 75°C, đỏ từ 85°C.

![Nhiệt độ CPU và GPU: xanh, vàng, đỏ](anh/nhiet-do.png)

![Hạn mức AI và tốc độ mạng: số đỏ là hạn mức tuần sắp hết](anh/ai-mang.png)

### Clipboard

Giữ lại 100 mục đã chép gần nhất, trong đó tối đa 50 ảnh. Copy chữ thì viên thuốc hiện đoạn vừa chép. Mục nào ghim thì còn nguyên sau khi bấm "Xoá hết" hay tắt app.

![Clipboard với chữ và ảnh đã ghim](anh/clipboard.png)

### Menu Start (tắt sẵn)

Tìm app và mọi file trên các ổ NTFS. Lọc theo đuôi bằng `ext:pdf;docx`, theo mẫu bằng `*.pdf`, và theo thư mục: `hợp đồng ext:pdf` ra mọi PDF nằm trong thư mục Hợp đồng. App mới cài và app vừa dùng nằm ở hàng "Gợi ý", trên phần tất cả app. Kéo icon ở "Đã ghim" để xếp lại, thả lên icon khác để gom nhóm, kéo app từ dưới lên để ghim. Nút "Hẹn giờ" tắt máy sau số giờ, phút, giây bạn điền, báo trước một phút.

![Menu Start: đã ghim, gợi ý, tất cả app](anh/start.png)

![Nhóm app: thả icon lên nhóm, và nhóm đang mở](anh/nhom.png)

![Hẹn giờ tắt máy: ba ô giờ, phút, giây](anh/hen-gio.png)

### Viên thuốc và bảng thông báo

Viên thuốc ở mép trên hiện thông báo, nhạc, âm lượng (lăn chuột để chỉnh).

![Viên thuốc: thông báo và trình phát nhạc](anh/vien.png)

Bấm vào ra bảng thông báo, nhắc việc, ghi chú, kệ để file tạm, lịch âm dương, Wi-Fi, Bluetooth, độ sáng.

![Bảng thông báo, lịch âm dương và nút chỉnh nhanh](anh/bang.png)

### Chụp màn hình: `PrtSc`

Vẽ, làm mờ, đọc chữ tiếng Việt, ghim ảnh lên màn hình, chụp cuộn trang, quay video.

![Thanh công cụ chụp màn hình](anh/chup.png)

### Thông số máy và Quản lý máy: `Ctrl+Shift+Esc`

Bấm cụm CPU hay GPU trên thanh để xem nhanh 60 giây gần nhất và app dùng nhiều nhất.

![Bảng thông số máy](anh/thong-so.png)

Trang Quản lý máy có tiến trình, biểu đồ, app chạy cùng Windows, và tìm app đang giữ file.

![Trang Quản lý máy](anh/quan-ly.png)

### Cài đặt

Hai bố cục, nhiều màu, chọn được phần nào hiện trên thanh.

![Cài đặt giao diện](anh/cai-dat.png)

### Còn nữa

- **Video nổi:** bấm cụm nhạc trên thanh thì video đang phát hiện trong một cửa sổ nhỏ luôn nằm trên cùng, kéo và đổi cỡ được. Thu nhỏ trình duyệt thì video vẫn chạy.
- **Hạn mức AI:** Claude Code, Codex, Antigravity. Ngoài thanh hiện phần trăm còn lại của 5 giờ, chữ số đỏ là hạn mức tuần sắp hết, rê chuột để xem đủ. AI bật trước đứng trước.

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

Mục Clipboard đã ghim được lưu thành file thường, không mã hoá, trong thư mục `ghim-clipboard` cạnh app. Đừng ghim mật khẩu.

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
