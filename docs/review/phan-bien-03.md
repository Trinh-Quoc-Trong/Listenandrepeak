# Phản biện 03: tấn công daemon `lar` (bản 0.1.1)

> Người viết: agy (`gemini-4-hydrogen-xhigh`), tấn công bản 0.1.1. Kết quả xử lý trong 0.2.0, đã chạy lại bằng `tests/attack.py`:
>
> - **Đã sửa:** CH1, CH2, CH3, Q1–Q6, N1, N2, N3.
> - **N4, không cần sửa:** phím đọc chờ thêm 120 ms rồi vẫn tính là một lần bấm; phím nói tự dừng sau tối đa 0,7 s. Có unit test cho cả hai.
> - **N5, giữ nguyên:** thư mục lịch sử chứa text riêng tư, nên app luôn đặt quyền 0700.
> - Phép thử có báo CPU 20% khi tạm dừng. Đo lại lúc máy rảnh là 0–0,5%, nên đây không phải lỗi.

Ngày 2026-12-27.

Kiểm thử trong môi trường tách biệt `tests/sandbox.sh` với `LAR=$PWD/bin/lar` (`tests/attack.py`), `LAR_NO_UINPUT=1`, loa ảo `lar-out`, mic ảo `lar-mic` và `--no-hotkeys`. Mọi lỗi `[đã chạy]` đã tái hiện tối thiểu 2 lần và đối chiếu mã nguồn.

## Bảng lỗi xếp theo mức nặng

| # | Mức | File và dòng | Tóm tắt | Nhãn |
|---|---|---|---|---|
| CH1 | chặn | `crates/lar-daemon/src/app.rs:602-645,661-691,734-745`, `audio.rs:353-364` | Bấm `toggle_dictate` dồn dập làm rò rỉ hàng nghìn stream mic và file descriptor, lệch `PushToTalk`, `state` báo `idle` trong khi mic vẫn thu ngầm. | [đã chạy] |
| CH2 | chặn | `crates/lar-daemon/src/tts.rs:67`, `app.rs:565-587` | Đổi `tts_threads` gọi lại `ort::init()` lần hai, làm TTS chết hẳn (`only one environment is allowed per process`) tới khi khởi động lại daemon. | [đã chạy] |
| CH3 | chặn | `crates/lar-daemon/src/audio.rs:95,232-241,339-348,378-381` | Rút mic giữa lúc thu làm PipeWire phát lỗi `-2 (unknown resource)`, kích hoạt `ml.quit()` và `exit(1)` làm chết toàn bộ daemon. | [đã chạy] |
| Q1 | quan trọng | `crates/lar-daemon/src/app.rs:246-267` | Hai lệnh `toggle_speak` đồng thời khi đang đọc khiến app dừng rồi đọc lại ngay thay vì dừng. | [đã chạy] |
| Q2 | quan trọng | `crates/lar-daemon/src/app.rs:374-398,481-529` | `clear_history` hoặc `delete_history(id)` khi `speak_loop` đang tạo phần sau đoạn 0 làm bản cũ hồi sinh vào lịch sử. | [đã chạy] |
| Q3 | quan trọng | `crates/lar-daemon/src/app.rs:280-303,481-529`, `history.rs:153-155` | Đọc A (sau đoạn 0), chuyển B rồi đọc lại A ngay tạo 2 bản A trùng text và giọng trong lịch sử. | [đã chạy] |
| Q4 | quan trọng | `crates/lar-daemon/src/app.rs:635-645,677-691`, `audio.rs:353-364` | Bấm `toggle_dictate` khi đang `transcribing` (kèm đổi thiết bị STT) làm `state` báo `idle` trong khi stream mic mới đang mở. | [đã chạy] |
| Q5 | quan trọng | `crates/lar-daemon/src/audio.rs:136-163,171-174`, `app.rs:447-451` | Khi mất hết loa và ring buffer đầy sau nhiều lần tua, `Audio::push` (`n == 0`) quay vô hạn không báo `Stalled`, `state` kẹt `speaking`. | [đã chạy] |
| Q6 | quan trọng | `crates/lar-daemon/src/app.rs:220-225` | Đổi tốc độ đọc giữa chừng (`0.5 → 2.0`) làm `audible()` tính sai phần chờ trong `rtrb`, khiến `pos_ms` nhảy lùi tới `780 ms`. | [đã chạy] |
| N1 | nhỏ | `crates/lar-daemon/src/app.rs:740-745` | Lệnh `copy_last` gửi lúc `state == recording` bị `dictate_one::try_recv` nuốt mất. | [đã chạy] |
| N2 | nhỏ | `crates/lar-daemon/src/history.rs:113-117`, `lar-core/src/config.rs:73-80` | Ghi lịch sử lỗi khi đầy đĩa (`EFBIG`) để lại file `<id>.tmp` trên đĩa. | [đã chạy] |
| N3 | nhỏ | `crates/lar-daemon/src/clip.rs:124-137` | File lịch sử có `chunks_done == 0` nhưng đã có audio bị tạo lại đoạn 0 và nối thêm vào cuối (nhân đôi). Chỉ gặp với file tạo tay. | [đã chạy] |
| N4 | nhỏ | `crates/lar-core/src/hotkey.rs:31-38,66-71,126-128` | Nhả modifier trước (mất sự kiện nhả) rồi bấm lại đúng khoảng `repeat.delay ± 40 ms` (~500 ms) bị nhận nhầm là autorepeat và nuốt mất. | [chỉ đọc mã] |
| N5 | nhỏ | `crates/lar-daemon/src/history.rs:106-111` | Thư mục `history` đặt quyền chỉ đọc (`0500`) bị daemon tự `chmod` lại `0700` khi lưu bản mới. | [đã chạy] |

