//! Cửa sổ cài đặt. Chỉ nói chuyện với daemon qua socket, không nạp model.
use lar_core::{
    config::Config,
    ipc::{self, Request, Response, State, Status},
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

slint::include_modules!();

const LANGS: [&str; 3] = ["vi", "en", "auto"];
const DEVICES: [&str; 3] = ["auto", "gpu", "cpu"];

fn index(list: &[&str], v: &str) -> i32 {
    list.iter().position(|x| *x == v).unwrap_or(0) as i32
}
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Dữ liệu đang hiện; chỉ đặt lại danh sách khi nó đổi, để không mất vị trí cuộn và con trỏ.
#[derive(Default)]
struct Shown {
    status: Status,
    /// Bỏ qua trạng thái cũ còn trên đường về ngay sau khi người dùng đổi cài đặt.
    edited: Option<Instant>,
}

fn apply(ui: &AppWindow, shown: &mut Shown, new: Option<Status>) {
    ui.set_connected(new.is_some());
    let Some(s) = new else {
        ui.set_state("Đang tắt".into());
        ui.set_tts_ready(false);
        ui.set_stt_ready(false);
        ui.set_download(-1);
        return;
    };
    let old = std::mem::take(&mut shown.status);
    ui.set_state(
        match s.state {
            State::Idle => "Sẵn sàng",
            State::Speaking => "Đang đọc",
            State::Recording => "Đang nghe",
            State::Transcribing => "Đang nhận dạng",
        }
        .into(),
    );
    ui.set_tts_ready(s.tts_ready);
    ui.set_stt_ready(s.stt_ready);
    ui.set_stt_backend((&s.stt_backend).into());
    ui.set_last_error((&s.last_error).into());
    ui.set_download(s.download.map_or(-1, i32::from));
    let mut timing = vec![];
    if let Some(x) = s.tts_first_audio_ms {
        timing.push(format!("Lần đọc gần nhất: có tiếng sau {x} ms."));
    }
    if let Some(x) = s.stt_latency_ms {
        timing.push(format!("Lần nói gần nhất: có text sau {x} ms."));
    }
    ui.set_timing(timing.join(" ").into());
    if old.hotkeys != s.hotkeys {
        let name = |id: &str| if id == "speak" { "Đọc text bôi đen, bấm lại để dừng" } else { "Giữ để nói, hoặc bấm để bật và tắt" };
        ui.set_hotkeys(model(s.hotkeys.iter().map(|(id, t)| KeyRow { name: name(id).into(), trigger: t.into() }).collect()));
    }
    let editing = shown.edited.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
    if !editing {
        if old.voices != s.voices {
            ui.set_voices(model(s.voices.iter().map(|v| (&v.name).into()).collect()));
        }
        let c = &s.config;
        ui.set_voice(s.voices.iter().position(|v| v.id == c.voice).map_or(-1, |i| i as i32));
        ui.set_speed(c.speed);
        ui.set_language(index(&LANGS, &c.stt_language));
        ui.set_device(index(&DEVICES, &c.stt_device));
        ui.set_cues(c.cues);
        ui.set_restore(c.restore_clipboard);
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
    shown.status = s;
}

fn main() -> Result<(), slint::PlatformError> {
    let t0 = Instant::now();
    let ui = AppWindow::new()?;
    // Trùng tên file .desktop để GNOME gắn đúng biểu tượng. Phải gọi sau khi tạo cửa sổ.
    slint::set_xdg_app_id(lar_core::APP_ID)?;
    if let Some(p) = std::env::args().nth(1).and_then(|p| p.parse().ok()) {
        ui.set_page(p);
    }
    let shown = Rc::new(RefCell::new(Shown::default()));

    // Mọi lệnh đi qua một luồng riêng, nên cửa sổ không bao giờ bị treo vì daemon.
    let (tx, rx) = mpsc::channel::<Request>();
    let (st_tx, st_rx) = mpsc::channel::<Option<Status>>();
    thread::spawn(move || {
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(r) => {
                    if let Err(e) = ipc::call(&r) {
                        eprintln!("daemon không nhận lệnh: {e:#}");
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            let s = match ipc::call(&Request::Status) {
                Ok(Response::Status { status }) => Some(*status),
                _ => None,
            };
            if st_tx.send(s).is_err() {
                return;
            }
        }
    });
    let _ = tx.send(Request::Status);

    let timer = slint::Timer::default();
    let (w, sh) = (ui.as_weak(), shown.clone());
    let mut first = true;
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        if let (Some(s), Some(ui)) = (st_rx.try_iter().last(), w.upgrade()) {
            apply(&ui, &mut sh.borrow_mut(), s);
            if std::mem::take(&mut first) && std::env::var_os("LAR_UI_TIMING").is_some() {
                eprintln!("cửa sổ có dữ liệu sau {} ms", t0.elapsed().as_millis());
            }
        }
    });

    let (w, sh, t) = (ui.as_weak(), shown.clone(), tx.clone());
    ui.on_changed(move || {
        let Some(ui) = w.upgrade() else { return };
        let mut sh = sh.borrow_mut();
        let old = &sh.status.config;
        let pick = |l: &[&str], i: i32| l[(i.max(0) as usize).min(l.len() - 1)].to_owned();
        let config = Config {
            voice: sh.status.voices.get(ui.get_voice() as usize).map_or(old.voice.clone(), |v| v.id.clone()),
            speed: ui.get_speed(),
            stt_language: pick(&LANGS, ui.get_language()),
            stt_device: pick(&DEVICES, ui.get_device()),
            cues: ui.get_cues(),
            restore_clipboard: ui.get_restore(),
            ..old.clone()
        };
        sh.status.config = config.clone();
        sh.edited = Some(Instant::now());
        let _ = t.send(Request::SetConfig { config });
    });
    let (sh, t) = (shown.clone(), tx.clone());
    ui.on_pin(move |id| {
        let mut sh = sh.borrow_mut();
        let config = Config { pinned_mic: id.into(), ..sh.status.config.clone() };
        sh.status.config = config.clone();
        sh.status.mics.clear(); // buộc vẽ lại danh sách ở lần cập nhật sau
        sh.edited = Some(Instant::now());
        let _ = t.send(Request::SetConfig { config });
    });
    let t = tx.clone();
    ui.on_speak(move |s| drop(t.send(Request::Speak { text: s.into() })));
    let t = tx.clone();
    ui.on_stop(move || drop(t.send(Request::StopSpeak)));
    let t = tx.clone();
    ui.on_download_models(move || drop(t.send(Request::DownloadModels)));
    let t = tx.clone();
    ui.on_copy_last(move || drop(t.send(Request::CopyLast)));
    ui.on_start_daemon(|| {
        thread::spawn(|| {
            let unit = format!("app-{}.service", lar_core::APP_ID);
            if let Err(e) = std::process::Command::new("systemctl").args(["--user", "start", &unit]).status() {
                eprintln!("không khởi động được daemon: {e}");
            }
        });
    });
    ui.run()
}
