//! Trạng thái chung và hai luồng việc: đọc, nhập giọng nói.
use crate::{
    audio::{Audio, Recording, PLAY_RATE, REC_RATE, Source},
    insert::{self, Inserter, Outcome},
    mics::{Mics, unix},
    models, notify,
    stretch::Stretch,
    stt::{self, Stt},
    tts::{Flow, Tts},
};
use anyhow::{Context, Result};
use lar_core::{
    config::Config,
    hotkey::{Action, PushToTalk},
    ipc::{State, Status, VoiceInfo},
    paths, text,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_RECORD: Duration = Duration::from_secs(60);
/// Người dùng hay nhả phím trước khi dứt lời.
const TAIL: Duration = Duration::from_millis(120);
/// Chờ người dùng nhả hết Super và Alt, nếu không app sẽ nhận nhầm tổ hợp phím.
const MODIFIER_GUARD: Duration = Duration::from_millis(200);

enum Speak {
    Text { text: String, epoch: u64, t0: Instant },
    Reload,
}
enum Dictate {
    Start { mic: Source, rec: Recording, at: Instant },
    Stop(Instant),
    CopyLast,
    Reload,
}

pub struct App {
    pub audio: Arc<Audio>,
    mics: Arc<Mutex<Mics>>,
    status: Mutex<Status>,
    changed: Condvar,
    ptt: Mutex<PushToTalk>,
    born: Instant,
    /// Tăng lên mỗi lần dừng hoặc đọc đoạn mới; việc cũ thấy khác số thì tự dừng.
    epoch: AtomicU64,
    speak_tx: Sender<Speak>,
    dict_tx: Sender<Dictate>,
    models: PathBuf,
}

static GPU: OnceLock<bool> = OnceLock::new();

impl App {
    pub fn start() -> Result<Arc<App>> {
        let config = Config::load(&paths::config_file());
        let mics = Arc::new(Mutex::new(Mics::load(paths::mic_history())));
        let m = mics.clone();
        let audio = Audio::start(move |s: Vec<Source>| m.lock().unwrap().update(s, unix()))?;
        let (speak_tx, speak_rx) = mpsc::channel();
        let (dict_tx, dict_rx) = mpsc::channel();
        let app = Arc::new(App {
            audio,
            mics,
            status: Mutex::new(Status { config, ..Default::default() }),
            changed: Condvar::new(),
            ptt: Mutex::default(),
            born: Instant::now(),
            epoch: 0.into(),
            speak_tx,
            dict_tx,
            models: paths::models_dir(),
        });
        let (a, b, c) = (app.clone(), app.clone(), app.clone());
        thread::Builder::new().name("speak".into()).spawn(move || a.speak_loop(speak_rx))?;
        thread::Builder::new().name("dictate".into()).spawn(move || b.dictate_loop(dict_rx))?;
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(1));
            c.mics.lock().unwrap().settled();
        });
        if !models::tts_present(&app.models) || !models::stt_present(&app.models) {
            notify::show("Listenandrepeak chưa có model", "Mở Listenandrepeak, vào trang Model và bấm Tải model.");
        }
        Ok(app)
    }

    // ---- trạng thái ----
    pub fn edit<T>(&self, f: impl FnOnce(&mut Status) -> T) -> T {
        let r = f(&mut self.status.lock().unwrap());
        self.changed.notify_all();
        r
    }
    pub fn config(&self) -> Config {
        self.status.lock().unwrap().config.clone()
    }
    pub fn state(&self) -> State {
        self.status.lock().unwrap().state
    }
    pub fn status(&self) -> Status {
        let mut s = self.status.lock().unwrap().clone();
        s.mics = self.mics.lock().unwrap().list(&s.config.pinned_mic, unix());
        s.voices = voices(&self.models.join("zerotts/voices"));
        s
    }
    /// Chờ đến khi trạng thái khác `old`.
    pub fn wait_state(&self, old: State) -> State {
        let g = self.status.lock().unwrap();
        self.changed.wait_while(g, |s| s.state == old).unwrap().state
    }
    fn fail(&self, what: &str, e: &anyhow::Error) {
        eprintln!("{what}: {e:#}");
        self.edit(|s| s.last_error = format!("{what}: {e:#}"));
        notify::show(what, &format!("{e:#}"));
    }

    pub fn set_config(&self, c: Config) -> Result<()> {
        let c = c.sanitized();
        c.save(&paths::config_file()).context("không lưu được cài đặt")?;
        let old = self.edit(|s| std::mem::replace(&mut s.config, c.clone()));
        if old.voice != c.voice || old.tts_threads != c.tts_threads {
            let _ = self.speak_tx.send(Speak::Reload);
        }
        if old.stt_device != c.stt_device {
            let _ = self.dict_tx.send(Dictate::Reload);
        }
        Ok(())
    }

    pub fn download(self: &Arc<Self>) {
        let busy = self.edit(|s| {
            let busy = s.download.is_some();
            s.download.get_or_insert(0);
            busy
        });
        if busy {
            return;
        }
        let app = self.clone();
        thread::spawn(move || {
            let gpu = *GPU.get_or_init(stt::has_gpu);
            let r = models::download(&app.models, gpu, &|p| {
                if app.status.lock().unwrap().download != Some(p) {
                    app.edit(|s| s.download = Some(p));
                }
            });
            app.edit(|s| s.download = None);
            match r {
                Ok(()) => {
                    let _ = app.speak_tx.send(Speak::Reload);
                    let _ = app.dict_tx.send(Dictate::Reload);
                    notify::show("Listenandrepeak", "Đã tải xong model.");
                }
                Err(e) => app.fail("Không tải được model", &e),
            }
        });
    }

    // ---- đọc ----
    pub fn toggle_speak(&self) {
        let t0 = Instant::now();
        if self.state() == State::Speaking {
            return self.stop_speak();
        }
        match insert::selected_text() {
            Ok(t) if t.trim().is_empty() => notify::show("Chưa có gì để đọc", "Bôi đen một đoạn text rồi bấm lại."),
            Ok(t) => self.speak(t, t0),
            Err(e) => self.fail("Không đọc được đoạn bôi đen", &e),
        }
    }
    pub fn speak(&self, text: String, t0: Instant) {
        if matches!(self.state(), State::Recording | State::Transcribing) {
            return; // không đọc đè lên lúc người dùng đang nói
        }
        self.audio.flush();
        let epoch = self.epoch.fetch_add(1, SeqCst) + 1;
        self.edit(|s| s.state = State::Speaking);
        let _ = self.speak_tx.send(Speak::Text { text, epoch, t0 });
    }
    pub fn stop_speak(&self) {
        self.epoch.fetch_add(1, SeqCst);
        self.audio.flush();
        self.edit(|s| {
            if s.state == State::Speaking {
                s.state = State::Idle
            }
        });
    }

    fn speak_loop(&self, rx: Receiver<Speak>) {
        let mut engine: Option<Tts> = None;
        let mut threads = 0;
        self.load_tts(&mut engine, &mut threads);
        for job in rx {
            match job {
                Speak::Reload => self.load_tts(&mut engine, &mut threads),
                Speak::Text { text, epoch, t0 } => {
                    if self.epoch.load(SeqCst) != epoch {
                        continue;
                    }
                    let r = match &mut engine {
                        Some(t) => self.speak_one(t, &text, epoch),
                        None => Err(anyhow::anyhow!("model đọc chưa sẵn sàng")),
                    };
                    if let Err(e) = r {
                        self.fail("Không đọc được", &e);
                    }
                    let live = self.epoch.load(SeqCst) == epoch;
                    self.edit(|s| {
                        if live && s.state == State::Speaking {
                            s.state = State::Idle;
                        }
                        if let Some(a) = self.audio.first_sample_at().filter(|a| *a > t0) {
                            s.tts_first_audio_ms = Some((a - t0).as_millis() as u32);
                        }
                    });
                }
            }
        }
    }
    fn load_tts(&self, engine: &mut Option<Tts>, threads: &mut usize) {
        let c = self.config();
        let r = match engine {
            Some(t) if *threads == c.tts_threads => t.set_voice(&c.voice),
            _ if !models::tts_present(&self.models) => return,
            _ => {
                *engine = None;
                Tts::load(&self.models.join("zerotts"), &c.voice, c.tts_threads).map(|t| {
                    *engine = Some(t);
                    *threads = c.tts_threads;
                })
            }
        };
        self.edit(|s| s.tts_ready = engine.is_some());
        if let Err(e) = r {
            self.fail("Không nạp được model đọc", &e);
        }
    }
    fn speak_one(&self, tts: &mut Tts, text: &str, epoch: u64) -> Result<()> {
        let cancelled = || self.epoch.load(SeqCst) != epoch;
        let mut st = Stretch::new(self.config().speed);
        let mut out = vec![];
        self.audio.begin();
        for chunk in text::chunks(text) {
            tts.speak(&chunk, &mut |pcm| {
                out.clear();
                st.push(pcm, &mut out);
                if self.audio.push(&out, &cancelled) { Flow::Continue } else { Flow::Stop }
            })?;
            if cancelled() {
                break;
            }
        }
        if cancelled() {
            // Có thể đã đẩy thêm một khúc ngay sau `flush` của người bấm dừng.
            self.audio.flush();
            return Ok(());
        }
        out.clear();
        st.finish(&mut out);
        self.audio.push(&out, &cancelled);
        self.audio.drain(&cancelled);
        Ok(())
    }

    // ---- nhập giọng nói ----
    pub fn dictate_pressed(&self) {
        let a = self.ptt.lock().unwrap().pressed(self.born.elapsed());
        self.dictate(a);
    }
    pub fn dictate_released(&self) {
        let a = self.ptt.lock().unwrap().released(self.born.elapsed());
        self.dictate(a);
    }
    pub fn toggle_dictate(&self) {
        let a = {
            let mut p = self.ptt.lock().unwrap();
            let t = self.born.elapsed();
            let a = p.pressed(t);
            p.released(t);
            a
        };
        self.dictate(a);
    }
    /// Trả `true` nếu còn phải theo dõi việc giữ phím.
    pub fn dictate_tick(&self) -> bool {
        let (a, held) = {
            let mut p = self.ptt.lock().unwrap();
            (p.tick(self.born.elapsed()), p.held())
        };
        self.dictate(a);
        held
    }

    fn dictate(&self, a: Option<Action>) {
        match a {
            Some(Action::Start) => {
                if let Err(e) = self.start_recording() {
                    self.ptt.lock().unwrap().reset();
                    self.fail("Không nhập được giọng nói", &e);
                }
            }
            Some(Action::Stop) => drop(self.dict_tx.send(Dictate::Stop(Instant::now()))),
            None => {}
        }
    }

    /// Mở mic ngay tại đây, không chờ câu trước nhận dạng xong, nên không mất đầu câu.
    fn start_recording(&self) -> Result<()> {
        let (ready, pinned) = self.edit(|s| (s.stt_ready, s.config.pinned_mic.clone()));
        if !ready {
            anyhow::bail!("model nhận dạng chưa sẵn sàng, hãy thử lại sau vài giây");
        }
        let mic = self.mics.lock().unwrap().choose(&pinned, unix()).context("không có mic nào đang kết nối")?;
        self.stop_speak(); // loa im thì mic mới sạch
        self.edit(|s| s.state = State::Recording);
        let rec = self.audio.record(&mic.id);
        let _ = self.dict_tx.send(Dictate::Start { mic, rec, at: Instant::now() });
        Ok(())
    }

    pub fn copy_last(&self) {
        let _ = self.dict_tx.send(Dictate::CopyLast);
    }

    fn dictate_loop(&self, rx: Receiver<Dictate>) {
        let mut ins = Inserter::new().map_err(|e| eprintln!("{e:#}")).ok();
        let mut engine = None;
        let mut last = String::new();
        self.load_stt(&mut engine);
        while let Ok(c) = rx.recv() {
            match c {
                Dictate::Reload => self.load_stt(&mut engine),
                Dictate::Stop(_) => {}
                Dictate::CopyLast => {
                    if let (false, Some(i)) = (last.is_empty(), &mut ins)
                        && let Err(e) = i.copy(&last)
                    {
                        self.fail("Không chép được", &e);
                    }
                }
                Dictate::Start { mic, rec, at } => {
                    let mut reload = false;
                    let r = self.dictate_one(&rx, &mic, &rec, at, &mut engine, &mut ins, &mut last, &mut reload);
                    self.audio.stop_record(&rec);
                    self.edit(|s| s.state = State::Idle);
                    if let Err(e) = r {
                        self.fail("Không nhập được giọng nói", &e);
                    }
                    if reload {
                        self.load_stt(&mut engine);
                    }
                }
            }
        }
    }
    fn load_stt(&self, engine: &mut Option<Stt>) {
        if !models::stt_present(&self.models) {
            return;
        }
        self.edit(|s| s.stt_ready = false);
        *engine = None; // trả VRAM trước khi nạp bản mới
        let r = Stt::load(&self.models, &self.config().stt_device);
        self.edit(|s| {
            s.stt_ready = r.is_ok();
            s.stt_backend = r.as_ref().map_or(String::new(), |s| s.backend.clone());
        });
        match r {
            Ok(s) => *engine = Some(s),
            Err(e) => self.fail("Không nạp được model nhận dạng", &e),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dictate_one(
        &self,
        rx: &Receiver<Dictate>,
        mic: &Source,
        rec: &Recording,
        started: Instant,
        engine: &mut Option<Stt>,
        ins: &mut Option<Inserter>,
        last: &mut String,
        reload: &mut bool,
    ) -> Result<()> {
        let cfg = self.config();
        let stt = engine.as_mut().context("model nhận dạng chưa sẵn sàng")?;
        self.edit(|s| s.state = State::Recording);
        let mut pcm: Vec<f32> = Vec::with_capacity(REC_RATE as usize * 10);
        let mut stop_at: Option<Instant> = None;
        let mut heard = false;
        let mut lost = false;
        let mut awake: Option<Instant> = None;
        loop {
            // Audio vẫn vào hàng chờ trong lúc này, nên không mất mẫu nào.
            if stop_at.is_none() && awake.is_none_or(|t| t.elapsed() > Duration::from_millis(700)) {
                stt.keep_awake();
                awake = Some(Instant::now());
            }
            // Sau `Stop` thì không đọc lệnh nữa: lệnh kế tiếp thuộc về câu sau.
            if stop_at.is_none() {
                match rx.try_recv() {
                    Ok(Dictate::Stop(t)) => stop_at = Some(t),
                    Ok(Dictate::Reload) => *reload = true,
                    _ => {}
                }
            }
            if stop_at.is_none() && started.elapsed() > MAX_RECORD {
                self.ptt.lock().unwrap().reset();
                notify::show("Đã dừng thu âm", "Mỗi lần nói tối đa 60 giây.");
                stop_at = Some(Instant::now());
            }
            match rec.rx.recv_timeout(Duration::from_millis(10)) {
                // Lệnh dừng có thể được xử lý muộn; phần thu sau lúc dừng phải bị bỏ.
                Ok((t, _)) if stop_at.is_some_and(|s| t > s + TAIL) => break,
                Ok((_, x)) => {
                    // Mic Bluetooth gửi toàn số 0 trong lúc đổi profile.
                    if !heard && x.iter().any(|v| *v != 0.0) {
                        heard = true;
                        if cfg.cues && stop_at.is_none() {
                            self.cue(880.0);
                        }
                    }
                    pcm.extend(x);
                }
                Err(RecvTimeoutError::Timeout) if stop_at.is_some_and(|t| t.elapsed() >= TAIL) => break,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    lost = stop_at.is_none();
                    break;
                }
            }
        }
        self.audio.stop_record(rec);
        if lost {
            self.ptt.lock().unwrap().reset();
            notify::show("Mic đã ngắt kết nối", &mic.name);
        }
        let stopped = stop_at.unwrap_or_else(Instant::now);
        if !heard {
            // Bấm nhầm rất ngắn thì không kết luận mic hỏng.
            if !lost && stopped.duration_since(started) > Duration::from_secs(2) {
                self.mics.lock().unwrap().silent(&mic.id, unix());
                anyhow::bail!("mic \"{}\" không có tín hiệu, hãy kiểm tra nút tắt tiếng", mic.name);
            }
            return Ok(());
        }
        if cfg.cues {
            self.cue(587.0);
        }
        if !stt::has_speech(&pcm) {
            return Ok(());
        }
        self.mics.lock().unwrap().used(&mic.id, unix());
        self.edit(|s| s.state = State::Transcribing);
        let text = stt.run(&pcm, &cfg.stt_language)?;
        if text.is_empty() {
            return Ok(());
        }
        last.clone_from(&text);
        if let Some(d) = MODIFIER_GUARD.checked_sub(stopped.elapsed()) {
            thread::sleep(d);
        }
        if ins.is_none() {
            *ins = Some(Inserter::new()?);
        }
        let ins = ins.as_mut().context("clipboard")?;
        let ready = stopped.elapsed();
        if let Outcome::CopiedOnly = ins.insert(&text, cfg.restore_clipboard)? {
            notify::show("Text đã nằm trong clipboard", "App chưa có quyền gõ phím. Bấm Ctrl+V để dán.");
        }
        self.edit(|s| s.stt_latency_ms = Some(ready.as_millis() as u32));
        Ok(())
    }

    /// Tiếng báo 60 ms, có vuốt hai đầu để không lách tách.
    fn cue(&self, hz: f32) {
        let n = PLAY_RATE as usize * 60 / 1000;
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let env = (i.min(n - i) as f32 / 480.0).min(1.0);
                (i as f32 * hz * std::f32::consts::TAU / PLAY_RATE as f32).sin() * 0.12 * env
            })
            .collect();
        self.audio.begin();
        self.audio.push(&x, &|| false);
    }
}

fn voices(dir: &std::path::Path) -> Vec<VoiceInfo> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<VoiceInfo> = rd
        .flatten()
        .filter(|e| e.path().join("voice.bin").exists())
        .map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let name = std::fs::read(e.path().join("meta.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|m| {
                    let get = |k: &str| m[k].as_str().map(str::to_owned);
                    get("display_name").or(get("name"))
                })
                .unwrap_or_else(|| id.clone());
            VoiceInfo { id, name }
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}
