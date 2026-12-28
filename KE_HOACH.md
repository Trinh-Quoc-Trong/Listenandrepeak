# Kế hoạch: Listenandrepeak

Phiên bản 0.3, ngày 2026-12-29. Trạng thái: app 0.3.0 chạy trên Ubuntu 22.04, 24.04 và 26.04, còn chờ thử với mic thật. Việc đang mở nằm trong [VIEC_CAN_LAM.md](VIEC_CAN_LAM.md).

Nhãn dùng trong file:

- **[Đo]**: đã chạy và đo trên máy này.
- **[Suy luận]**: có cơ sở kỹ thuật, chưa thử.

## 1. Mục tiêu

App chạy nền trên máy, offline 100%, có hai tính năng:

| | STT | TTS |
|---|---|---|
| Bạn làm | Giữ phím tắt rồi nói, hoặc bấm để bật và tắt | Bôi đen text rồi bấm phím tắt |
| App làm | Điền text một lần vào con trỏ khi nói xong | Đọc đoạn đó ngay |
| Phím mặc định | Ctrl+Alt+Shift+D | Ctrl+Alt+Shift+S |
| Bấm lại | Dừng thu và điền text | Dừng; bấm nữa để nghe tiếp; bôi đen đoạn khác rồi bấm thì đọc đoạn mới |
| Giữ | Nói đến khi nhả phím | Lùi 10 s, lặp lại khi còn giữ |

App chỉ dùng hai phím này. Mọi thao tác khác nằm trong cửa sổ và menu ở khay hệ thống.

### Yêu cầu đã chốt

1. Viết bằng Rust mọi phần có thể viết bằng Rust. Bản phát hành không cần Python.
2. Ubuntu chạy mượt trước, các hệ điều hành khác sau.
3. Giao diện là cửa sổ native, không dùng localhost.
4. Nội dung chính là tiếng Việt trộn thuật ngữ tiếng Anh. Giọng đọc phải phát âm đúng từ tiếng Anh.
5. App dùng tối đa 4 GB VRAM. Nếu không có GPU, app chạy bằng CPU.
6. App chạy nền và tự chạy khi đăng nhập.
7. App nhận mọi loại mic phổ biến, kể cả Bluetooth, và tự chọn mic bằng cách chấm điểm.
8. App có thể phát hành sau, nên chỉ dùng model và thư viện có license cho phép.
9. Cửa sổ có thanh thời gian để tua và danh sách bản đã đọc để nghe lại mà không chạy lại model.
10. Bản đã đọc chiếm tối đa 200 MB. Khi vượt mức này, app xóa bản cũ nhất.
11. Giao diện nền đen vũ trụ, chữ trắng, góc vuông sắc, chủ yếu đen trắng.

### Tiêu chí thành công và kết quả

| Chỉ số | Ngưỡng | Kết quả [Đo] |
|---|---|---|
| Từ lúc nhận lệnh đọc đến mẫu audio đầu tiên | p95 < 200 ms | 48 ms trong app; riêng model p95 46 ms |
| Từ lúc bấm dừng đến khi về trạng thái rảnh | p95 < 50 ms | 24–32 ms, gồm cả CLI (đo ở 0.1.0) |
| Từ lúc dừng nói đến khi có text | p95 < 700 ms | p50 299 ms, p95 451 ms (18 câu thật qua mic ảo) |
| CPU khi rảnh | < 1% một nhân | 0–0,5% |
| Từ lúc mở cửa sổ đến khi có dữ liệu | < 500 ms | 53 ms, RAM 28 MB |
| VRAM | ≤ 4 GB | 1,7 GB |
| Chạy liên tục 8 giờ | Không crash, RAM không tăng | Chưa đo. Đọc 150 câu liền: RAM dừng ở 746 MB (đo ở 0.1.0) |

Các số trên đo với loa ảo và mic ảo (`tests/sandbox.sh`). Tai nghe Bluetooth cộng thêm độ trễ riêng.

### Không làm trong bản đầu