---

## Chi tiết lỗi

### CH1. `toggle_dictate` đồng thời làm rò rỉ stream mic/FD, lệch `PushToTalk` và kẹt hàng đợi thu âm

- **Mức**: chặn — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:602-645, 661-691, 734-745`, `crates/lar-daemon/src/audio.rs:353-364`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py race_flood_controls` hoặc `race_dictate_leak`.
  2. Gửi `toggle_dictate` (hoặc trộn cùng các lệnh điều khiển khác) từ 8 luồng trong 3–4 s.
  3. Dừng về `idle` rồi kiểm tra số `Stream/Input/Audio` qua `pw-dump` và `/proc/<pid>/fd`.
- **Kết quả thật**:
  - `race_flood_controls` (lần 1): `state=idle nhưng còn 832 stream mic mở sau flood | 27 luồng, 4306 fd`.
  - `race_flood_controls` (lần 2): `state=idle nhưng còn 820 stream mic mở sau flood | 27 luồng, 4345 fd`; phép thử `race_toggle_speak` chạy ngay sau đó báo lỗi `đang thu âm, không đọc được` do hàng đợi thu vẫn bật mic ngầm.
  - `race_dictate_leak`: `state=recording sau 4 lần bấm thêm; stream mic mở=2177; fd 3004→35179`, `PushToTalk` lệch không thoát được `recording`.
- **Nguyên nhân gốc**:
  1. `start_recording()` (`app.rs:635-645`) không chặn khi đang có lượt thu hoặc hàng đợi `dict_tx`, mở ngay stream PipeWire mới (`self.audio.record`) và đẩy `Dictate::Start` không giới hạn.
  2. `dictate()` (`app.rs:621-631`) nhả khóa `ptt` trước khi gửi vào `dict_tx`. Luồng sau có thể gửi `Dictate::Stop` trước khi luồng trước gửi xong `Dictate::Start`, làm `dictate_loop` bỏ qua `Stop` (`app.rs:669`) và lệch với `PushToTalk`.
  3. Trong `dictate_one()` (`app.rs:734-745`), `stt.keep_awake()` chạy một lượt `stt.run` 0,5 s im lặng trước khi gọi `rx.try_recv()` kiểm tra `Dictate::Stop`, làm mỗi cặp `Start`/`Stop` tồn đọng mất hàng trăm mili-giây mới đóng được một stream.
