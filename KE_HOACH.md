# Kế hoạch: Listenandrepeak

Phiên bản 0.1, ngày 2026-12-25. Trạng thái: chờ duyệt, chưa viết code.

Nhãn dùng trong file:

- **[Đo]**: đã chạy và đo trên máy này.
- **[Suy luận]**: có cơ sở kỹ thuật, chưa thử.
- **[Giả định]**: tôi tự chọn, bạn có thể đổi.

## 1. Mục tiêu

App chạy nền trên máy, offline 100%, có hai tính năng:

| | STT | TTS |
|---|---|---|
| Bạn làm | Giữ phím tắt rồi nói | Bôi đen text rồi bấm phím tắt |
| App làm | Điền text vào vị trí con trỏ | Đọc đoạn đó ngay |
| Kết thúc | Nhả phím | Hết đoạn, hoặc bấm lại để dừng |

### Yêu cầu bắt buộc

1. Viết bằng Rust mọi phần có thể viết bằng Rust. Bản phát hành không cần Python.
2. Ưu tiên chạy mượt trên Ubuntu. Kiến trúc phải cho phép thêm hệ điều hành khác.
3. Giao diện là cửa sổ native. Không dùng localhost, không dùng trình duyệt.
4. App không cần mạng khi chạy. Chỉ bước tải model lần đầu cần mạng.
5. Hai phím tắt hoạt động trong mọi app.

### Tiêu chí thành công cho Ubuntu

| Chỉ số | Ngưỡng |
|---|---|
| TTS, từ lúc bấm phím đến mẫu audio đầu tiên gửi ra PipeWire (GPU) | p95 < 200 ms |
| TTS, cùng phép đo (CPU) | p95 < 600 ms |
| TTS, từ lúc bấm dừng đến khi ngừng gửi audio | p95 < 50 ms |
| STT, từ lúc nhả phím đến khi text xuất hiện, câu nói 5 s (GPU) | p95 < 700 ms |
| CPU khi rảnh | < 1% của một nhân |
| Từ lúc mở cửa sổ đến khi dùng được | < 500 ms |
| Chạy liên tục 8 giờ | Không crash, RAM không tăng dần |

Các ngưỡng này là **[Giả định]**. Tai nghe Bluetooth cộng thêm độ trễ riêng, ngoài phạm vi của app.

### Không làm trong bản đầu

Voice cloning, dịch, đồng bộ cloud, lịch sử hội thoại, bản cho điện thoại.

## 2. Hiện trạng máy

- **[Đo]** Ubuntu 26.04, GNOME 50.1 trên Wayland, RTX 3060 12 GB, i5-14400F, RAM 30 GiB.
- **[Đo]** VieNeu-TTS-v3-Turbo bằng code Python, từ lúc gọi hàm đến chunk audio đầu tiên:

  | Backend | Audio đầu tiên | RTF |
  |---|---|---|
  | PyTorch, GPU | 70–89 ms | 0,38–0,43 |
  | ONNX Runtime fp32, CPU | 269–414 ms | 0,66–0,79 |

  RTF nhỏ hơn 1 nghĩa là model sinh audio nhanh hơn tốc độ phát. Phép đo gồm 3 câu, mỗi câu 5 lần, không tính phím tắt và loa.
- **[Đo]** GNOME có portal `GlobalShortcuts`, `RemoteDesktop` và `Clipboard`.
- **[Đo]** Chưa có Rust. Bản `cargo` trong `apt` là 1.93, nhưng Slint 1.19.1 cần Rust 1.95. Vì vậy phải cài bằng `rustup`.

**CẢNH BÁO:** Cắm microphone hoặc chọn mic của tai nghe trước khi làm STT. Hiện máy không có nguồn thu âm nào hoạt động: hai cổng mic báo `not available`, tai nghe Bluetooth đang ở chế độ chỉ nghe (A2DP). Khi bật mic Bluetooth, tai nghe chuyển sang chế độ headset và âm thanh nghe kém đi.

## 3. Công nghệ

### Giao diện: chọn Slint

| Tiêu chí | Slint | egui | iced | Tauri |
|---|---|---|---|---|
| Cửa sổ native | Có | Có | Có | Có, nội dung là webview |
| Ngôn ngữ UI | Markup biên dịch sẵn | Rust | Rust | HTML, CSS, JS |
| Phụ thuộc WebKit | Không | Không | Không | Có, trên Linux |
| Hợp với cửa sổ cài đặt | Tốt | Được | Tốt | Tốt |
| License | GPL, royalty-free hoặc thương mại | MIT/Apache | MIT | MIT/Apache |

Lý do chọn: Slint không cần webview, biên dịch UI trước khi chạy và hỗ trợ nhiều hệ điều hành. Phương án dự phòng là egui. Tôi chưa đo RAM và thời gian mở của bốn lựa chọn; giai đoạn 0 sẽ đo Slint.

