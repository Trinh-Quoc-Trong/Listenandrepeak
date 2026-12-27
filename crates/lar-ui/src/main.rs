//! Cửa sổ của app. Chỉ nói chuyện với daemon qua socket, không nạp model.
mod one;

use lar_core::{
    config::Config,
    ipc::{self, HistoryItem, PlayerInfo, Request, Response, State, Status},
    log,
};
use slint::winit_030::{WinitWindowAccessor, winit};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    cell::RefCell,
    process::Command,
    rc::Rc,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

slint::include_modules!();

const LANGS: [&str; 3] = ["vi", "en", "auto"];
const DEVICES: [&str; 3] = ["auto", "gpu", "cpu"];
/// Nhiều đoạn hơn số này thì gộp lại, vì mỗi đoạn sẽ hẹp đến mức không bấm trúng được.
const MAX_SEGS: usize = 60;

fn index(list: &[&str], v: &str) -> i32 {
    list.iter().position(|x| *x == v).unwrap_or(0) as i32
}
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
/// Bản ngắn hơn một giây vẫn hiện 0:01.
fn length(ms: u64) -> String {
    clock((ms + 500).max(1000))
}
/// Viết hoa chữ đầu, vì lỗi của daemon được viết như một vế câu.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
fn megabytes(b: u64) -> String {
    match b as f64 / 1e6 {
        m if m < 10.0 => format!("{m:.1}").replace('.', ","),
        m => format!("{m:.0}"),
    }
}
/// "18:40", "Hôm qua 18:40" hoặc "24/12 18:40".
fn day(at: u64, now: chrono::DateTime<chrono::Local>) -> String {
    let Some(t) = chrono::DateTime::from_timestamp(at as i64, 0) else { return String::new() };
    let t = t.with_timezone(&chrono::Local);
    match (now.date_naive() - t.date_naive()).num_days() {
        0 => t.format("%H:%M"),
        1 => t.format("Hôm qua %H:%M"),
        _ => t.format("%d/%m %H:%M"),
    }
    .to_string()
}
/// Các đoạn để vẽ thanh thời gian. Không biết mốc thì cả bản là một đoạn.
fn segments(p: &PlayerInfo) -> Vec<Seg> {
    let step = p.ends.len().div_ceil(MAX_SEGS).max(1);
    let mut out: Vec<Seg> = vec![];
    for (i, e) in p.ends.iter().enumerate() {
        if (i + 1) % step == 0 || i + 1 == p.ends.len() {
            out.push(Seg { a: out.last().map_or(0.0, |s| s.b), b: *e as f32 });
        }
    }
    if out.is_empty() { vec![Seg { a: 0.0, b: p.total_ms as f32 }] } else { out }
}
/// Bám vào đầu đoạn gần nhất, nếu cách không quá `near`.
fn snap(segs: impl Iterator<Item = Seg>, ms: f32, near: f32) -> f32 {
    segs.map(|s| s.a).filter(|a| (a - ms).abs() <= near).min_by(|a, b| (a - ms).abs().total_cmp(&(b - ms).abs())).unwrap_or(ms)
}

/// Dữ liệu đang hiện; chỉ đặt lại danh sách khi nó đổi, để không mất vị trí cuộn và con trỏ.
#[derive(Default)]
struct Shown {
    started: bool,
    status: Status,
    history: Vec<HistoryItem>,
    /// Bỏ qua trạng thái cũ còn trên đường về ngay sau khi người dùng đổi cài đặt.
    edited: Option<Instant>,
}

/// Một lần hỏi daemon.
#[derive(Default)]
struct Update {
    /// `None` khi daemon không chạy.
    status: Option<Status>,
    /// Chỉ có khi danh sách đã đổi.
    history: Option<(Vec<HistoryItem>, u64, u64)>,
    /// Lỗi của lệnh người dùng vừa bấm.
    error: Option<String>,
}

