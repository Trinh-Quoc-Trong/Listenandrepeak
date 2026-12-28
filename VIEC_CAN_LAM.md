# Việc cần làm

Cập nhật: 2026-12-29. Đánh dấu `[x]` khi đã làm **và** đã kiểm chứng.

## Cần người dùng

- [ ] Cắm mic để thử nhập giọng nói thật, cả tai nghe Bluetooth.
- [ ] Thử đọc và điền text trong Firefox, VS Code, terminal, LibreOffice.
- [ ] Nghe 8 giọng và chọn giọng.
- [ ] Quyết định: có gỡ AgentMemory khỏi máy không (repo Tennosh0 đã bỏ).
- [ ] Trước khi công khai repo: chọn license cho mã nguồn, và quyết định có giữ email trong lịch sử git không.
- [ ] Cài 0.3.0 trên máy Ubuntu 22.04, thử mic thật và loa thật. Các phép thử 22.04 và 24.04 mới chạy trong Docker.

## Để sau

- [ ] Tắt "Trả lại clipboard cũ" rồi nói một câu: phím đọc sẽ đọc chính câu đó.
- [ ] Nghe lại bản có giọng khác giọng đang chọn, dừng rồi bấm phím đọc: app đọc đoạn bôi đen, không nghe tiếp.
- [ ] App giữ vùng bôi đen bị treo thì hai phím tắt bị chặn, có lần 24 s.
- [ ] Khi có mic: đo xem tiếng đọc còn dư trong loa Bluetooth (trễ khoảng 0,16 s) có lọt vào đầu câu nói không.
- [ ] Chạy liên tục 8 giờ, xem RAM và lỗi.
- [ ] Điền text khi còn giữ Ctrl/Alt/Shift: hiện app chờ 200 ms, vẫn có thể hụt. Khi hụt, bấm **Chép vào clipboard** ở tab Nói.
- [ ] Nhận dạng từ Anh nói lướt trong câu Việt: hiện đúng 71,6% trên video công nghệ. Hướng thử: danh sách thuật ngữ riêng của bạn.
- [ ] Đo WER trên giọng của bạn.
- [ ] Tự quantize ZeroTTS từ weights gốc trước khi phát hành.
- [ ] Thử trên KDE. Sau đó là Linux khác, máy ARM, Windows, macOS.

## Đã xong

### 0.3.0

- [x] Một file `.deb` chạy trên Ubuntu 22.04, 24.04 và 26.04.
- [x] Âm thanh chạy với cả PulseAudio và PipeWire, không cần cầu nối.
- [x] Phím tắt chạy qua portal, X11 hoặc GNOME. Giữ phím để nói chạy được ở cả ba.
- [x] App không còn bị build riêng cho CPU của máy build.
- [x] Đọc tốn CPU như bản cũ dù đổi ONNX Runtime (0,65 giây CPU cho mỗi giây audio).

### 0.2.3

- [x] Giữ phím nói mà chạm phím khác: app vẫn thu đủ câu và không đọc chen vào.
- [x] Dùng nút trong cửa sổ khi đang nói, hoặc tạm dừng bằng nút: đoạn mới bôi đen không bị bỏ qua.
- [x] Kéo cửa sổ sang màn hình có tỉ lệ khác không còn hình rác.
- [x] Cài đặt ghi rõ: Auto dùng GPU rời, phần đọc chạy bằng CPU.

### 0.2.2

- [x] Bỏ dòng dung lượng và dòng độ trễ ở tab Đọc; nút ngôn ngữ là VI, EN, Auto.

### 0.2.1

- [x] Bôi đen đoạn mới rồi bấm phím đọc trong lúc đang nói: nói xong, bấm lại thì app đọc đúng đoạn mới.

### 0.2.0

- [x] Chỉ còn 2 phím tắt, bấm và giữ làm việc khác nhau. Bỏ 3 phím A, Z, X.
- [x] Giao diện mới: nền đen vũ trụ, chữ trắng, góc vuông sắc, font đóng gói kèm app.
- [x] Thanh thời gian: tua, dừng, nghe tiếp, ±10 s, tốc độ.
- [x] Danh sách bản đã đọc: nghe lại, xóa từng bản, xóa hết, tối đa 200 MB.
- [x] Ô dán text để đọc trong cửa sổ, nút Thiết lập phím tắt, nút Mở log, hiện lỗi của daemon.
- [x] Icon riêng ở khay hệ thống, không còn trùng icon micro của hệ thống.
- [x] `agy` tấn công và phản biện: 14 phát hiện, xem [phan-bien-03.md](docs/review/phan-bien-03.md).
- [x] Benchmark bản cuối, gồm phần song ngữ: [benchmark-model.md](docs/benchmark-model.md).
- [x] Đưa lên GitHub, repo private.

### 0.1.1

- [x] Phím đọc không còn bị nuốt khi nhả Ctrl/Alt/Shift trước.
- [x] Log chi tiết ở `~/.local/state/listenandrepeak/`, không chứa nội dung text.
- [x] Daemon: tua, nghe tiếp, lưu và nghe lại, giới hạn 200 MB, xóa bản cũ nhất.
- [x] Đang đọc mà bôi đen đoạn khác rồi bấm phím đọc thì chuyển sang đoạn mới.
- [x] Môi trường thử tách hẳn khỏi phiên người dùng: `tests/sandbox.sh`, `tests/gnome.sh`.