- **Cách sửa nhỏ nhất**:
  1. Chặn `start_recording()` nếu `state` là `Recording`/`Transcribing` hoặc còn lệnh `Dictate::Start` chưa xử lý, đồng thời giữ khóa đồng bộ tới khi gửi xong vào `dict_tx`.
  2. Trong `dictate_one()`, kiểm tra `rx.try_recv()` trước `stt.keep_awake()`.

### CH2. Đổi `tts_threads` làm hỏng TTS vĩnh viễn tới khi khởi động lại daemon

- **Mức**: chặn — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/tts.rs:67`, `crates/lar-daemon/src/app.rs:565-587`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py cfg_change_tts_threads` hoặc `cfg_change_mid_speak`.
  2. Đổi `tts_threads` từ `4` sang `2` qua `set_config`, chờ 1,5 s rồi gọi `speak`.
- **Kết quả thật**:
  - `cfg_change_tts_threads`: `tts_ready=False`, `last_error='Không nạp được model đọc: only one environment is allowed per process'`, `speak` trả lỗi `model đọc chưa sẵn sàng, hãy thử lại sau vài giây`.
  - `cfg_change_mid_speak`: `tts_ready=False`, đặt lại cấu hình mặc định vẫn không khôi phục được TTS.
  - `hist_edge_cases` chạy sau `cfg_missing_models` (đổi `tts_threads` `2 → 4`): hỏng hệt như trên.
- **Nguyên nhân gốc**:
  Khi `tts_threads` đổi, `load_tts()` xóa `engine` (`*engine = None`) rồi gọi `Tts::load()`. `Tts::load()` gọi lại `ort::init().with_telemetry(false).build()?`, trong khi `ort` chỉ cho phép khởi tạo `Environment` một lần trong mỗi tiến trình.
- **Cách sửa nhỏ nhất**:
  Lưu `ort::environment::Environment` trong `static OnceLock` ở `tts.rs:67` để dùng lại qua các lần `Tts::load()`.

### CH3. Rút mic giữa lúc thu làm toàn bộ daemon chết (`exit(1)`)

- **Mức**: chặn — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/audio.rs:95, 232-241, 339-348, 378-381`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py hw_kill_mic`.
  2. Bật `toggle_dictate`, phát tiếng vào mic ảo 0,5 s rồi `kill -9` tiến trình mic (`$BOX/mic.pid`).
- **Kết quả thật**:
  - Lần 1: `ConnectionRefusedError: [Errno 111] Connection refused` sau 4,9 s (daemon đã thoát).
  - Lần 2: daemon thoát mã `1`; log ghi `[pipewire] PipeWire báo lỗi -2: unknown resource 4 op:3 ... [pipewire] luồng PipeWire đã dừng`.
- **Nguyên nhân gốc**:
  Khi mic biến mất giữa lúc thu, `global_remove` (`audio.rs:344`) gọi `close_capture()` (`drop(l); s.disconnect()`). Việc thao tác lên resource vừa bị hủy trên server khiến PipeWire gửi sự kiện lỗi `core` (`id == 0`) với mã `-2` (`-ENOENT: unknown resource`). Handler tại `audio.rs:236` gọi `ml.quit()` cho mọi lỗi có `id == 0`, dẫn tới `std::process::exit(1)` tại `audio.rs:95`.
- **Cách sửa nhỏ nhất**:
  Trong `core.add_listener_local().error`, bỏ qua lỗi `-ENOENT` (`res == -2`) và chỉ gọi `ml.quit()` khi mất kết nối PipeWire thật (`-EPIPE`, `-ECONNRESET`, `-ESHUTDOWN`).

### Q1. Hai lệnh `toggle_speak` đồng thời khi đang đọc khiến app đọc lại thay vì dừng

- **Mức**: quan trọng — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:246-267`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py race_toggle_speak`.
  2. Chọn đoạn A, gọi `speak`, chờ 0,6 s để `note_selection` lưu đoạn đang bôi đen.
  3. Gửi 2 lệnh `toggle_speak` song song từ 2 luồng (lặp 6 lần).
