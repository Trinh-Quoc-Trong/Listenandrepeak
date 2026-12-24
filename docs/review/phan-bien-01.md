# Phản biện 01: KE_HOACH.md phiên bản 0.1

Ngày 2026-12-25.

## Kết luận

Kiến trúc chung dùng được. Kế hoạch có 4 lỗi mức **chặn**. Sửa 4 lỗi này trước khi viết code.

| # | Mức | Phát hiện |
|---|---|---|
| C1 | chặn | Máy không có mic nào. Thiết bị Bluetooth là soundbar, không phải tai nghe. |
| C2 | chặn | `systemd --user` service thường không đăng ký được GlobalShortcuts. |
| C3 | chặn | Phím giữ-để-nói có modifier làm mất sự kiện nhả phím. Super+Alt+S đã bị dùng. |
| C4 | chặn | Trong terminal, Shift+Insert dán PRIMARY, không dán clipboard. |
| Q1–Q10 | quan trọng | Xem mục 2. |
| N1–N7 | nhỏ | Xem mục 3. |

Nhãn: **[KC-chạy]** đã chạy trên máy này. **[KC-mã]** đã đọc mã nguồn đúng version, chưa chạy. **[SL]** suy luận. **[GĐ]** giả định.

Version mã nguồn đã đọc (tag upstream, gói Ubuntu có thể có patch): mutter 50.1, gnome-shell 50.1, xdg-desktop-portal 1.21.1, xdg-desktop-portal-gnome 50.0, gnome-control-center 50.0, WirePlumber 0.5.13, VTE 0.84.0, ashpd 0.14.3.

## 1. Lỗi chặn

### C1. Máy không có mic

- **[KC-chạy]** `bluetoothctl info` cho thiết bị Bluetooth đang nối chỉ có UUID Audio Sink, AVRCP, Serial Port. Không có HFP/HSP.
- **[KC-chạy]** Tên thiết bị là "[AV] Samsung Soundbar C4-Series". Profile chỉ có `off` và các `a2dp-sink`.
- **[KC-chạy]** `wpctl status` không có Source nào.
- **[KC-chạy]** `default.audio.source` đang trỏ vào `bluez_output…`, là một sink. App thu từ "default source" sẽ thu tiếng loa, không thu giọng nói.
- Kế hoạch mục 2 ghi "tai nghe Bluetooth đang ở A2DP, chọn mic của tai nghe". Câu này sai.

Cách sửa:
1. Người dùng cắm mic USB, mic jack, hoặc tai nghe Bluetooth có mic trước giai đoạn STT.
2. App chỉ chọn node có `media.class=Audio/Source`. App không dùng monitor và không dùng default source một cách mù.
3. Nếu không có mic, app báo lỗi rõ ràng.

### C2. GlobalShortcuts cần app id

- **[KC-chạy]** `CreateSession` từ unit `lar-probe-plain.service` trả lỗi `An app id is required`.
- **[KC-chạy]** Unit `app-lar.probe.nodesktop.service` (không có file `.desktop`) trả cùng lỗi.
- **[KC-chạy]** Unit `app-org.gnome.TextEditor.service` (có file `.desktop`) thành công.
- **[KC-chạy]** `Registry.Register` với app id không có file `.desktop` trả `App info not found`.
- **[KC-mã]** `xdp-app-info-host.c` lấy app id từ tên unit `app-…`. `global-shortcuts.c` từ chối app id rỗng.
- **[KC-mã]** `cc-global-shortcuts-provider.c` còn yêu cầu `g_application_id_is_valid`. App id phải có dấu chấm.

Trả lời câu hỏi: app không sandbox **cần** app id **và cần** file `.desktop`.

Cách sửa:
1. Chọn app id dạng reverse-DNS, ví dụ `io.github.listenandrepeak.Daemon`.
2. Cài `~/.local/share/applications/<app-id>.desktop` (`.deb`: `/usr/share/applications`).
3. Đặt tên unit là `app-<app-id>.service`.
4. Gọi `ashpd::register_host_app` làm lời gọi portal đầu tiên.

Unit đề xuất (**[SL]**, chưa cài thử):

```ini
# ~/.config/systemd/user/app-io.github.listenandrepeak.Daemon.service
[Unit]
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/lar-daemon
Restart=on-failure
RestartSec=2

[Install]
WantedBy=graphical-session.target
```

- **[KC-chạy]** `graphical-session.target` đang active. Môi trường `systemd --user` đã có `DISPLAY`, `WAYLAND_DISPLAY`, `XAUTHORITY`.
- Bật bằng `systemctl --user enable --now app-io.github.listenandrepeak.Daemon.service`.
- **[SL]** Portal restart làm mất session. Daemon phải theo dõi tín hiệu `Closed` và `NameOwnerChanged`, rồi đăng ký lại.