fn apply(ui: &AppWindow, shown: &mut Shown, new: Update) {
    if let Some(e) = new.error {
        ui.set_toast(sentence(&e).into());
    }
    ui.set_connected(new.status.is_some());
    let Some(s) = new.status else {
        ui.set_state("Đang tắt".into());
        ui.set_recording(false);
        ui.set_transcribing(false);
        ui.set_tts_ready(false);
        ui.set_stt_ready(false);
        ui.set_download(-1);
        ui.set_player(Player::default());
        ui.set_segs(ModelRc::default());
        return;
    };
    let old = std::mem::take(&mut shown.status);
    let loading = !s.missing && !(s.tts_ready && s.stt_ready);
    ui.set_state(
        match s.state {
            State::Idle if loading => "Đang nạp model",
            State::Idle => "Sẵn sàng",
            State::Speaking => "Đang đọc",
            State::Recording => "Đang nghe",
            State::Transcribing => "Đang nhận dạng",
        }
        .into(),
    );
    ui.set_recording(s.state == State::Recording);
    ui.set_transcribing(s.state == State::Transcribing);
    ui.set_tts_ready(s.tts_ready);
    ui.set_stt_ready(s.stt_ready);
    ui.set_missing(s.missing);
    ui.set_stt_backend((&s.stt_backend).into());
    ui.set_download(s.download.map_or(-1, i32::from));
    ui.set_last_error((&s.last_error).into());
    // Lỗi có từ trước khi mở cửa sổ thì chỉ hiện trong Cài đặt.
    if shown.started && s.last_error != old.last_error && !s.last_error.is_empty() {
        ui.set_toast((&s.last_error).into());
    }
    ui.set_read_timing(s.tts_first_audio_ms.map_or(String::new(), |x| format!("Lần gần nhất có tiếng sau {x} ms.")).into());
    ui.set_talk_timing(s.stt_latency_ms.map_or(String::new(), |x| format!("Lần gần nhất có text sau {x} ms.")).into());

    if !shown.started || old.hotkeys != s.hotkeys {
        let row = |(id, trigger): &(String, String)| KeyRow {
            name: match id.as_str() {
                "speak" => "Bấm để đọc text bôi đen, bấm lại để dừng hoặc nghe tiếp. Giữ để lùi 10 giây.",
                "dictate" => "Giữ để nói, thả ra thì text hiện ở con trỏ. Hoặc bấm để bật, bấm lại để tắt.",
                _ => "",
            }
            .into(),
            trigger: trigger.into(),
        };
        ui.set_hotkeys(model(s.hotkeys.iter().map(row).collect()));
        ui.set_speak_key(s.hotkeys.iter().find(|h| h.0 == "speak").map_or("", |h| &h.1).into());
    }

    let p = s.player.clone().unwrap_or_default();
    if old.player.as_ref().map(|o| (&o.ends, o.total_ms)) != s.player.as_ref().map(|n| (&n.ends, n.total_ms)) {
        ui.set_segs(if s.player.is_some() { model(segments(&p)) } else { ModelRc::default() });
    }
    ui.set_player(Player {
        id: s.player.as_ref().map_or(String::new(), |p| p.id.to_string()).into(),
        title: (&p.title).into(),
        pos: p.pos_ms as f32,
        ready: p.ready_ms as f32,
        total: p.total_ms as f32,
        pos_text: clock(p.pos_ms).into(),
        // Chưa tạo xong thì độ dài chỉ là ước lượng.
        total_text: format!("{}{}", if p.complete { "" } else { "~" }, length(p.total_ms)).into(),
        complete: p.complete,
        playing: s.state == State::Speaking,
    });

    let voice_name = |id: &str| s.voices.iter().find(|v| v.id == id).map_or(id.to_owned(), |v| v.name.clone());
    let editing = shown.edited.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
    let new_voices = old.voices != s.voices;
    if new_voices {
        ui.set_voices(model(s.voices.iter().map(|v| (&v.name).into()).collect()));
    }
    if !editing {
        let c = &s.config;
        ui.set_voice(s.voices.iter().position(|v| v.id == c.voice).map_or(-1, |i| i as i32));
        ui.set_speed(c.speed);
        ui.set_language(index(&LANGS, &c.stt_language));
        ui.set_device(index(&DEVICES, &c.stt_device));
        ui.set_cues(c.cues);
        ui.set_restore(c.restore_clipboard);
        ui.set_history_on(c.history);
    }
    if old.mics != s.mics || old.config.pinned_mic != s.config.pinned_mic {
        let row = |m: &ipc::MicInfo| MicRow {
            id: (&m.id).into(),
            name: (&m.name).into(),
            score: m.score.round() as i32,
            active: m.active,
            pinned: m.id == s.config.pinned_mic,
        };
        ui.set_mics(model(s.mics.iter().map(row).collect()));
    }
    ui.set_auto_mic(s.config.pinned_mic.is_empty());

    let changed = new.history.is_some();
    if let Some((items, bytes, limit)) = new.history {
        ui.set_clips_size(format!("{} / {} MB", megabytes(bytes), limit / 1_000_000).into());
        shown.history = items;
    }
    if changed || new_voices {
        let now = chrono::Local::now();
        let row = |h: &HistoryItem| ClipRow {
            id: h.id.to_string().into(),
            title: (&h.title).into(),
            voice: voice_name(&h.voice).into(),
            length: length(h.ms).into(),
            at: day(h.at, now).into(),
        };
        ui.set_clips(model(shown.history.iter().map(row).collect()));
    }
    shown.status = s;
    shown.started = true;
}