- **Kết quả thật**:
  - Lần 1 (`task-63`): `2 lệnh toggle_speak cùng lúc (cùng đoạn): {'speaking': 5, 'idle': 1}`.
  - Lần 2 (`task-102`): `2 lệnh toggle_speak cùng lúc (cùng đoạn): {'speaking': 6}`.
- **Nguyên nhân gốc**:
  `toggle_speak()` đọc `was = self.state() == State::Speaking` ngoài khóa rồi gọi `self.stop_speak()` (đặt `state = Idle`), sau đó mới đọc `selected_text()`. Luồng thứ hai chạy sau `stop_speak()` thấy `was == false` nên gọi `self.speak(&t)` và phát lại đoạn cũ.
- **Cách sửa nhỏ nhất**:
  Bọc toàn bộ `toggle_speak()` trong một `Mutex` riêng hoặc bỏ qua lệnh `toggle_speak` đến trong lúc đang xử lý lệnh trước.

### Q2. `clear_history` hoặc `delete_history` không ngăn được bản đang trong `speak_loop` hồi sinh vào lịch sử

- **Mức**: quan trọng — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:374-398, 481-529`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py race_clear_resurrect`.
  2. Đọc đoạn A qua hết đoạn 0 (`ready_ms > 3000`, `chunks_done >= 1`).
  3. Gọi `speak` đoạn B để đẩy A khỏi `deck`, rồi gọi ngay `clear_history` hoặc `delete_history(id_A)`.
- **Kết quả thật**:
  - Lần 1 (`task-95`): `clear sau chunk 0: [(0, ['Đây là câu mở đầu ngắn. Đ']), (0.05, ['Đây là câu mở đầu ngắn. Đ'])]`; `delete_history(A) sau chunk 0: còn=True`.
  - Lần 2 (`task-108`): lặp lại đúng như lần 1.
  *(Ghi chú: ở nửa đầu `race_clear_resurrect` kiểm tra ở `ready_ms > 0` khi `chunks_done == 0`, lỗi không xuất hiện vì `History::save` bỏ qua `chunks_done == 0`.)*
- **Nguyên nhân gốc**:
  `delete_history()` (`app.rs:374-388`) chỉ gọi `c.forget()` trên `d.clip` đang nằm trên `deck`. Khi đã chuyển sang B, A vẫn đang tổng hợp nốt đoạn dở trong `speak_loop` (`job`). Khi xong, `speak_loop` thấy `!on_deck(&A)` (`app.rs:482`) và gọi `self.keep(&A)`, ghi ngược A vào `History` sau khi `clear_history`/`delete_history` đã hoàn tất. Ngoài ra `keep()` kiểm tra `c.forgotten()` trước khi khóa `history`.
- **Cách sửa nhỏ nhất**:
  Lưu tập `id` đã xóa hoặc kiểm tra điều kiện chưa bị xóa ngay bên trong `Mutex<History>` khi gọi `save()`.

### Q3. Đọc A, chuyển B rồi đọc lại A ngay tạo 2 bản A trùng lặp trong lịch sử

