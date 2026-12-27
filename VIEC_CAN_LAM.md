# Việc cần làm

Cập nhật: 2026-12-27. Đánh dấu `[x]` khi đã làm **và** đã kiểm chứng.

## Đang làm (theo thứ tự)

- [ ] **Phím tắt: chỉ 2 phím.** Đọc: bấm để đọc, dừng, nghe tiếp, chuyển đoạn; giữ để lùi 10 s. Nói: bấm để bật/tắt, giữ để nói. Bỏ 3 phím A, Z, X.
- [ ] **Giao diện mới:** nền đen vũ trụ, chữ trắng, góc vuông sắc kiểu cyberpunk, chủ yếu đen trắng.
  - [ ] Font đóng gói kèm app, đủ tiếng Việt, có font dự phòng cho ngôn ngữ khác.
  - [ ] Thanh thời gian: tua, dừng, nghe tiếp, ±10 s, tốc độ.
  - [ ] Danh sách bản đã đọc: bấm là nghe lại, xóa từng bản, xóa hết, hiện dung lượng trên 200 MB.
  - [ ] Ô dán text để đọc ngay trong cửa sổ.
  - [ ] Nút "Thiết lập phím tắt", nút "Mở log".
  - [ ] Hiện lỗi mà daemon trả về, không chỉ ghi ra log.
- [ ] **Thử tấn công và phản biện** bằng `agy`. Lần 1 dừng vì hết hạn mức Orchestrator, chưa có báo cáo.
- [ ] **Benchmark bản cuối**, đặc biệt câu Việt lẫn Anh: nhận dạng (WER, tỉ lệ đúng thuật ngữ Anh) và đọc (phát âm thuật ngữ Anh). Ghi vào `docs/benchmark-model.md`.
- [ ] **Push lên GitHub**, repo private.

## Đã xong

- [x] Phím đọc không còn bị nuốt khi nhả Ctrl/Alt/Shift trước (0.1.1).
- [x] Log chi tiết ở `~/.local/state/listenandrepeak/lar.log`, không chứa nội dung text (0.1.1).
- [x] Daemon: tua, nghe tiếp, lưu và nghe lại, giới hạn 200 MB, xóa bản cũ nhất (0.1.1).
- [x] Đang đọc mà bôi đen đoạn khác rồi bấm phím đọc thì chuyển sang đoạn mới (0.1.1).
- [x] Môi trường thử tách hẳn khỏi phiên người dùng: `tests/sandbox.sh`, `tests/gnome.sh`.

## Cần người dùng

- [ ] Quyết định: có gỡ AgentMemory khỏi máy không (repo Tennosh0 đã bỏ).
- [ ] Cắm mic để thử nhập giọng nói thật, cả tai nghe Bluetooth.
- [ ] Nghe 8 giọng và chọn giọng.

## Để sau

- [ ] Chạy liên tục 8 giờ, xem RAM và lỗi.
- [ ] Điền text khi còn giữ Ctrl/Alt/Shift: hiện mới giảm nhẹ, chép lại bằng `lar last`.
- [ ] Thử điền text trong Firefox, VS Code, terminal, LibreOffice.
- [ ] Bản cho Ubuntu cũ hơn 26.04, rồi các hệ điều hành khác.
- [ ] Chọn giấy phép trước khi công khai mã nguồn; kiểm tra email trong lịch sử git.