Nếu sau này app là mã nguồn đóng, đọc kỹ điều kiện của license royalty-free trước khi phát hành.

### Các phần khác

| Phần | Lựa chọn đầu | Dự phòng |
|---|---|---|
| Phím tắt | `ashpd` 0.14, portal `GlobalShortcuts` | Phím tắt GNOME gọi CLI `lar` |
| Đọc text bôi đen | `x11rb`, PRIMARY selection qua XWayland | Gửi Ctrl+C rồi khôi phục clipboard |
| Điền text | Ghi clipboard rồi gửi tổ hợp dán qua `RemoteDesktop` (`ashpd` + `reis`) | `/dev/uinput`, cần cấp quyền một lần |
| Audio | `cpal` + `rtrb` | `pipewire` |
| TTS | VieNeu-TTS-v3-Turbo ONNX qua `ort` | Tạm dùng worker Python khi phát triển |
| STT | Whisper large-v3-turbo qua `whisper-rs` | `sherpa-onnx` |
| Tray icon | `ksni` trên Linux | `tray-icon` cho hệ khác |

- **Dán thay vì gõ từng phím:** bộ gõ Bamboo có thể biến đổi các phím mô phỏng và làm sai dấu **[Suy luận]**.
- **G2P cho TTS:** thư viện `sea-g2p` có lõi Rust và license Apache-2.0 **[Đo]**. Tên này không có trên crates.io, nên phải lấy lõi Rust từ repo gốc.
- **`ort`** vẫn là bản release candidate (2.0.0-rc.15). Khóa đúng version trong `Cargo.lock`.
- ONNX Runtime và whisper.cpp là C++. App gọi chúng từ Rust; viết lại chúng không có lợi.

## 4. Kiến trúc

```text
 Phím tắt ──► lar-daemon (chạy nền, giữ sẵn model)
                ├─ TTS: text bôi đen → tách câu → G2P → model → loa
                ├─ STT: mic → model → clipboard → dán
                └─ tray icon
                     ▲
                     │ Unix socket (không mở cổng mạng)
                     ▼
              lar-ui (Slint, chỉ chạy khi mở cửa sổ)
```

Tách hai process có hai lợi ích: đóng cửa sổ thì giải phóng RAM của UI, và lỗi UI không làm dừng daemon.

```text
crates/
  lar-core/      state machine, tách câu, cấu hình, trait; không gọi API của hệ điều hành
  lar-audio/     thu và phát audio
  lar-tts/       VieNeu ONNX, G2P
  lar-stt/       Whisper
  lar-platform/  phím tắt, selection, dán text; mỗi hệ điều hành một module
  lar-ipc/       kiểu message và Unix socket
apps/
  lar-daemon/    lar-ui/    lar/ (CLI)
```

Bốn trait trong `lar-core` giữ phần riêng của từng hệ điều hành và từng model ở ngoài:

```rust
trait HotkeySource  { fn events(&mut self) -> Receiver<HotkeyEvent>; }  // Pressed, Released
trait TextBridge    { fn selected_text(&self) -> Result<String>; fn insert(&self, text: &str) -> Result<()>; }
trait TtsEngine     { fn stream(&self, sentence: &str, opts: &TtsOptions, out: &mut dyn FnMut(&[f32]) -> Flow) -> Result<()>; }
trait SttEngine     { fn transcribe(&self, pcm_16k: &[f32], opts: &SttOptions) -> Result<String>; }
```

### Quy tắc hành vi

1. Daemon chỉ ở một trong bốn trạng thái: `Idle`, `Speaking`, `Recording`, `Transcribing`.
2. Nếu bấm phím STT khi đang đọc, app dừng đọc rồi mới thu âm.
3. Khi dừng, app hủy inference và xóa audio đang chờ phát.
4. Nếu không có text bôi đen, app phát tiếng báo ngắn và không đọc text cũ.
5. Nếu dán thất bại, app giữ text trong clipboard và hiện thông báo.
6. Nếu dán thành công, app khôi phục nội dung clipboard cũ.
7. App không ghi nội dung nói hoặc đọc vào log.
8. Nếu GPU lỗi hoặc hết VRAM, app chuyển sang CPU và báo cho bạn.

### Giao diện

Cửa sổ có 4 trang: Chung (trạng thái, tự khởi động), Đọc (giọng, tốc độ, nút nghe thử), Nhập giọng nói (microphone, ngôn ngữ, mức âm lượng), Model (tải, xóa, chọn GPU hoặc CPU).

Trạng thái thu âm hiện bằng màu tray icon và tiếng báo. Trên GNOME Wayland, app thường không tự đặt được cửa sổ nổi ở vị trí tùy ý **[Suy luận]**.

## 5. Các giai đoạn

### Giai đoạn 0: thử các điểm rủi ro

Mỗi mục là một chương trình Rust nhỏ, dùng xong thì bỏ.

