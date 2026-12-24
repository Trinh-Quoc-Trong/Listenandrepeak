# Phản biện 02: code daemon, UI và packaging

Ngày 2026-12-25.

## Kết luận

Có 3 lỗi mức **chặn**, 7 lỗi mức **quan trọng**, 8 lỗi **nhỏ**.
Ba lỗi chặn nằm ở luồng nhập giọng nói: hotkey có modifier, và hàng lệnh lệch với `PushToTalk`.

Nhãn:
- **[chạy]**: tôi đã tái hiện trên máy này.
- **[mã]**: tôi suy ra từ code. Tôi chưa chạy.

## Cách kiểm chứng

- Tôi chạy `target/release/lar daemon --no-hotkeys` riêng, với socket, config, state tạm và `DISPLAY=:97`.
- Tôi dùng null source `lar-crit-mic`. Máy không có source thật nào.
- `bwrap` che `/dev/uinput`, nên daemon thử không gửi được phím.
- Tôi **không chạy** `tests/e2e.sh`. Lý do nằm ở mục Q6.
- Một daemon thử của tôi còn sống sau lượt đầu (`bwrap --die-with-parent` không giết nó). Tôi đã dừng nó theo PID. Kết quả mục Q2 lấy từ lượt chạy sạch sau đó.

## Lỗi chặn của phản biện 01

| Mục | Trạng thái |
|---|---|
| C1 không có mic | Đã xử lý. Còn thiếu `node.dont-fallback` (N1). |
| C2 app id | Đã xử lý. Còn thiếu theo dõi `Closed` (Q7). |
| C3a nhả modifier trước | **Chưa xử lý** (CH1). |
| C3b phím trùng | Đã đổi sang R và D. |
| C4 dán trong terminal | Đã xử lý trong code. Tôi chưa thử trên app thật. |

## Chặn

### CH1. Hotkey vẫn có modifier: mic không dừng khi bạn nhả Super hoặc Alt trước

`crates/lar-daemon/src/hotkeys.rs:66`, `crates/lar-daemon/src/app.rs:323` **[mã]** (hành vi mutter: phản biện 01, mục C3a)

Tình huống:
1. Bạn giữ Super+Alt+D và nói.
2. Bạn nhả Alt trước D. Portal không phát `Deactivated`.
3. Daemon thu tiếp tới 60 s.
4. Daemon nhận dạng cả tiếng trong phòng, rồi dán vào cửa sổ đang focus.

Sửa nhỏ nhất: đặt `preferred_trigger` của `DICTATE` là một phím không có modifier (ví dụ `Pause`). Thêm dừng theo im lặng (VAD) cho trường hợp người dùng đổi lại phím có modifier.

### CH2. Stop rồi Start trong 120 ms: Start bị nuốt, `PushToTalk` lệch

`crates/lar-daemon/src/app.rs:362-365` **[chạy]**

Vòng thu đọc `Dictate::Start` rồi bỏ nó. `PushToTalk` vẫn ghi `recording = true`.

Kết quả chạy:
```
lar dictate; lar dictate  (liền nhau, khi đang thu) -> idle   (mong đợi recording)
lar dictate                                          -> idle   (lần bấm vô tác dụng)
lar dictate                                          -> recording
```
Người dùng nói câu thứ hai nhưng app không thu. Vòng thu cũng bỏ `Dictate::Reload` theo cách này.

Sửa nhỏ nhất: khi vòng thu nhận `Start` sau `Stop`, giữ lại lệnh đó và chạy lượt thu mới sau lượt hiện tại. Giữ `Reload` theo cùng cách.

### CH3. Bấm lúc model đang nạp hoặc đang nhận dạng: lệnh xếp hàng, mic mở muộn

`crates/lar-daemon/src/app.rs:295-343` **[chạy]** phần nạp model; **[mã]** phần đang nhận dạng

- Bấm bật lúc đang nạp: trạng thái vẫn `idle`. Sau khi nạp xong, daemon **tự mở mic** (`sau khi nạp: recording`). Người dùng không biết mic đang mở.
- Giữ phím, nói, nhả trong lúc nạp: `Start` và `Stop` xếp hàng. Vòng thu thấy `Stop` đã cũ, thoát ngay, không báo gì. Câu nói mất.
- Bấm trong lúc `Transcribing`: cùng cơ chế. Phần đầu câu (hoặc cả câu) mất.

Lần nạp đầu mất khoảng 15 s (theo comment ở `stt.rs:54`).

Sửa nhỏ nhất: trong `dictate_pressed`/`toggle_dictate`, nếu `stt_ready == false` hoặc state là `Transcribing`, báo "chưa sẵn sàng", gọi `ptt.reset()`, không gửi `Start`.