### C3. Phím giữ-để-nói

**C3a. Nhả modifier trước thì không có `Deactivated`.**

- Portal có báo nhả phím. **[KC-mã]** `xdg-desktop-portal-gnome` gắn cờ `TRIGGER_RELEASE`.
- **[KC-mã]** `mutter/src/core/keybindings.c`, hàm `process_event`: khi nhả phím, mutter tìm binding theo keycode **và modifier hiện tại**. Nếu bạn nhả Super hoặc Alt trước phím chính, mutter không tìm thấy binding. `Deactivated` không được phát.
- Hậu quả: app tiếp tục thu âm.

**C3b. Super+Alt+S đã bị dùng.**

- **[KC-chạy]** `gsettings get org.gnome.settings-daemon.plugins.media-keys screenreader` trả `['<Alt><Super>s']`.
- **[KC-mã]** Khi phím bị trùng, `GrabAccelerators` trả id 0. Portal không kiểm tra và vẫn báo thành công. Phím im lặng.

Cách sửa:
1. Dùng một phím **không có modifier** cho STT. Ứng viên: Pause, ScrollLock. F9 trùng phím breakpoint của VS Code. Chưa thử phím nào qua hộp thoại GNOME (spike b).
2. Đổi phím TTS, ví dụ Ctrl+Alt+R. Chưa kiểm tra trùng với mọi app.
3. Đặt giới hạn thu 60 s để thoát khi mất `Deactivated`.
4. Đổi trait: app đọc `trigger_description` trả về và hiện cho người dùng, vì người dùng đổi được phím.

### C4. Không có tổ hợp dán chung

- **[KC-mã]** VTE `vte.cc`: Shift+Insert gọi paste **PRIMARY**. Ctrl+Shift+Insert gọi paste clipboard. Máy này dùng Ptyxis và GNOME Terminal. Chưa kiểm tra Ptyxis có ghi đè phím này không.
- Hậu quả: app ghi clipboard rồi gửi Shift+Insert trong terminal. Terminal dán đoạn **bôi đen cũ**. Đoạn đó có thể là một lệnh shell có newline.
- **[KC-chạy]** Ptyxis: `paste-clipboard` = `<ctrl><shift>v`. Ctrl+V không dán trong terminal.
- **[SL]** Ctrl+Shift+V trong VS Code editor chạy lệnh khác (Markdown preview), nên không dùng chung được.

| Tổ hợp | Terminal VTE | App GTK, trình duyệt |
|---|---|---|
| Ctrl+V | không dán | dán clipboard |
| Ctrl+Shift+V | dán clipboard | tùy app |
| Shift+Insert | dán PRIMARY | dán clipboard (**[SL]**, spike c) |

Cách sửa (**[SL]**, spike c phải xác nhận):
1. Ghi text vào **cả CLIPBOARD và PRIMARY**, rồi gửi Shift+Insert.
2. Khôi phục PRIMARY sau khi dán. Nếu không, TTS đọc lại text vừa nói.

## 2. Phát hiện quan trọng

### Q1. Giữ phím sinh nhiều `Activated`

- **[KC-mã]** Portal không gắn cờ `IGNORE_AUTOREPEAT`. mutter chạy handler mỗi lần autorepeat.
- Cách sửa: chỉ nhận `Activated` đầu tiên cho đến khi có `Deactivated`. Với TTS (bấm để bật/tắt), thêm debounce. Nếu không, giữ phím làm TTS bật tắt liên tục.

### Q2. Modifier còn giữ khi app dán

- **[SL]** Nếu bạn còn giữ Super/Alt, phím mô phỏng thành Super+Alt+Shift+Insert.
- Cách sửa: dùng phím STT không có modifier (C3).

### Q3. RemoteDesktop: chỉ báo chia sẻ luôn hiện

- **[KC-mã]** `meta-remote-desktop-session.c` tạo remote access handle khi session start. `remoteAccess.js` hiện `ScreenSharingIndicator` cho đến khi session đóng, tối thiểu 5 s.
- App giữ session cả ngày thì biểu tượng chia sẻ hiện cả ngày. Bấm vào biểu tượng sẽ đóng session.
- **[KC-mã]** Hộp thoại lần đầu: bật "Allow Remote Interaction" (mặc định tắt) và tick "Remember This Selection" (mặc định không tick).
- **[KC-mã]** `restore_token` chỉ dùng một lần. App phải lưu token mới sau mỗi `Start`.

