# Listenandrepeak

App đọc text và nhập giọng nói cho Ubuntu, chạy hoàn toàn trên máy của bạn. App viết bằng Rust và dành cho tiếng Việt trộn thuật ngữ tiếng Anh.

App chỉ dùng mạng một lần, khi bạn bấm **Tải model**.

## Dùng

| Phím | Bấm | Giữ |
|---|---|---|
| Ctrl+Alt+Shift+**S** (đọc) | Đọc đoạn đang bôi đen. Bấm lại để dừng, bấm nữa để nghe tiếp. | Lùi 10 giây |
| Ctrl+Alt+Shift+**D** (nói) | Bắt đầu nói. Bấm lại để dừng, text hiện ở con trỏ. | Nói đến khi nhả phím |

Khi đang đọc, bôi đen đoạn khác rồi bấm phím đọc thì app chuyển sang đoạn mới.

Mở **Listenandrepeak** từ danh sách ứng dụng để tua, nghe lại các bản đã đọc, chọn giọng và chọn mic.

## Cài trên Ubuntu

Một gói `.deb` dùng cho Ubuntu Desktop 22.04, 24.04 và 26.04, CPU Intel hoặc AMD 64-bit.

1. Tạo gói. Máy build cần Docker: `packaging/linux/build-deb.sh`
2. Cài gói: `sudo apt install ./dist/listenandrepeak_*_amd64.deb`
3. Đăng xuất rồi đăng nhập lại. App tự chạy nền từ đây.
4. Mở **Listenandrepeak** và bấm **Tải model** (tối đa 2,5 GB).
5. Trên Ubuntu 26.04: đồng ý khi Ubuntu hỏi về phím tắt. Ubuntu 22.04 và 24.04 không hỏi.

App tự chọn cách chạy hợp với máy:

| | App chọn |
|---|---|
| Có GPU rời | Nhận dạng bằng model lớn trên GPU, qua Vulkan |
| Không có GPU rời | Nhận dạng bằng model nhỏ hơn trên CPU |
| CPU đời cũ hoặc mới | Bản tính toán hợp với CPU đó |
| Ubuntu 26.04 | Phím tắt qua cổng của hệ thống |
| Phiên X11 | App bắt phím trực tiếp |
| Ubuntu 22.04 và 24.04, phiên Wayland | Phím tắt tùy chỉnh của GNOME. Đổi phím trong Settings → Keyboard. |
| Màn hình nền khác | Bạn tự gán phím cho `lar key speak` và `lar key dictate` |

## Khi có lỗi

Log nằm ở `~/.local/state/listenandrepeak/`. Log không chứa nội dung bạn đọc hoặc nói. Nút **Mở log** nằm trong **Cài đặt**.

## Tài liệu

- [KE_HOACH.md](KE_HOACH.md): thiết kế, quy tắc hành vi và cách chạy kiểm thử.
- [docs/benchmark-model.md](docs/benchmark-model.md): cách chọn model và kết quả đo, gồm phần song ngữ Việt–Anh.
- [VIEC_CAN_LAM.md](VIEC_CAN_LAM.md): việc còn lại.

## License

Chưa chọn license cho mã nguồn. Model và thư viện đi kèm giữ license riêng, xem [KE_HOACH.md](KE_HOACH.md).