## Quan trọng

### Q1. Dán khi còn giữ Super/Alt làm mất câu vừa nói

`app.rs:407-409`, `insert.rs:57-70` **[mã]**

`MODIFIER_GUARD` chỉ chờ 200 ms theo đồng hồ. Nó không kiểm tra phím đã nhả chưa.

Tình huống:
1. Ở chế độ bật/tắt, `Stop` phát ngay khi bạn **bấm** Super+Alt+D lần hai.
2. Bạn giữ tổ hợp lâu hơn thời gian nhận dạng.
3. App nhận Super+Alt+Shift+Insert, nên không dán.
4. `insert` vẫn trả `Pasted`, chờ 600 ms, rồi khôi phục clipboard cũ.

Câu vừa nói mất hẳn. Kết quả giống vậy khi focus ở chỗ không nhận Shift+Insert.

Sửa nhỏ nhất: dùng phím không modifier (CH1). Nếu giữ modifier, đợi `Deactivated` trước khi dán; nếu không có, giữ text trong clipboard và báo người dùng.

### Q2. Một lần thu im lặng khóa mic duy nhất 10 phút

`app.rs:387-393`, `crates/lar-core/src/mic.rs:65,86-91`, `crates/lar-daemon/src/mics.rs:16` **[chạy]**

Tình huống: mic bị mute (GNOME hoặc nút cứng). Bạn giữ phím hơn 2 s. Bạn bỏ mute rồi bấm lại.

```
sau lần thu im: ... 'mic "lar-crit-mic" không có tín hiệu; lần sau app sẽ thử mic khác'
lần kế tiếp:    ... 'không có mic nào đang kết nối'
```
Thông báo thứ hai sai. Mic vẫn cắm.

Sửa nhỏ nhất: trong `mic::choose`, nếu mọi mic đều `silent`, chọn trong các mic đó thay vì trả `None`.

### Q3. Rút mic khi đang thu: trạng thái kẹt `recording`, không báo gì

`audio.rs:309-356`, `app.rs:361-385` **[chạy]**

```
1 s sau khi rút: recording, mics = []
6 s sau khi rút: recording, mics = []
```
Stream không có state listener, và `tx` vẫn sống. Vòng thu chỉ thoát khi bạn bấm lại hoặc sau 60 s. Ở chế độ bật/tắt, người dùng nói vào khoảng không.

Sửa nhỏ nhất: thêm `state_changed` cho capture stream. Khi state là `Error` hoặc `Unconnected`, đóng kênh `tx`. Sau đó sửa luôn N2.

### Q4. `speak` lọt vào khi `Start` còn trong hàng: mic thu tiếng TTS

`app.rs:181-189,329-338,345` **[chạy]** phần chuyển state; **[mã]** phần thu tiếng loa

`speak` chỉ chặn khi state đã là `Recording` hoặc `Transcribing`. State chỉ đổi khi luồng `dictate` xử lý `Start`.

Kết quả chạy: `lar dictate` (lúc đang nạp), rồi `lar speak` -> `speaking` -> sau đó `recording`, không có lệnh dừng TTS.

Hậu quả: mic thu giọng TTS. Luồng `speak` không đặt `Idle` được nữa. `dictate` đặt `Idle` trong khi TTS có thể còn phát; lần bấm speak tiếp theo đọc lại thay vì dừng.

Sửa nhỏ nhất: sửa CH3. Thêm `stop_speak()` ngay trước `s.state = State::Recording` trong `dictate_one`.

### Q5. Khôi phục clipboard làm mất định dạng không phải text

`insert.rs:46-48,64-68` **[mã]**

- Copy file trong Files, hoặc copy text có định dạng từ trình duyệt.
- Nói một câu.
- `old_text` có giá trị, nên app chỉ ghi lại bản plain text. Paste file hoặc định dạng không còn.
- Nếu clipboard chỉ có định dạng khác (không text, không ảnh), app để câu vừa nói trong clipboard.

Sửa nhỏ nhất: đọc danh sách `TARGETS` trước. Nếu có `x-special/gnome-copied-files`, `text/uri-list` hoặc `text/html`, lưu và ghi lại đúng MIME đó. Nếu chưa làm, ghi rõ giới hạn trong UI.

### Q6. `tests/e2e.sh` gửi Shift+Insert thật vào phiên đang dùng

`tests/e2e.sh:17`, `insert.rs:58-61` **[mã]**; **[chạy]** `test -w /dev/uinput` = ghi được

`DISPLAY=:97` chỉ cô lập clipboard. uinput là thiết bị của cả máy. Gói `.deb` đã cấp quyền uinput cho user.

Hậu quả: mỗi lượt `dictate` trong e2e dán clipboard hoặc PRIMARY **thật** vào cửa sổ đang focus. Trong terminal, text có newline sẽ chạy như lệnh.

