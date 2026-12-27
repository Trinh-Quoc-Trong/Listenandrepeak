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

## Cài trên Ubuntu 26.04

1. Cài [Rust](https://rustup.rs) và thư viện cần để build: `sudo apt install clang libclang-dev ninja-build glslc spirv-headers libvulkan-dev libpipewire-0.3-dev libdbus-1-dev libxkbcommon-dev libfontconfig-dev libssl-dev`
2. Tạo gói: `packaging/linux/build-deb.sh`
3. Cài gói: `sudo apt install ./dist/listenandrepeak_0.2.0_amd64.deb`
4. Đăng xuất rồi đăng nhập lại. App tự chạy nền từ đây.
5. Mở **Listenandrepeak** và bấm **Tải model** (tối đa 2,5 GB).
6. Vào **Cài đặt**, bấm **Thiết lập phím tắt**, rồi đồng ý trong hộp thoại của Ubuntu.

App dùng GPU qua Vulkan nếu máy có GPU rời. Nếu không có, app chạy bằng CPU với model nhỏ hơn.

## Khi có lỗi

Log nằm ở `~/.local/state/listenandrepeak/`. Log không chứa nội dung bạn đọc hoặc nói. Nút **Mở log** nằm trong **Cài đặt**.

## Tài liệu

- [KE_HOACH.md](KE_HOACH.md): thiết kế, quy tắc hành vi và cách chạy kiểm thử.
- [docs/benchmark-model.md](docs/benchmark-model.md): cách chọn model và kết quả đo, gồm phần song ngữ Việt–Anh.
- [VIEC_CAN_LAM.md](VIEC_CAN_LAM.md): việc còn lại.

## License

Chưa chọn license cho mã nguồn. Model và thư viện đi kèm giữ license riêng, xem [KE_HOACH.md](KE_HOACH.md).