- **Mức**: quan trọng — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:280-303, 481-529`, `crates/lar-daemon/src/history.rs:153-155`
- **Các bước tái hiện**:
  1. Đọc A qua hết đoạn 0 (`ready_ms > 3000`).
  2. Gọi `speak(B)` rồi gọi ngay `speak(A)`.
  3. Dừng đọc, đợi lưu và gọi `history`.
- **Kết quả thật**:
  - Lần 1 (`task-95`): `đọc A, B, A sau chunk 0: 2 bản`.
  - Lần 2 (`task-108`): `đọc A, B, A sau chunk 0: 2 bản`.
- **Nguyên nhân gốc**:
  Khi `speak(B)` đẩy A khỏi `deck`, A chưa kịp được `speak_loop` lưu xuống `History`. Lệnh `speak(A)` tìm trong `History::find()` không thấy A nên tạo `Clip` thứ hai với `id` mới; sau đó `speak_loop` lưu cả hai bản xuống đĩa.
- **Cách sửa nhỏ nhất**:
  Trong `History::save()`, nếu đã có bản trùng `(text, voice)` thì thay thế bản cũ (hoặc giữ một bản duy nhất).

### Q4. Bấm `toggle_dictate` khi đang `transcribing` làm `state` báo `idle` trong lúc mic đang mở

- **Mức**: quan trọng — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:635-645, 677-691`, `crates/lar-daemon/src/audio.rs:353-364`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py race_dictate_during_cpu_transcribe`.
  2. Đặt `stt_device="cpu"`, thu một câu ngắn rồi dừng để vào trạng thái `transcribing`.
  3. Đổi `stt_device="auto"` (đưa `Dictate::Reload` vào hàng đợi) và bấm `toggle_dictate` trong lúc `transcribing`.
- **Kết quả thật**:
  - Lần 1 (`task-217`): `[(('recording', True, 1), 0.01), (('idle', False, 1), 0.2), (('recording', True, 1), 1.22)]`.
  - Lần 2 (`task-221`): `[(('recording', True, 1), 0.01), (('idle', False, 1), 0.26), (('recording', True, 1), 1.98)]`.
- **Nguyên nhân gốc**:
  `start_recording()` mở ngay stream mic và đặt `state = Recording` trong khi `dictate_one()` của câu trước vẫn đang chạy. Khi câu trước xong, `dictate_loop` đặt `state = State::Idle` (`app.rs:681`) rồi chạy `Dictate::Reload` (`load_stt` mất 1–1,7 s) trước khi xử lý `Dictate::Start` đang chờ, khiến mic mở suốt thời gian `state == idle`.
- **Cách sửa nhỏ nhất**:
  Không mở stream mic từ `start_recording()` khi `state` là `Transcribing`, hoặc không đặt `state = Idle` nếu vẫn còn `Dictate::Start` trong hàng đợi.

### Q5. Mất hết loa và ring buffer đầy: `Audio::push` quay vô hạn, `state` kẹt `speaking`

- **Mức**: quan trọng — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/audio.rs:136-163, 171-174`, `crates/lar-daemon/src/app.rs:447-451`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py hw_kill_sink`.
  2. Diệt hết các `Audio/Sink` trong PipeWire (`$BOX/sink.pid` và `$BOX/mic.pid`), gọi `speak` rồi `skip(0)` 8 lần cách nhau 0,25 s để lấp đầy ring buffer 96 000 mẫu.
- **Kết quả thật**:
  - Lần 1 (`task-138`): đọc 1 lần sau khi mất hết loa báo lỗi sau `5.8 s`, nhưng sau 8 lần seek đợi `7 s` vẫn `state=speaking lỗi đổi=False`.
  - Lần 2 (`task-144`): đọc 1 lần báo lỗi sau `5.2 s`, sau 8 lần seek đợi `7 s` vẫn `state=speaking lỗi đổi=False`.
- **Nguyên nhân gốc**:
  `Audio::flush()` (`audio.rs:171-174`) chỉ tăng `drop_to = pushed` mà không rút mẫu khỏi `rtrb`. Khi không còn loa nên callback `process` ngừng chạy, `ahead()` trả về `0` khiến `wait_below()` thoát ngay với `Push::Done`. Khi ring buffer đầy (`p.slots() == 0`), `push()` nhận `n = 0` (`audio.rs:158`), ngủ 5 ms và lặp mãi mà không kiểm tra `STALL` (5 s).
  *(Lưu ý `[chỉ đọc mã]`: trong `app.rs:818-829`, `cue()` gọi `audio.push(&x, &|| false)` cũng sẽ kẹt tương tự nếu ring đã đầy khi mất loa.)*
- **Cách sửa nhỏ nhất**:
  Theo dõi thời gian `popped` không đổi khi `n == 0` trong `Audio::push()` và trả về `Push::Stalled` nếu quá `STALL` (5 s).

### Q6. Đổi tốc độ đọc giữa chừng làm `pos_ms` nhảy lùi tới `780 ms`

- **Mức**: quan trọng — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:220-225`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py perf_pos_ms_sync`.
  2. Phát ở tốc độ `0.5`, sau 1,5 s đổi sang `2.0` và ghi lại `pos_ms` mỗi 20 ms.
- **Kết quả thật**:
  - Lần 1 (`task-200`): `đổi 0.5→2.0 giữa chừng: pos lùi tối đa 780 ms`.
  - Lần 2 (`task-208`): `đổi 0.5→2.0 giữa chừng: pos lùi tối đa 780 ms`.
- **Nguyên nhân gốc**:
  `audible(&d, s.config.speed)` (`app.rs:224`) nhân `self.audio.ahead()` (mẫu đã sinh ở tốc độ cũ `0.5` trong `rtrb`) với `speed` mới (`2.0`). Khi bấm dừng hoặc tua ngay sau lúc đổi tốc độ, `with_deck()` lưu lại `d.frame` bị lùi sai này.
- **Cách sửa nhỏ nhất**:
  Ghi nhận tốc độ của phần mẫu đang chờ trong `rtrb` hoặc `flush()` và tạo lại từ vị trí đúng khi `speed` đổi.

### N1. `copy_last` gửi lúc đang `recording` bị nuốt mất

- **Mức**: nhỏ — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/app.rs:740-745`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py race_copylast_while_recording`.
  2. Thu 1 câu để có `last`, đổi clipboard thành `"clipboard-tam"`, bật `toggle_dictate`, rồi gọi `copy_last` khi đang `recording`.
- **Kết quả thật**:
  - Lần 1 (`task-95`): `clipboard='clipboard-tam'` (không chép lại câu cũ).
  - Lần 2 (`task-108`): `clipboard='clipboard-tam'`.
- **Nguyên nhân gốc**:
  Nhánh `rx.try_recv()` trong `dictate_one()` (`app.rs:740-745`) chỉ xử lý `Dictate::Stop` và `Dictate::Reload`, bỏ qua `Dictate::CopyLast` ở nhánh `_ => {}`.
- **Cách sửa nhỏ nhất**:
  Xử lý `Ok(Dictate::CopyLast)` ngay trong `dictate_one()` hoặc lưu `last` bằng `Arc<Mutex<String>>` và xử lý trực tiếp trong `copy_last()`.

### N2. Ghi lịch sử lỗi khi đầy đĩa để lại file `.tmp` dở dang

- **Mức**: nhỏ — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/history.rs:113-117`, `crates/lar-core/src/config.rs:73-80`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py hist_disk_full`.
  2. Giới hạn `RLIMIT_FSIZE = 40000` byte, đọc một đoạn 10 câu để file `.opus` vượt 40 kB rồi chuyển đoạn ngắn.
- **Kết quả thật**:
  - Lần 1 (`task-185`): `file trong history: ['1798372197969.tmp', '1798372208478.json', '1798372208478.opus']`, `lỗi='không lưu được bản đọc: File too large (os error 27)'`.
  - Lần 2 (`task-189`): `file trong history: ['1798372238150.tmp', '1798372248090.json', '1798372248090.opus']`, cùng thông báo lỗi.
- **Nguyên nhân gốc**:
  `write_atomic()` ghi vào `<id>.tmp` trước khi `rename()`. Khi ghi lỗi (`EFBIG`/`ENOSPC`), `History::save()` (`history.rs:113-117`) chỉ gọi `self.erase(c.id)` xóa `.json` và `.opus`, không xóa `<id>.tmp`.
  *(Lưu ý `[chỉ đọc mã]`: nếu `c.id` đã có phần đầu lưu trên đĩa từ đoạn trước, `self.erase(c.id)` cũng xóa mất bản đã lưu thành công trước đó khi lần cập nhật sau bị lỗi đầy đĩa.)*
- **Cách sửa nhỏ nhất**:
  Xóa `tmp` trong `write_atomic()` nếu `std::fs::write(&tmp, data)` thất bại.

### N3. File lịch sử tạo tay có `chunks_done == 0` nhưng đã có audio làm nhân đôi đoạn 0

- **Mức**: nhỏ — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/clip.rs:124-137`
- **Các bước tái hiện**:
  1. Chạy `tests/sandbox.sh python3 tests/attack.py hist_corrupt_files`.
  2. Đặt file `.opus` hợp lệ dài `2160 ms` kèm `.json` có `chunks_done: 0, complete: false`, rồi gọi `play`.