| Cách dán | Chỉ báo | Quyền | Nhược điểm |
|---|---|---|---|
| Giữ session portal | luôn hiện | hộp thoại 1 lần | gây khó chịu |
| Mở session mỗi lần dán | hiện ≥ 5 s | hộp thoại 1 lần | thêm độ trễ, chưa đo |
| `/dev/uinput` | không | udev rule, cần sudo 1 lần | mọi process được cấp quyền đều giả được bàn phím |

- **[KC-chạy]** `/dev/uinput` hiện chỉ root ghi được.
- Cách sửa: hỏi người dùng chọn sau spike c. Tôi đề xuất `uinput` làm lựa chọn đầu trên Ubuntu nếu chỉ báo gây khó chịu.
- **[KC-mã]** mutter 50.1 không có capability `ei_text`. Không gửi được UTF-8 trực tiếp qua libei.

### Q4. PRIMARY giữ text cũ

- **[SL]** PRIMARY giữ đoạn bôi đen cuối sau khi bạn bỏ bôi đen. Quy tắc 4 ("không đọc text cũ") không làm được chỉ bằng PRIMARY.
- Cách sửa: đổi quy tắc 4 thành "đọc đoạn bôi đen gần nhất". Nếu cần chặt hơn, theo dõi XFixes và bỏ text quá cũ. `spike-primary 1 --watch 60` kiểm tra hành vi của từng app.
- Dự phòng "gửi Ctrl+C" nguy hiểm: trong terminal, Ctrl+C gửi SIGINT và dừng chương trình đang chạy. Bỏ dự phòng này.

### Q5. Dự phòng "phím tắt GNOME gọi CLI" không giữ-để-nói được

- **[SL]** Custom keybinding của GNOME chỉ chạy lệnh khi bấm. Nó không báo nhả phím.
- Cách sửa: dự phòng cho STT là bấm-bật/bấm-tắt, hoặc đọc evdev (cần quyền `input`).

### Q6. Clipboard history ghi lại text đã nói

- **[KC-chạy]** Extension `clipboard-indicator@tudmotu.com` đang bật.
- **[SL]** Extension lưu mọi lần ghi clipboard. Điều này trái quy tắc 7 về riêng tư. Tôi không thấy bộ lọc theo MIME hint trong `extension.js`.
- **[SL]** Khôi phục clipboard phải giữ mọi MIME type (ảnh, HTML, file). Không có tín hiệu "đã dán xong", nên khôi phục sớm làm dán sai.
- Cách sửa: khôi phục sau khi có `SelectionRequest` cộng một khoảng chờ. Ghi rõ giới hạn về clipboard history trong cài đặt.

### Q7. Bluetooth A2DP sang HFP

- **[KC-mã]** `autoswitch-bluetooth-profile.lua` (bản cài giống upstream ở các hằng số): chờ **500 ms** rồi mới đổi profile. Sau khi ngừng thu, chờ **2000 ms** rồi đổi lại A2DP.
- **[KC-mã]** Việc đổi tự chạy khi một capture stream nối vào loopback source `bluez5.loopback=true`.
- **[SL]** Mỗi lần giữ phím mất hơn 500 ms đầu câu, cộng thời gian mở SCO. TTS bấm trong 2 s sau khi nói sẽ phát bằng chất lượng HFP.
- **Chưa đo** thời gian đổi: máy không có tai nghe có mic.
- Cách sửa:
  1. App không tự đổi profile. App chỉ mở stream vào loopback source.
  2. App phát tiếng báo "bắt đầu nói" khi nhận mẫu khác 0 đầu tiên, không phải khi bấm phím.
  3. Thêm chỉ số: bấm phím đến mẫu thu đầu tiên, p95 < 100 ms cho mic dây.
  4. Công thức chọn mic cho Bluetooth điểm chất lượng thấp (mục 4).

### Q8. `cpal` không đủ cho việc chọn mic

- **[SL]** Backend mặc định ALSA của `cpal` không thấy node PipeWire và sự kiện cắm/rút. `cpal` 0.18.2 có feature `pipewire`; chưa kiểm tra nó chọn được node theo tên.
- Cách sửa: dùng crate `pipewire` 0.10.1 cho cả thu, phát và theo dõi thiết bị. **[KC-chạy]** Spike d liệt kê và nhận sự kiện được.

### Q9. Thiếu yêu cầu mới

Kế hoạch chưa có: trần 4 GB VRAM cho cả app; chọn mic tự động; unit autostart cụ thể; ưu tiên license tự do (mục 7.4 đang ghi "dùng cá nhân trước").

