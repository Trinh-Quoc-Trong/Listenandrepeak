# Kế hoạch: Listenandrepeak

Phiên bản 0.2, ngày 2026-12-25. Trạng thái: bản 0.1.0 đã chạy trên Ubuntu, còn chờ thử với phím tắt và mic thật.

Nhãn dùng trong file:

- **[Đo]**: đã chạy và đo trên máy này.
- **[Suy luận]**: có cơ sở kỹ thuật, chưa thử.

## 1. Mục tiêu

App chạy nền trên máy, offline 100%, có hai tính năng:

| | STT | TTS |
|---|---|---|
| Bạn làm | Giữ phím tắt rồi nói, hoặc bấm để bật và tắt | Bôi đen text rồi bấm phím tắt |
| App làm | Điền text một lần vào con trỏ khi nói xong | Đọc đoạn đó ngay |
| Phím mặc định | Super+Alt+D | Super+Alt+R |
| Kết thúc | Nhả phím hoặc bấm lại | Hết đoạn, hoặc bấm lại |

### Yêu cầu đã chốt

1. Viết bằng Rust mọi phần có thể viết bằng Rust. Bản phát hành không cần Python.
2. Ubuntu chạy mượt trước, các hệ điều hành khác sau.
3. Giao diện là cửa sổ native, không dùng localhost.
4. Nội dung chính là tiếng Việt trộn thuật ngữ tiếng Anh. Giọng đọc phải phát âm đúng từ tiếng Anh.
5. App dùng tối đa 4 GB VRAM. Nếu không có GPU, app chạy bằng CPU.
6. App chạy nền và tự chạy khi đăng nhập.
7. App nhận mọi loại mic phổ biến, kể cả Bluetooth, và tự chọn mic bằng cách chấm điểm.
8. App có thể phát hành sau, nên chỉ dùng model và thư viện có license cho phép.

### Tiêu chí thành công và kết quả

| Chỉ số | Ngưỡng | Kết quả [Đo] |
|---|---|---|
| Từ lúc nhận lệnh đọc đến mẫu audio đầu tiên | p95 < 200 ms | 35–42 ms khi dùng liên tục (30 lần), 41–120 ms khi vừa dừng lần trước |
| Từ lúc bấm dừng đến khi về trạng thái rảnh | p95 < 50 ms | 24–32 ms, gồm cả CLI |
| Nhận dạng sau khi dừng nói, GPU đã rảnh 4 s | p95 < 700 ms | 441–498 ms cho câu 8 s, đã gồm 120 ms thu đuôi câu (3 lần) |
| CPU khi rảnh | < 1% một nhân | 0,3% |
| Từ lúc mở cửa sổ đến khi có dữ liệu | < 500 ms | 175 ms, RAM 25 MB |
| VRAM | ≤ 4 GB | 1,7 GB |
| Chạy liên tục 8 giờ | Không crash, RAM không tăng | Chưa đo. Đọc 150 câu liền: RAM dừng ở 746 MB |

Các số trên đo với loa ảo và mic ảo (`tests/e2e.sh`). Tai nghe Bluetooth cộng thêm độ trễ riêng.

### Không làm trong bản đầu

Voice cloning, dịch, đồng bộ cloud, lịch sử hội thoại, bản cho điện thoại.

## 2. Model

Số liệu đầy đủ nằm trong [docs/benchmark-model.md](docs/benchmark-model.md).

| Việc | Model | Chạy trên | License |
|---|---|---|---|
| Nhận dạng, có GPU rời | Cohere Transcribe 2.0 2B, Q5_K_M | GPU qua Vulkan | Apache-2.0 |
| Nhận dạng, dự phòng | Cohere Transcribe 2.0 Nano, Q8_0 | CPU | Apache-2.0 |
| Đọc | ZeroTTS int8 | CPU, 4 luồng | MIT, codec Apache-2.0 |

Vulkan chạy được trên NVIDIA, AMD và Intel, nên app không cần CUDA hoặc TensorRT.

**Trước khi phát hành:** tự quantize ZeroTTS từ weights gốc. Ba file int8 hiện lấy từ một repo của bên thứ ba.

## 3. Công nghệ