Sửa nhỏ nhất: thêm biến môi trường hoặc cờ `--no-uinput` cho daemon, và dùng nó trong `e2e.sh` và `ui-shots.sh`.

### Q7. Session hotkey bị đóng thì hotkey chết im lặng

`hotkeys.rs:57-91` **[mã]**

Code chỉ theo dõi `NameOwnerChanged` của `org.freedesktop.portal.Desktop`. Code không theo dõi `Session::Closed`. Khi backend `xdg-desktop-portal-gnome` khởi động lại hoặc đóng session, frontend không đổi owner. UI vẫn hiện phím, nhưng phím không chạy.

Sửa nhỏ nhất: thêm nhánh `session.receive_closed()` vào `select!`, trả `End::PortalGone`.

## Nhỏ

| # | Vị trí | Tình huống | Sửa nhỏ nhất | Nhãn |
|---|---|---|---|---|
| N1 | `audio.rs:322` | Mic biến mất giữa `choose` và link: WirePlumber nối stream sang default source (`find-defined-target.lua` chỉ chặn khi có `node.dont-fallback`). | Thêm `"node.dont-fallback" => "true"`. | [mã] |
| N2 | `app.rs:383,386-394` | `open_capture` lỗi: kênh đóng, vòng thu thoát im lặng, `ptt` không reset. Lần bấm sau vô tác dụng. | Ở nhánh `Disconnected`, trả lỗi; đường lỗi đã gọi `reset`. | [mã] |
| N3 | `audio.rs:266-273,119-141` | Máy quá tải, model không đẩy mẫu hơn 3 s: timer tắt stream phát. Không ai bật lại. Ring đầy thì `speak` kẹt, không có tiếng. | Trong `push`, gửi `Cmd::Play(true)` khi stream đã rảnh, hoặc không tắt khi đang có job đọc. | [mã] |
| N4 | `models.rs:144-149` | Mạng treo giữa lúc tải (đổi Wi-Fi, suspend): `body.read` không có timeout. Thanh tải đứng, nút tải ẩn tới khi restart daemon. | Đặt `timeout_per_read(Some(60 s))`. | [mã] |
| N5 | `packaging/linux/postinst`, `prerm` | Upgrade: daemon cũ chạy tiếp với UI mới tới khi logout. Remove: daemon và hotkey vẫn chạy. | Ghi thông báo yêu cầu logout, hoặc dùng `deb-systemd-invoke --user restart/stop`. | [mã] |
| N6 | `mic.rs:86`, `app.rs:391` | Mic ghim bị câm vẫn được chọn, nhưng thông báo nói "sẽ thử mic khác". | Đổi thông báo khi mic đang ghim. | [mã] |
| N7 | `config.rs:45-51` | `config.toml` sửa tay bị lỗi một trường: app dùng toàn bộ default. Lần đổi cài đặt kế tiếp ghi đè file. | Trước khi ghi đè file parse lỗi, đổi tên nó thành `config.toml.bad`. | [mã] |
| N8 | `crates/lar-ui/src/main.rs:157-160` | Bấm Ghim rồi đổi ngay một switch (trước lượt poll): switch gửi `pinned_mic` cũ, mất ghim. | Trong `on_pin`, cập nhật `shown.status.config` và `edited`. | [mã] |

## Chưa kiểm chứng

- Dán trong app thật, hotkey thật, hộp thoại portal, từ chối quyền.
- Độ trễ mic Bluetooth. Code chờ mẫu khác 0 rồi mới phát tiếng báo (`app.rs:373`); đây là cách xử lý đúng.
- Cài, upgrade, remove gói `.deb`.
- Ghi chú: trong `models.rs`, SHA-256 được kiểm trước khi `rename`. Tôi không thấy lỗi toàn vẹn khi tải bình thường.

## Kết quả xử lý (cùng ngày)

- Đã sửa và chạy lại bằng `tests/e2e.sh faults`: CH2, Q2, Q3, Q4, Q6, N1.
- Đã sửa, có unit test, chưa thử với bàn phím thật: CH1. App xem việc autorepeat ngừng là đã nhả phím, nên không phải đổi hotkey.
- Đã sửa trong code, chưa có phép thử riêng: CH3, Q5, Q7, N2, N3, N4, N5, N6, N7 (N7 có unit test), N8.
- Mới giảm nhẹ: Q1. App chưa biết modifier còn được giữ hay không. Câu vừa nói có thể chép lại bằng `lar last` hoặc nút trong trang Nhập giọng nói.
- Phát hiện thêm: service có thể chạy cả ở màn hình đăng nhập của GDM. Unit đã có điều kiện chặn.