Cách sửa: thêm vào bảng tiêu chí "VRAM của process ≤ 4 GB" và đo bằng `nvidia-smi` khi cả STT và TTS đã nạp.

### Q10. Thiếu CUDA toolkit để build

- **[KC-chạy]** Không có `nvcc` và không có gói `nvidia-cuda-toolkit`.
- **[SL]** `whisper-rs` feature `cuda` cần CUDA toolkit khi build. `ort` CUDA cần thư viện CUDA và cuDNN khi chạy. `.deb` sẽ lớn.
- Cách sửa: thêm vào giai đoạn 0. Ưu tiên một runtime GPU cho cả hai model.

## 3. Phát hiện nhỏ

- **N1 [KC-chạy]** Terminal của VS Code (snap) làm test sai. `CreateSession` thành công vì portal thấy app là snap. `ashpd` thấy cgroup `snap.` và **bỏ qua** `Register`. Luôn test bằng `systemd-run --user`.
- **N2** `ashpd` 0.14.3: feature `remote_desktop` không biên dịch nếu thiếu `screencast`. **[KC-chạy]**
- **N3** Portal chỉ phát phím ở action mode NORMAL. Phím không chạy trong Activities overview và màn hình khóa. **[KC-mã]**
- **N4** GlobalShortcuts chỉ hỏi ở lần đầu cho mỗi shortcut id. App vẫn phải gọi `BindShortcuts` mỗi session. **[KC-mã]**
- **N5** Tray trên GNOME cần extension AppIndicator. Máy này đã bật. **[KC-chạy]** Máy khác có thể không có.
- **N6** Phần quá phức tạp: 6 crate, 3 binary, 4 trait và IPC trước khi có tính năng nào. Đề xuất bắt đầu với 1 library và 2 binary (daemon, UI). Chỉ tạo trait khi có 2 implementation. **[GĐ]**
- **N7** IPC: `zbus` đã có sẵn do `ashpd`. D-Bus cho luôn single-instance trên Linux. Unix socket vẫn đúng nếu ưu tiên đa hệ điều hành. **[GĐ]**

## 4. Chọn mic

### Nguồn