| Phần | Lựa chọn | Ghi chú |
|---|---|---|
| Giao diện | Slint 1.19, vẽ bằng CPU | License royalty-free yêu cầu hiện nhãn Slint, trang Chung đã có |
| Phím tắt | `ashpd`, portal `GlobalShortcuts` | Ubuntu hỏi một lần. Dự phòng: gán phím GNOME cho `lar speak` và `lar dictate` |
| Đọc text bôi đen | `arboard`, PRIMARY qua XWayland | Không dùng Ctrl+C, vì phím này dừng chương trình trong terminal |
| Điền text | Ghi clipboard và PRIMARY, gửi Shift+Insert qua `/dev/uinput` | Không dùng portal `RemoteDesktop`, vì GNOME hiện biểu tượng điều khiển từ xa liên tục |
| Audio | `pipewire` | `cpal` không cho chọn đúng mic và theo dõi cắm rút |
| Nhận dạng | `transcribe-cpp` | |
| Đọc | `ort` 2.0.0-rc.15 | Khóa đúng version |
| Biểu tượng trạng thái | `ksni` | GNOME cần extension AppIndicator |

## 4. Kiến trúc

```text
 Phím tắt ─► lar daemon (chạy nền, giữ sẵn model)
               ├─ đọc:  text bôi đen → tách đoạn → ZeroTTS → đổi tốc độ → PipeWire
               └─ nói:  PipeWire → lọc im lặng → Cohere → clipboard → Shift+Insert
                    ▲
                    │ Unix socket, mỗi dòng một JSON
                    ▼
             lar-ui (Slint, chỉ chạy khi mở cửa sổ) và lệnh lar
```

```text
crates/lar-core     cấu hình, tách đoạn, phím, chấm điểm mic, giao thức; không gọi hệ điều hành
crates/lar-daemon   chương trình lar: daemon và CLI
crates/lar-ui       cửa sổ cài đặt
packaging/linux     systemd unit, .desktop, udev rule, script tạo .deb
```

### Quy tắc hành vi

1. Nếu bấm phím nói khi đang đọc, app dừng đọc rồi mới thu âm.
2. PRIMARY giữ vùng bôi đen gần nhất. Vì vậy app đọc vùng gần nhất, kể cả khi bạn đã bỏ bôi đen.
3. Nếu app không có quyền gõ phím, text nằm trong clipboard và app hiện thông báo.
4. Sau khi dán 600 ms, app trả lại clipboard cũ.
5. App bỏ qua đoạn im lặng, để model không tự bịa chữ.
6. Mỗi lần nói tối đa 60 s.
7. App không ghi nội dung nói hoặc đọc vào log. App giữ câu vừa nói trong RAM để bạn chép lại khi dán hụt.
8. Nếu bạn nhả Super hoặc Alt trước, Ubuntu không báo nhả phím. App tự dừng thu khi phím ngừng lặp (khoảng 250 ms).
9. Nếu mic bị rút khi đang thu, app nhận dạng phần đã nói và báo cho bạn.

### Chọn mic

`điểm = 40 × mức dùng + 50 × độ mới kết nối + 10 × loại kết nối`

- Mức dùng giảm một nửa sau mỗi 7 ngày. Chỉ lần thu có tiếng nói mới được tính.
- Mic mới phải hơn mic đang chọn trên 5 điểm thì app mới đổi.
- Mic ghim trong cài đặt luôn thắng.
- Mic không có tín hiệu bị bỏ qua trong 10 phút.
- App không bao giờ thu từ monitor của loa.

## 5. Còn lại

### Cần bạn làm

- [ ] Cho phép phím tắt trong hộp thoại của Ubuntu.
- [ ] Cắm một mic, rồi thử nói. Soundbar Samsung đang kết nối không có mic.
- [ ] Thử đọc và điền text trong Firefox, VS Code, terminal và LibreOffice.
- [ ] Nghe 8 giọng và chọn một giọng.

### Bản sau

- [ ] Tìm cách biết phím Super hoặc Alt còn được giữ trước khi dán. Hiện app chỉ chờ 200 ms.
- [ ] Chạy liên tục 8 giờ, đo RAM.
- [ ] Đo WER trên giọng của bạn.
- [ ] Thử tai nghe Bluetooth có mic.
- [ ] Quantize lại ZeroTTS từ weights gốc.
- [ ] Build trên bản Ubuntu cũ hơn. Gói hiện tại cần glibc 2.43.
- [ ] Chọn license cho app trước khi công khai.
- [ ] Linux khác (KDE, X11), rồi Windows, rồi macOS.

## 6. Rủi ro

| Rủi ro | Cách xử lý |
|---|---|
| Quyền `/dev/uinput` cho phép mọi chương trình của bạn gửi phím | Người phát hành phải ghi rõ trong phần giới thiệu app |
| App chậm chưa kịp dán khi clipboard cũ được trả lại | Tắt "Trả lại clipboard cũ" trong trang Chung |
| `ort` còn là release candidate | Khóa version trong `Cargo.lock` |
| Bản NVIDIA driver mới xóa shader cache | Lần chạy đầu sau đó nạp model mất khoảng 18 s |