- [ ] Cài Rust stable ≥ 1.95 bằng `rustup`. Lập danh sách gói `apt` cần thêm để bạn duyệt và chạy.
- [ ] **Phím tắt:** portal báo cả lúc bấm và lúc nhả; phím vẫn chạy sau khi đăng nhập lại.
- [ ] **Text bôi đen:** đọc đúng từ Firefox, Chrome, VS Code, terminal, PDF viewer và LibreOffice.
- [ ] **Dán text:** dán đúng tiếng Việt vào cùng các app nhận nhập liệu, kể cả khi Bamboo bật. Terminal dùng Ctrl+Shift+V, nên thử thêm Shift+Insert.
- [ ] **Quyền portal:** GNOME chỉ hỏi quyền một lần và app dùng lại được quyền đó.
- [ ] **TTS:** chạy VieNeu ONNX bằng `ort` trên CPU và CUDA; so audio với bản Python.
- [ ] **STT:** đo độ trễ và WER trên ít nhất 30 câu bạn tự thu, gồm tiếng Việt, tiếng Anh và câu trộn.
- [ ] **Slint:** đo RAM, thời gian mở cửa sổ và gõ tiếng Việt vào ô nhập.

**Cổng quyết định:** mỗi mục phải đạt bằng lựa chọn đầu hoặc dự phòng. Ghi kết quả vào `docs/spike-results.md`, rồi cập nhật kế hoạch này.

### Giai đoạn 1: TTS dùng được hằng ngày

- [ ] Tạo Cargo workspace, `lar-core` và state machine có unit test.
- [ ] Tách câu Việt–Anh. Test số thập phân, viết tắt, URL, danh sách và câu rất dài.
- [ ] Làm `lar-tts`, `lar-audio` và phát streaming.
- [ ] Nối phím tắt với text bôi đen, thêm dừng ngay.
- [ ] Ghi thời gian từng bước và thêm lệnh `lar bench`.

**Xong khi:** bôi đen text trong 6 app ở giai đoạn 0 đều đọc được, và các ngưỡng TTS đạt qua 100 lần bấm.

### Giai đoạn 2: STT dùng được hằng ngày

- [ ] Thu âm 16 kHz mono khi giữ phím. Bỏ qua đoạn không có tiếng nói để tránh Whisper tự bịa chữ.
- [ ] Làm `lar-stt` với ngôn ngữ tự nhận, Việt hoặc Anh.
- [ ] Dán text và khôi phục clipboard.
- [ ] Xử lý lỗi: rút microphone khi đang thu, câu dài trên 60 s, mất quyền portal.

**Xong khi:** ngưỡng STT đạt qua 100 lần và không mất text khi dán lỗi.

### Giai đoạn 3: giao diện và cài đặt

- [ ] Làm `lar-ipc`, `lar-ui` với 4 trang, và tray icon.
- [ ] Tải model lần đầu: hiện tiến độ, tải tiếp khi đứt mạng, kiểm tra SHA-256.
- [ ] Tự khởi động bằng `systemd --user`.
- [ ] Đóng gói `.deb`. Thử cài trên một tài khoản Ubuntu mới.

**Xong khi:** người mới cài và dùng được cả hai tính năng mà không mở terminal, và app qua bài chạy 8 giờ.

### Giai đoạn 4: hệ điều hành khác

Thứ tự đề xuất: Linux khác (KDE, X11), Windows, macOS. Mỗi hệ cần một module mới trong `lar-platform` và một lần đo lại backend GPU. Android và iOS cần thiết kế riêng, vì hai hệ này giới hạn phím tắt toàn cục và việc điền text vào app khác.

## 6. Rủi ro chính

| Rủi ro | Cách xử lý |
|---|---|
| GNOME giới hạn việc đọc selection và gửi phím từ app nền | Thử đầu tiên ở giai đoạn 0; có phương án dự phòng |
| Chuyển pipeline VieNeu sang Rust sai lệch so với Python | So token và audio với bản Python dùng cùng seed hoặc greedy decoding |
| STT kém khi trộn Việt–Anh | Đo trên giọng của bạn trước khi chốt model |
| TTS và STT cùng nạp vượt VRAM | Đo VRAM ở giai đoạn 0; cho phép một model chạy CPU |
| License của model hoặc codec không cho phân phối lại | Kiểm tra từng license trước giai đoạn 3 |

## 7. Điểm cần bạn chốt

Nếu bạn chưa trả lời, tôi dùng giá trị mặc định dưới đây.

1. **Ngôn ngữ chính:** tiếng Việt có trộn thuật ngữ tiếng Anh.
2. **Cách nói:** giữ phím để thu, nhả phím để điền text.
3. **Phím tắt:** Super+Alt+R để đọc, Super+Alt+S để nói. Giai đoạn 0 sẽ kiểm tra phím có trùng không.
4. **Phát hành:** dùng cá nhân trước. License của app chốt trước khi công khai.