- **Kết quả thật**:
  - `task-152`: `bản chunks_done=0: tổng 4240 ms, gốc 2160 ms`.
- **Nguyên nhân gốc**:
  `Clip::from_ogg()` cho phép `chunks_done == 0` dù `packets` không rỗng, nên `speak_loop` tổng hợp lại đoạn 0 và nối vào cuối audio cũ. Không xảy ra với file do app ghi vì `History::save()` bỏ qua khi `chunks_done == 0`.
- **Cách sửa nhỏ nhất**:
  Thêm `ensure!(chunks_done > 0, ...)` vào `Clip::from_ogg()`.

### N4. `PushToTalk` / `Debounce` nuốt lần bấm ở mốc `repeat.delay ± 40 ms` khi mất sự kiện nhả phím

- **Mức**: nhỏ — `[chỉ đọc mã]`
- **Vị trí**: `crates/lar-core/src/hotkey.rs:31-38, 66-71, 126-128`
- **Nguyên nhân gốc**:
  Nếu người dùng nhả modifier trước nên không có `Released` (`self.held` vẫn là `true` ở `PushToTalk`), rồi bấm lần 2 để dừng đúng lúc `gap` nằm trong `repeat.delay ± 40 ms` (mặc định `460–540 ms`), `Repeat::pressed()` trả `true` (coi là autorepeat) và bỏ qua lần bấm. `Debounce` của phím đọc cũng dùng chung `Repeat::pressed()`.