Voice cloning, dịch, đồng bộ cloud, lưu nội dung đã nói, bản cho điện thoại.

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
| Giao diện | Slint 1.19, vẽ bằng CPU | License royalty-free yêu cầu hiện nhãn Slint, tab Cài đặt đã có |
| Phím tắt | Portal `GlobalShortcuts`, X11, hoặc phím tùy chỉnh của GNOME | App tự chọn, xem mục 4 |
| Đọc text bôi đen | `arboard`, PRIMARY qua XWayland | Không dùng Ctrl+C, vì phím này dừng chương trình trong terminal |
| Điền text | Ghi clipboard và PRIMARY, gửi Shift+Insert qua `/dev/uinput` | Không dùng portal `RemoteDesktop`, vì GNOME hiện biểu tượng điều khiển từ xa liên tục |
| Audio | `libpulse` | Chạy với PulseAudio (22.04) và PipeWire (từ 22.10). `cpal` không cho chọn đúng mic và theo dõi cắm rút |
| Nhận dạng | `transcribe-cpp`, chế độ `dynamic-backends` | Gói có 14 bản cho các đời CPU và một bản Vulkan, app nạp bản hợp với máy |
| Đọc | `ort` 2.0.0-rc.15, ONNX Runtime 1.31.1 của Microsoft | Khóa đúng version. Bản dựng sẵn của `ort` cần glibc 2.38 |
| Đóng gói | Build trong Docker Ubuntu 22.04 | Gói chỉ cần glibc 2.35. Script dừng nếu có file cần bản mới hơn |
| Biểu tượng trạng thái | `ksni` | GNOME cần extension AppIndicator |

## 4. Kiến trúc

```text
 Phím tắt ─► lar daemon (chạy nền, giữ sẵn model)
               ├─ đọc:  text bôi đen → tách đoạn → ZeroTTS → nén Opus → đổi tốc độ → libpulse
               └─ nói:  libpulse → lọc im lặng → Cohere → clipboard → Shift+Insert
                    ▲
                    │ Unix socket, mỗi dòng một JSON
                    ▼
             lar-ui (Slint, chỉ chạy khi mở cửa sổ) và lệnh lar
```

```text
crates/lar-core     cấu hình, tách đoạn, phím, chấm điểm mic, giao thức; không gọi hệ điều hành
crates/lar-daemon   chương trình lar: daemon và CLI
crates/lar-ui       cửa sổ: tab Đọc, Nói, Cài đặt
packaging/linux     systemd unit, .desktop, udev rule, script tạo .deb
```

### Cách nhận phím tắt

App chọn cách đầu tiên dùng được:

| Cách | Khi nào | Giữ phím để nói |
|---|---|---|
| Portal | Màn hình nền có portal `GlobalShortcuts` (GNOME 48 trở lên) | Có |
| X11 | Phiên X11. Nếu app khác đã giữ phím thì app chuyển sang cách GNOME. | Có, luôn biết lúc nhả phím |
| GNOME | Phiên Wayland của Ubuntu 22.04 và 24.04. GNOME chạy `lar key <việc>`, lặp lại khi giữ. | Có, app biết đã nhả khi phím ngừng lặp và bạn im lặng 0,5 s |
| Tự gán | Màn hình nền khác | Tùy màn hình nền có lặp lệnh khi giữ phím hay không |

### Bộ đệm loa

App để 30 ms audio ở máy chủ âm thanh, nên tiếng tắt khoảng 25 ms sau khi bấm dừng. Nếu máy không theo kịp và tiếng bị ngắt, app tự tăng dần đến 120 ms.

### Quy tắc hành vi