/// Gửi lệnh và hỏi trạng thái ở luồng riêng, nên cửa sổ không bao giờ bị treo vì daemon.
fn talk(rx: mpsc::Receiver<Request>, ui: slint::Weak<AppWindow>, shown: impl Fn(&AppWindow, Update) + Send + Clone + 'static) {
    let mut rev = None;
    let mut wait = Duration::ZERO;
    loop {
        let mut u = Update::default();
        match rx.recv_timeout(wait) {
            Ok(r) => match ipc::call(&r) {
                Ok(Response::Error { message }) => {
                    log!("daemon báo lỗi: {message}");
                    u.error = Some(message);
                }
                Ok(_) => {}
                Err(e) => {
                    log!("daemon không nhận lệnh: {e:#}");
                    u.error = Some("Phần chạy nền không trả lời. Hãy thử lại, hoặc mở log trong Cài đặt.".into());
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        if let Ok(Response::Status { status }) = ipc::call(&Request::Status) {
            if rev != Some(status.history_rev)
                && let Ok(Response::History { items, bytes, limit }) = ipc::call(&Request::History)
            {
                rev = Some(status.history_rev);
                u.history = Some((items, bytes, limit));
            }
            u.status = Some(*status);
        } else {
            rev = None; // daemon khởi động lại thì số này đếm lại từ đầu
        }
        // Đang đọc thì hỏi dày hơn, để thanh thời gian chạy mượt.
        let busy = u.status.as_ref().is_some_and(|s| s.state == State::Speaking);
        wait = Duration::from_millis(if busy { 80 } else { 400 });
        let f = shown.clone();
        if ui.upgrade_in_event_loop(move |ui| f(&ui, u)).is_err() {
            return;
        }
    }
}

fn run_detached(program: &'static str, args: Vec<String>, ui: slint::Weak<AppWindow>, fail: &'static str) {
    thread::spawn(move || {
        let r = Command::new(program).args(&args).status();
        if !matches!(&r, Ok(s) if s.success()) {
            log!("{program} {args:?}: {r:?}");
            let _ = ui.upgrade_in_event_loop(move |ui| ui.set_toast(fail.into()));
        }
    });
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
}

fn main() -> Result<(), slint::PlatformError> {
    let t0 = Instant::now();
    log::init("lar-ui");
    let left = one::replace();
    let ui = AppWindow::new()?;
    // Trùng tên file .desktop để GNOME gắn đúng biểu tượng. Phải gọi sau khi tạo cửa sổ.
    slint::set_xdg_app_id(lar_core::APP_ID)?;
    // Thanh tiêu đề do hệ thống vẽ cũng phải tối, dù Ubuntu đang dùng giao diện sáng.
    let w = ui.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(ui) = w.upgrade() else { return };
        if let Ok(win) = ui.window().winit_window().await {
            win.set_theme(Some(winit::window::Theme::Dark));
        }
    });
    if let Some(l) = left {
        ui.set_page(l.page);
        ui.set_draft(l.draft.into());
    }
    if let Some(p) = std::env::args().nth(1).and_then(|p| p.parse().ok()) {
        ui.set_page(p);
    }
    let w = ui.as_weak();
    one::watch(move |give| {
        let _ = w.upgrade_in_event_loop(move |ui| {
            give(one::Left { page: ui.get_page(), draft: ui.get_draft().into() });
            let _ = slint::quit_event_loop();
        });
    });

    let (tx, rx) = mpsc::channel::<Request>();
    let w = ui.as_weak();
    thread::spawn(move || {
        talk(rx, w, move |ui, u| {
            SHOWN.with_borrow_mut(|sh| {
                let first = !sh.started;
                apply(ui, sh, u);
                if first && sh.started {
                    log!("cửa sổ có dữ liệu sau {} ms", t0.elapsed().as_millis());
                }
            })
        })
    });
    let send = Rc::new(move |r: Request| drop(tx.send(r)));
    let config = {
        let send = send.clone();
        Rc::new(move |edit: &dyn Fn(&Status, &mut Config)| {
            let config = SHOWN.with_borrow_mut(|sh| {
                let mut c = sh.status.config.clone();
                edit(&sh.status, &mut c);
                sh.status.config = c.clone();
                sh.edited = Some(Instant::now());
                c
            });
            send(Request::SetConfig { config });
        })
    };

    let (w, c) = (ui.as_weak(), config.clone());
    ui.on_changed(move || {
        let Some(ui) = w.upgrade() else { return };
        let pick = |l: &[&str], i: i32| l[(i.max(0) as usize).min(l.len() - 1)].to_owned();
        c(&|s, c| {
            if let Some(v) = s.voices.get(ui.get_voice() as usize) {
                c.voice = v.id.clone();
            }
            c.speed = (ui.get_speed() * 20.0).round() / 20.0;
            c.stt_language = pick(&LANGS, ui.get_language());
            c.stt_device = pick(&DEVICES, ui.get_device());
            c.cues = ui.get_cues();
            c.restore_clipboard = ui.get_restore();
            c.history = ui.get_history_on();
        });
    });
    ui.on_pin(move |id| {
        config(&|_, c| c.pinned_mic = id.to_string());
        SHOWN.with_borrow_mut(|sh| sh.status.mics.clear()); // buộc vẽ lại danh sách ở lần cập nhật sau
    });

    ui.on_clock(|ms| clock(ms.max(0.0) as u64).into());
    let w = ui.as_weak();
    ui.on_snap(move |ms, near| w.upgrade().map_or(ms, |ui| snap(ui.get_segs().iter(), ms, near)));

    macro_rules! on {
        ($cb:ident, ($($a:ident),*) => $r:expr) => {{
            let send = send.clone();
            ui.$cb(move |$($a),*| if let Some(r) = $r { send(r) });
        }};
    }
    on!(on_speak, (s) => Some(Request::Speak { text: s.into() }));
    on!(on_toggle_pause, () => Some(Request::TogglePause));
    on!(on_skip, (ms) => Some(Request::Skip { ms: ms as i64 }));
    on!(on_seek, (ms) => Some(Request::Seek { ms: ms.max(0.0) as u64 }));
    on!(on_play, (id) => id.parse().ok().map(|id| Request::Play { id }));
    on!(on_remove, (id) => id.parse().ok().map(|id| Request::DeleteHistory { id }));
    on!(on_clear_history, () => Some(Request::ClearHistory));
    on!(on_dictate, () => Some(Request::ToggleDictate));
    on!(on_copy_last, () => Some(Request::CopyLast));
    on!(on_download_models, () => Some(Request::DownloadModels));
    on!(on_bind_hotkeys, () => Some(Request::BindHotkeys));

    let w = ui.as_weak();
    ui.on_start_daemon(move || {
        let unit = format!("app-{}.service", lar_core::APP_ID);
        run_detached("systemctl", vec!["--user".into(), "start".into(), unit], w.clone(), "Không khởi động được phần chạy nền. Hãy đăng xuất rồi đăng nhập lại.");
    });
    let w = ui.as_weak();
    ui.on_edit_hotkeys(move || {
        run_detached("gnome-control-center", vec!["applications".into(), lar_core::APP_ID.into()], w.clone(), "Không mở được Cài đặt Ubuntu. Hãy tự mở, vào Ứng dụng rồi chọn Listenandrepeak.");
    });
    let w = ui.as_weak();
    ui.on_open_log(move || {
        run_detached("xdg-open", vec![log::file("lar").display().to_string()], w.clone(), "Không mở được file log.");
    });
    ui.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn player(ends: Vec<u64>, total_ms: u64) -> PlayerInfo {
        PlayerInfo { ends, total_ms, ..Default::default() }
    }
    #[test]
    fn dong_ho_va_dung_luong() {
        assert_eq!([0, 59_999, 60_000, 3_725_000].map(clock), ["0:00", "0:59", "1:00", "1:02:05"]);
        assert_eq!([0, 1_240_000, 12_400_000, 200_000_000].map(megabytes), ["0,0", "1,2", "12", "200"]);
    }
    #[test]
    fn do_dai_va_cau_loi() {
        assert_eq!([300, 1_400, 1_600, 61_000].map(length), ["0:01", "0:01", "0:02", "1:01"]);
        assert_eq!(["đang thu âm", ""].map(sentence), ["Đang thu âm", ""]);
    }
    #[test]
    fn ngay_gio() {
        let now = chrono::Local::now();
        let at = |d: i64| (now - chrono::Duration::days(d)).timestamp() as u64;
        assert_eq!(day(at(0), now).len(), 5);
        assert!(day(at(1), now).starts_with("Hôm qua "));
        assert!(day(at(9), now).contains('/'));
    }
    #[test]
    fn chia_doan_va_bam_vao_dau_doan() {
        let s = segments(&player(vec![1000, 2500], 2500));
        assert_eq!(s, [Seg { a: 0.0, b: 1000.0 }, Seg { a: 1000.0, b: 2500.0 }]);
        assert_eq!(segments(&player(vec![], 900)), [Seg { a: 0.0, b: 900.0 }]);
        let many = segments(&player((1..=1000).map(|i| i * 100).collect(), 100_000));
        assert!(many.len() <= MAX_SEGS && many.last().unwrap().b == 100_000.0);
        assert_eq!(snap(s.iter().cloned(), 1040.0, 50.0), 1000.0);
        assert_eq!(snap(s.iter().cloned(), 1060.0, 50.0), 1060.0);
        assert_eq!(snap(s.into_iter(), 20.0, 50.0), 0.0);
    }
}