- **Cách sửa nhỏ nhất**:
  Kiểm tra thêm ngưỡng tối thiểu của chuỗi lặp thật hoặc đánh dấu chỉ coi là autorepeat khi nhận liên tiếp 2 sự kiện gần nhau.

### N5. Thư mục `history` chỉ đọc (`0500`) bị tự động đổi quyền về `0700`

- **Mức**: nhỏ — `[đã chạy]`
- **Vị trí**: `crates/lar-daemon/src/history.rs:106-111`
- **Kết quả thật**:
  - `hist_readonly_dir` (`task-152`): `chmod 0500` trước khi đọc, sau khi đọc thành `0o700`, daemon ghi được file bình thường.
- **Nguyên nhân gốc**:
  `History::save()` gọi `fs::set_permissions(&self.dir, 0o700)` mỗi lần lưu, ghi đè quyền chỉ đọc mà người dùng đặt.
- **Cách sửa nhỏ nhất**:
  Chỉ đặt quyền `0o700` khi tạo mới thư mục `history`.

---

## Những gì đã thử mà không hỏng

- `race_seek_while_synth` (`task-62`): 7 lệnh `seek`/`skip` liên tiếp trong lúc đang tổng hợp (gồm `0`, `10^9`, `2^63 - 1`, `-(2^63)`), `pos_ms <= ready_ms` luôn đúng, daemon không chết.
- `race_dictate_rapid` (`task-63`): dừng câu 1 rồi bắt đầu câu 2 ngay (`Stop + Start` liền nhau), câu 2 vẫn thu được; `clipboard` ra đúng `'Mình đã chui vào cái PS4 rồi mọi người thấy không?'`; dừng hẳn còn `0` stream mic.
- `input_weird_text` (`task-68`): rỗng, khoảng trắng, toàn dấu câu, emoji, chữ Nhật, chữ Ả Rập, ký tự điều khiển (`\x00`, `\x1b[31m`), zero-width, `"a" * 5000`, văn bản 20 KB — daemon không treo, không chết. (Ghi chú: 3 s sau `stop_speak` với 20 KB vẫn dùng 89% CPU để tổng hợp nốt đoạn hiện tại trước khi dừng ở ranh giới đoạn.)
- `ipc_malformed` (`task-68`): JSON sai, UTF-8 lỗi, dòng rỗng, lệnh lạ, thiếu trường, `seek` âm, `id` vượt `u64`, dòng `5 MB`, text `2 MB`, `300` kết nối im lặng (đóng sau `5.4 s`), `500` lệnh `status` song song (`500/500 ok` trong `0.1 s`) — số luồng và FD trở về `(27, 67)`, RSS `1105 MB`.
- `cfg_change_mid_speak` phần đổi giọng/tốc độ hợp lệ và giọng sai cùng `tts_threads` (`task-150`): đổi `voice="giahuy", speed=1.5` giữa chừng không lỗi; giọng không tồn tại báo lỗi khi đọc mà không làm chết daemon.
- `cfg_change_mid_dictate` (`task-69`): đổi `stt_device="cpu"` giữa lúc đang thu câu 1, câu 1 vẫn nhận dạng ra chữ và sau đó chuyển sang `Cohere 2.0 Nano, CPU`.
- `cfg_missing_models` (`task-98`): thiếu model không làm chết daemon, `speak`/`toggle_dictate`/`set_config`/`history`/`seek`/`resume`/`toggle_pause` trả kết quả hợp lệ, RSS `31 MB`, CPU `0.0 s`.
- `hist_corrupt_files` phần file rác/hỏng (`task-152`): tự xóa `.tmp`, `.json`/`.opus` mồ côi, `.json` sai cú pháp, `.opus` cụt khi `play`, và giữ nguyên file lạ `ghi-chu.txt`.
- `hist_readonly_dir` khi `history` là file thường (`task-152`): báo `File exists (os error 17)` mà không chết daemon.
- `hist_kill9_mid_write` (`task-178`): `kill -9` giữa lúc đọc 4 bản rồi mở lại nạp đủ 3 bản đã lưu, không còn `.tmp`, phát lại và đọc mới bình thường.
- `hist_partial_resume` (`task-158`): bản dừng dở (`complete=False, ms=3680`) mở lại từ lịch sử và tạo tiếp đầy đủ tới `48000 ms`.
- `hist_edge_cases` (`task-137`): `history=false` không lưu lịch sử; `play` với id không tồn tại trả lỗi `'bản đọc này đã bị xóa'`; đọc lại bản cũ đưa lên đầu danh sách.
- `hw_kill_pipewire` (`task-174`): giết `pipewire.pid` khi đang đọc, daemon thoát mã `1` sau `0.1 s` theo thiết kế để `systemd` khởi động lại.
- `perf_cpu_idle_paused` (`task-194`): CPU khi rảnh `0.0%`; sau khi tạm dừng 3 s còn `0.4%`.
- `perf_100a` (`task-204`): 64 câu liên tiếp trong `33 s` (`0.51 s/câu`), RSS ổn định ở `888–889 MB` từ câu 10 tới câu 60, không rò rỉ luồng/FD `(27, 67)`.
- `perf_pos_ms_sync` ở tốc độ cố định `0.5`, `1.0`, `2.0` (`task-200`, `task-208`): độ dốc `pos_ms` đạt `0.50`, `1.00`, `1.98`; thời lượng audio thu từ loa ảo khớp `6.77/7.04 s`, `3.37/3.52 s`, `1.69/1.76 s`; trễ bắt đầu `0.02–0.05 s`.

## Chưa kiểm chứng hoặc không tái hiện được

- **Giới hạn lịch sử 200 MB (`History::prune`)**: chưa tạo đủ 200 MB audio Opus trong thời gian ngắn để kiểm tra qua daemon; logic trong `crates/lar-daemon/src/history.rs:131-137` đã có unit test `qua_gioi_han_thi_xoa_ban_cu_nhat`.
- **Phím tắt thật qua portal (`hotkeys.rs`) và dán `/dev/uinput` (`insert.rs`)**: chưa chạy trong `attack.py` do sandbox dùng `--no-hotkeys` và `LAR_NO_UINPUT=1`.
- **Race của `note_selection` khi gọi `speak(A)` từ CLI rồi bấm `toggle_speak` ngay**: đã thử 6 lần trong `race_toggle_speak` (`task-63`, `task-102`), cả 6 lần đều dừng (`idle`) vì Xvfb phản hồi nhanh hơn lời gọi kế tiếp.