1. Nếu bấm phím nói khi đang đọc, app dừng đọc rồi mới thu âm.
2. PRIMARY giữ vùng bôi đen gần nhất. Vì vậy app đọc vùng gần nhất, kể cả khi bạn đã bỏ bôi đen.
3. Nếu app không có quyền gõ phím, text nằm trong clipboard và app hiện thông báo.
4. Sau khi dán 600 ms, app trả lại clipboard cũ.
5. App bỏ qua đoạn im lặng, để model không tự bịa chữ.
6. Mỗi lần nói tối đa 60 s.
7. App không ghi nội dung nói hoặc đọc vào log. App giữ câu vừa nói trong RAM để bạn chép lại khi dán hụt.
8. Nếu bạn nhả Ctrl, Alt hoặc Shift trước, Ubuntu không báo nhả phím. Phím ngừng lặp thì app thu tiếp đến khi bạn im lặng 0,5 s, nhưng không quá 5 s. Nhờ vậy, chạm phím khác khi đang giữ phím nói không làm mất câu.
9. Nếu mic bị rút khi đang thu, app nhận dạng phần đã nói và báo cho bạn.
10. App lưu bản đã đọc vào `~/.local/share/listenandrepeak/history`, chỉ bạn mở được. Bạn có thể tắt việc lưu trong Cài đặt.
11. Mở cửa sổ lần nữa thì cửa sổ mới thay cửa sổ cũ và giữ nguyên tab cùng text đang gõ.

### Chọn mic

`điểm = 40 × mức dùng + 50 × độ mới kết nối + 10 × loại kết nối`

- Mức dùng giảm một nửa sau mỗi 7 ngày. Chỉ lần thu có tiếng nói mới được tính.
- Mic mới phải hơn mic đang chọn trên 5 điểm thì app mới đổi.
- Mic ghim trong cài đặt luôn thắng.
- Mic không có tín hiệu bị bỏ qua trong 10 phút.
- App không bao giờ thu từ monitor của loa.

## 5. Kiểm thử

Mọi phép thử chạy trong môi trường tách hẳn khỏi phiên của bạn: máy chủ âm thanh, D-Bus, X11, clipboard và lịch sử riêng.

| Lệnh | Kiểm tra |
|---|---|
| `cargo test --release` | Logic phím, tách đoạn, chấm điểm mic, lịch sử, giao thức |
| `tests/sandbox.sh python3 tests/basic.py <wav>` | Đọc, tua, nghe lại, nhận dạng |
| `tests/sandbox.sh python3 tests/ui.py` | 12 thao tác chuột và phím trên cửa sổ thật |
| `tests/sandbox.sh tests/gnome.sh python3 tests/hotkeys.py` | Hai phím tắt: bấm, giữ, chạm phím khác khi đang nói |
| `MONITOR2=1440x1000 tests/sandbox.sh tests/gnome.sh python3 tests/monitors.py` | Kéo cửa sổ giữa hai màn hình khác tỉ lệ |
| `tests/sandbox.sh tests/x11.sh python3 tests/hotkeys.py` | Phím tắt trong phiên X11 |
| `tests/sandbox.sh tests/gnome.sh python3 tests/upgrade.py` | Thay phím GNOME của bản cũ, giữ phím bạn đã chọn (22.04, 24.04) |
| `tests/sandbox.sh python3 tests/tail.py` | Tiếng còn lại sau khi bấm dừng |
| `tests/distro/run.sh <22.04, 24.04 hoặc 26.04> <lệnh ở trên>` | Cài `.deb` vào đúng bản Ubuntu đó rồi thử. Đặt `GPU=0` để thử máy không có GPU |
| `tests/sandbox.sh python3 tests/attack.py <nhóm>` | Bấm dồn dập, dữ liệu hỏng, rút mic, tắt PipeWire, đầy ổ đĩa |

## 6. Rủi ro

| Rủi ro | Cách xử lý |
|---|---|
| Quyền `/dev/uinput` cho phép mọi chương trình của bạn gửi phím | Người phát hành phải ghi rõ trong phần giới thiệu app |
| App chậm chưa kịp dán khi clipboard cũ được trả lại | Tắt "Trả lại clipboard cũ" trong Cài đặt |
| `ort` còn là release candidate | Khóa version trong `Cargo.lock` |
| Bản NVIDIA driver mới xóa shader cache | Lần chạy đầu sau đó nạp model mất khoảng 18 s |
