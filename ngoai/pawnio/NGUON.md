# IntelMSR.bin
- Mô-đun có chữ ký của PawnIO, dùng để đọc nhiệt độ CPU Intel. Bản gốc, không sửa.
- Nguồn: https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.12, file `release_0_2_12.zip`, SHA-256 `09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d`.
- Giấy phép LGPL-2.1 trở lên, toàn văn trong `COPYING`.
- Mô-đun này có cả hàm ghi thanh ghi CPU. App chỉ được gọi `ioctl_read_msr`.