| Hệ | Quy tắc | Nguồn |
|---|---|---|
| WirePlumber | Lựa chọn của người dùng được cộng 30000; danh sách các lựa chọn cũ được cộng 20001 trừ thứ hạng; còn lại theo `priority.session` | **[KC-mã]** `src/scripts/default-nodes/*.lua` |
| Android | Nếu không đủ thiết bị ưu tiên, chọn "the last connected removable device" | [AOSP: Combined audio device routing](https://source.android.com/docs/core/audio/combined-audio-routing) |
| Apple | "last in wins" | [Audio Session Programming Guide](https://developer.apple.com/library/archive/documentation/Audio/Conceptual/AudioSessionProgrammingGuide/AudioSessionBasics/AudioSessionBasics.html) |

### Công thức

Bước 1, loại: không phải `Audio/Source`; là monitor; route báo `not available`; lần thu gần nhất toàn mẫu 0.

Bước 2: nếu người dùng đã ghim một mic và mic đó còn dùng được, chọn mic đó.

Bước 3: `score = 40·U + 50·R + 10·T`

- `U`: tổng `0,5^(tuổi_ngày / 7)` của mọi phiên đã dùng, chia cho giá trị lớn nhất.
- `R`: thiết bị rời kết nối mới nhất = 1, kế tiếp = 0,5, rồi 0,25. Thiết bị gắn sẵn = 0.
- `T`: USB hoặc jack 1,0; gắn sẵn 0,6; không rõ 0,4; Bluetooth 0,3.

Bước 4: chỉ đổi mic nếu mic mới hơn mic đang dùng trên 5 điểm.

Quy tắc kèm theo:
- Chỉ tính một phiên vào `U` khi phiên đó có tiếng nói.
- Chỉ chạy công thức khi daemon khởi động hoặc khi thiết bị cắm/rút. Không đổi mic giữa lúc đang thu.
- Lưu `connected_at` và lịch sử dùng ra đĩa.
- Trọng số là **[GĐ]**, chưa kiểm chứng với người dùng.

Hạn chế: mic mới không thắng được mic USB dùng hằng ngày. Người dùng phải chọn tay lần đầu. App nên hiện thông báo khi có mic mới.

### Test case

**[KC-chạy]** `cargo test` trong `spikes/mic-score`: 12 passed, 0 failed.

| Test | Tình huống | Chọn |
|---|---|---|
| t01 | Không có mic | không chọn |
| t02 | Chỉ có mic gắn sẵn | gắn sẵn |
| t03 | Lần đầu cắm USB (60 so với 6 điểm) | USB |
| t04 | Quen mic gắn sẵn, nối Bluetooth (53 so với 46) | Bluetooth |
| t05 | Quen USB, nối Bluetooth (75 so với 53) | USB |
| t06 | Rút mic đang dùng | mic còn lại |
| t07 | Người dùng ghim mic gắn sẵn | mic ghim |
| t08 | Mic ghim bị rút | theo điểm |
| t09 | USB chỉ trả mẫu 0 | gắn sẵn |
| t10 | Thói quen USB đã 60 ngày tuổi | Bluetooth mới |
| t11 | Chênh lệch dưới ngưỡng | giữ mic hiện tại |
| t12 | Soundbar Bluetooth không có mic | không chọn |

## 5. Trạng thái spike

Mã nguồn ở `spikes/`. Build bằng `cargo build -j4 --release`. Không dùng GPU.

| Spike | Build | Chạy | Kết quả |
|---|---|---|---|
| a `primary` | được | được | connect 0,18–0,44 ms; đọc p95 0,27–0,29 ms |
| b `hotkey` | được | chỉ `--probe` | xác nhận C2 và N1; chưa test `BindShortcuts` |
| c `paste` | được | **chưa** (có hộp thoại) | chưa có kết quả |
| d `mics` | được | được | xác nhận C1; sự kiện cắm/rút chạy trên PipeWire riêng |
| `mic-score` | được | được | 12/12 test pass |

Ghi chú spike a:
- PRIMARY của bạn đang rỗng (0 byte; `xclip` và `wl-paste` cho cùng kết quả). Số đo với 0 byte không đại diện cho text thật.
- Đối chứng: text 6 byte do một X11 client đặt, spike đọc đúng, p95 0,28 ms.
- **Chưa thử** chiều Wayland → XWayland với text thật. `wl-copy -p` bị treo khi chạy từ process nền.
- **[KC-mã]** `meta-x11-selection.c` không chặn X11 client nền đọc selection.
- Tôi đã đặt PRIMARY tạm thời bằng chuỗi thử khi nó đang rỗng, rồi xóa.

Ghi chú spike d: tôi test cắm/rút trên một `pipewire` riêng trong thư mục tạm, với source giả. Thiết bị âm thanh của bạn không đổi.

## 6. Lệnh người dùng cần chạy

### b. Phím tắt

```bash
cd /home/t9/code/Listenandrepeak/spikes/hotkey
./install-desktop.sh
systemd-run --user --pty --collect "$PWD/target/release/spike-hotkey" CTRL+ALT+r Pause
```

Kiểm tra:
1. Hộp thoại có hiện phím bạn yêu cầu không.
2. Giữ phím 2 s: đếm số dòng `Activated` (Q1).
3. Bấm Ctrl+Alt+R, nhả Ctrl và Alt trước R: có `Deactivated` không (C3a).
4. Chạy lại lệnh: hộp thoại không được hiện lần hai.

### c. Dán

```bash
cd /home/t9/code/Listenandrepeak/spikes/paste
./install-desktop.sh
# Copy một chuỗi thử tiếng Việt, rồi:
systemd-run --user --pty --collect "$PWD/target/release/spike-paste" shift-insert 5 3
```

Trong 5 s, đặt con trỏ vào app cần thử. Terminal: bôi đen một chuỗi **vô hại** khác để thấy nó dán PRIMARY hay clipboard. Thử thêm `ctrl-v` và `ctrl-shift-v`. Quan sát biểu tượng chia sẻ. Chạy lần hai để kiểm tra restore token. Thử với Bamboo bật.

### a. Selection trong từng app

```bash
/home/t9/code/Listenandrepeak/spikes/primary/target/release/spike-primary 20 --watch 120
```

Bôi đen rồi bỏ bôi đen trong Firefox, Chrome, VS Code, Ptyxis, PDF viewer, LibreOffice. Spike chỉ in độ dài.

### d. Mic

```bash
/home/t9/code/Listenandrepeak/spikes/mics/target/release/spike-mics 60
```

Cắm và rút mic trong 60 s.

## 7. Chưa thử

- `BindShortcuts`, hộp thoại, `Deactivated` trên máy thật.
- `RemoteDesktop`, libei, restore token, chỉ báo, dán trong từng app.
- Thời gian đổi A2DP/HFP.
- Autostart sau khi đăng nhập lại.
- Đọc PRIMARY từ app Wayland có text.
- Slint: RAM, thời gian mở, gõ tiếng Việt.
- Inference, VRAM, độ trễ model (ngoài phạm vi phản biện này).
