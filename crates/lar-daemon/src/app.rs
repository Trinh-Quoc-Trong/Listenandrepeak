//! Trạng thái chung và hai luồng việc: đọc, nhập giọng nói.
use crate::{
    audio::{Audio, PLAY_RATE, Push, REC_RATE, Recording, Source},
    clip::{Clip, Decoder, Encoder, FRAME_MS},
    history::{self, History},
    insert::{self, Inserter, Outcome},
    mics::{Mics, unix},
    models, notify,
    stretch::Stretch,
    stt::{self, Stt},
    tts::{Flow, Tts},
};
use anyhow::{Context, Result};
use lar_core::log;
use lar_core::{
    config::Config,
    hotkey::{Action, PushToTalk},
    ipc::{HistoryItem, PlayerInfo, State, Status, VoiceInfo},
    paths,
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// Số câu được mở mic trước khi câu cũ nhận dạng xong.
const MAX_TAKES: usize = 3;
const MAX_RECORD: Duration = Duration::from_secs(60);
/// Người dùng hay nhả phím trước khi dứt lời.
const TAIL: Duration = Duration::from_millis(120);
/// Không chắc phím nói còn được giữ: dừng khi im lặng chừng này, hoặc khi hết `UNSURE_MAX` (nơi ồn
/// thì không bao giờ im lặng).
const QUIET_MS: usize = 500;
const UNSURE_MAX: Duration = Duration::from_secs(5);
/// Chờ người dùng nhả hết Super và Alt, nếu không app sẽ nhận nhầm tổ hợp phím.
const MODIFIER_GUARD: Duration = Duration::from_millis(200);

/// Tạo trước tối đa chừng này audio so với chỗ đang nghe.
const SYNTH_AHEAD: Duration = Duration::from_secs(120);

enum Speak {
    Job(Arc<Clip>),
    /// Có việc cần xem lại: nghe tiếp, tua, đổi bản.
    Wake,
    Reload,
}

/// Trình phát: đang mở bản nào, ở đâu.
#[derive(Default)]
struct Deck {
    clip: Option<Arc<Clip>>,
    /// Frame kế tiếp sẽ đưa vào hàng chờ phát.
    frame: usize,
    playing: bool,
    t0: Option<Instant>,
    /// Đoạn đang bôi đen lúc bắt đầu đọc. Bấm phím đọc lần nữa mà đoạn bôi đen vẫn thế
    /// thì người dùng muốn dừng; khác đi thì họ muốn đọc đoạn mới.
    seen: String,
    /// Lần bấm phím đọc gần nhất là dừng hoặc nghe tiếp, nên giữ phím có nghĩa là lùi lại.
    can_rewind: bool,
    /// Các frame còn trong hàng chờ phát: (tổng số mẫu đã đưa vào, frame kế tiếp).
    /// Đo bằng mẫu nên vẫn đúng khi tốc độ đọc đổi giữa chừng.
    sent: VecDeque<(u64, usize)>,
}
enum Dictate {
    Start { mic: Source, rec: Recording, at: Instant },
    Stop(Instant),
    /// Có thể đã nhả phím: dừng khi người dùng im lặng.
    StopWhenQuiet,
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
    deck: Mutex<Deck>,
    deck_changed: Condvar,
    /// Tăng mỗi lần dừng, tua hoặc đổi bản; luồng phát thấy khác số thì bỏ phần đang làm.
    epoch: AtomicU64,
    history: Mutex<History>,
    /// Mọi bản còn đang được phát hoặc đang tạo dở, để không mở hai lần cùng một bản
    /// và để lệnh xóa tới được cả bản đang tạo.
    live: Mutex<Vec<Weak<Clip>>>,
    /// Đang xử lý phím đọc.
    key_busy: Mutex<()>,
    /// Số lần thu âm đã mở mic mà chưa xong. Chỉ đổi trong lúc giữ khóa `status`.
    takes: AtomicUsize,
    speak_tx: Sender<Speak>,
    dict_tx: Sender<Dictate>,
    models: PathBuf,
    /// Báo cho luồng phím tắt xin quyền lại.
    pub ask_hotkeys: tokio::sync::Notify,
    /// Lệnh `lar key` chuyển phím vào đây.
    pub key_tx: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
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
            deck: Mutex::default(),
            deck_changed: Condvar::new(),
            epoch: 0.into(),
            history: Mutex::new(History::load(paths::history_dir(), history::LIMIT)),
            live: Mutex::default(),
            key_busy: Mutex::default(),
            takes: 0.into(),
            speak_tx,
            dict_tx,
            models: paths::models_dir(),
            ask_hotkeys: Default::default(),
            key_tx: Mutex::default(),
        });
        let (a, b, c, d) = (app.clone(), app.clone(), app.clone(), app.clone());
        thread::Builder::new().name("speak".into()).spawn(move || a.speak_loop(speak_rx))?;
        thread::Builder::new().name("play".into()).spawn(move || d.play_loop())?;
        thread::Builder::new().name("dictate".into()).spawn(move || b.dictate_loop(dict_rx))?;
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(1));
            c.mics.lock().unwrap().settled();
        });
        if !models::tts_present(&app.models) || !models::stt_present(&app.models) {
            notify::show("Listenandrepeak chưa có model", "Mở Listenandrepeak rồi bấm Tải model.");
        }
        Ok(app)
    }

    // ---- trạng thái ----
    pub fn edit<T>(&self, f: impl FnOnce(&mut Status) -> T) -> T {
        let mut s = self.status.lock().unwrap();
        let old = s.state;
        let r = f(&mut s);
        if s.state != old {
            log!("trạng thái: {old:?} → {:?}", s.state);
        }
        drop(s);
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
        s.missing = !models::tts_present(&self.models) || !models::stt_present(&self.models);
        s.mics = self.mics.lock().unwrap().list(&s.config.pinned_mic, unix());
        let d = self.deck.lock().unwrap();
        s.player = d.clip.as_ref().map(|c| {
            let (total_ms, ends) = c.timeline();
            PlayerInfo {
                id: c.id,
                title: history::title(&c.text),
                pos_ms: self.audible(&d) as u64 * FRAME_MS,
                ready_ms: c.ready_ms(),
                total_ms,
                ends,
                complete: c.ended(),
            }
        });
        s
    }
    /// Chờ đến khi trạng thái khác `old`.
    pub fn wait_state(&self, old: State) -> State {
        let g = self.status.lock().unwrap();
        self.changed.wait_while(g, |s| s.state == old).unwrap().state
    }
    /// Cho các lệnh không có nơi trả lỗi về: phím tắt và biểu tượng trên thanh.
    pub fn report(&self, r: Result<()>) {
        if let Err(e) = r {
            self.fail("Không đọc được", &e);
        }
    }
    fn fail(&self, what: &str, e: &anyhow::Error) {
        log!("LỖI {what}: {e:#}");
        self.edit(|s| s.last_error = format!("{what}: {e:#}"));
        notify::show(what, &format!("{e:#}"));
    }

    pub fn set_config(&self, c: Config) -> Result<()> {
        let c = c.sanitized();
        c.save(&paths::config_file()).context("không lưu được cài đặt")?;
        log!("cài đặt mới: {c:?}");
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
    /// Frame người dùng đang nghe, không phải frame vừa đưa vào hàng chờ phát.
    fn audible(&self, d: &Deck) -> usize {
        if !d.playing {
            return d.frame;
        }
        let gone = self.audio.gone();
        d.sent.iter().rev().find(|(n, _)| *n <= gone).map_or(d.frame, |x| x.1)
    }

    /// Mọi thay đổi của trình phát đi qua đây: dừng tiếng cũ, sửa, rồi phát tiếp nếu cần.
    /// Thứ tự khóa luôn là `deck` rồi `status`.
    fn with_deck<T>(&self, f: impl FnOnce(&mut Deck, State) -> T) -> T {
        let mut d = self.deck.lock().unwrap();
        let state = self.edit(|s| s.state);
        let at = self.audible(&d);
        self.epoch.fetch_add(1, SeqCst);
        self.audio.flush();
        d.sent.clear();
        d.frame = at;
        let r = f(&mut d, state);
        self.edit(|s| match s.state {
            State::Idle | State::Speaking => s.state = if d.playing { State::Speaking } else { State::Idle },
            _ => {}
        });
        self.deck_changed.notify_all();
        let _ = self.speak_tx.send(Speak::Wake);
        r
    }

    /// Phím đọc. Có đoạn mới bôi đen thì đọc đoạn đó. Không có thì dừng, hoặc nghe tiếp.
    pub fn toggle_speak(self: &Arc<Self>) -> Result<()> {
        let t0 = Instant::now();
        // Hai lệnh tới cùng lúc là một lần bấm; làm cả hai thì vừa dừng đã đọc lại.
        let Ok(_busy) = self.key_busy.try_lock() else {
            log!("phím đọc: bỏ qua, lần bấm trước chưa xong");
            return Ok(());
        };
        let was = self.state() == State::Speaking;
        if was {
            self.stop_speak(); // im lặng ngay, rồi mới xem người dùng có bôi đen đoạn khác không
        }
        let sel = insert::selected_text().map(|t| if t.trim().is_empty() { String::new() } else { t });
        let voice = self.config().voice;
        let (new, midway) = {
            let mut d = self.deck.lock().unwrap();
            let new = sel.as_ref().is_ok_and(|t| !t.is_empty() && *t != d.seen);
            let midway = d.clip.as_ref().is_some_and(|c| d.frame < c.frames() || !c.ended());
            let other_voice = d.clip.as_ref().is_some_and(|c| c.voice != voice) && sel.as_ref().is_ok_and(|t| !t.is_empty());
            d.can_rewind = !new;
            (new, midway && (was || !other_voice))
        };
        log!("phím đọc: đang đọc = {was}, bôi đen = {:?} ký tự, đoạn mới = {new}, đang dở = {midway}, {} ms", sel.as_ref().map(|t| t.chars().count()).ok(), t0.elapsed().as_millis());
        match sel {
            _ if was && !new => {} // đã dừng ở trên
            _ if !new && midway => self.resume()?,
            Ok(t) if t.is_empty() => notify::show("Chưa có gì để đọc", "Bôi đen một đoạn text rồi bấm lại."),
            Ok(t) => {
                self.speak(&t, t0)?;
                self.deck.lock().unwrap().seen = t; // bị từ chối (đang thu âm) thì lần bấm sau vẫn là đoạn mới
            }
            Err(e) => self.fail("Không đọc được đoạn bôi đen", &e),
        }
        Ok(())
    }
    /// Giữ phím đọc: lùi 10 giây rồi nghe tiếp. Lúc vừa bắt đầu một đoạn mới thì không có gì để lùi.
    pub fn hold_speak(&self) {
        self.with_deck(|d, state| {
            if d.can_rewind && d.clip.is_some() && matches!(state, State::Idle | State::Speaking) {
                d.frame = d.frame.saturating_sub((10_000 / FRAME_MS) as usize);
                d.playing = true;
                log!("giữ phím: lùi về {} ms", d.frame as u64 * FRAME_MS);
            }
        });
    }
    /// Khi việc đọc bắt đầu từ cửa sổ hay CLI: ghi lại đoạn đang bôi đen sẵn, để lần bấm phím
    /// kế tiếp hiểu là dừng chứ không phải đọc đoạn cũ đó.
    pub fn note_selection(self: &Arc<Self>) {
        let app = self.clone();
        thread::spawn(move || {
            let t = insert::selected_text().unwrap_or_default();
            app.deck.lock().unwrap().seen = t;
        });
    }

    pub fn speak(&self, text: &str, t0: Instant) -> Result<()> {
        let (text, c) = (text.trim(), self.config());
        let clip = match self.find_live(|k| k.text == text && k.voice == c.voice) {
            Some(k) => k,
            None => {
                let mut h = self.history.lock().unwrap();
                match h.find(text, &c.voice).and_then(|id| h.open(id).ok()) {
                    Some(k) => Arc::new(k),
                    None => match Clip::new(h.new_id(), text.to_owned(), c.voice) {
                        Some(k) => Arc::new(k),
                        None => {
                            notify::show("Chưa có gì để đọc", "Đoạn này không có chữ nào.");
                            return Ok(());
                        }
                    },
                }
            }
        };
        log!("mở bản {}: {} ký tự, giọng {}, đã có {} ms, trọn vẹn = {}", clip.id, clip.text.chars().count(), clip.voice, clip.ready_ms(), clip.complete());
        self.history.lock().unwrap().touch(clip.id);
        self.play(clip, Some(t0))
    }
    fn find_live(&self, f: impl Fn(&Clip) -> bool) -> Option<Arc<Clip>> {
        self.live.lock().unwrap().iter().filter_map(Weak::upgrade).find(|c| !c.forgotten() && f(c))
    }
    pub fn play_history(&self, id: u64) -> Result<()> {
        let clip = match self.find_live(|c| c.id == id) {
            Some(c) => c,
            None => {
                let r = self.history.lock().unwrap().open(id);
                self.edit(|s| s.history_rev += 1);
                Arc::new(r?)
            }
        };
        self.play(clip, None)
    }
    fn play(&self, clip: Arc<Clip>, t0: Option<Instant>) -> Result<()> {
        if !clip.complete() {
            anyhow::ensure!(self.edit(|s| s.tts_ready) || clip.frames() > 0, "model đọc chưa sẵn sàng, hãy thử lại sau vài giây");
        }
        let job = clip.clone();
        {
            let mut live = self.live.lock().unwrap();
            live.retain(|w| w.strong_count() > 0 && !std::ptr::eq(w.as_ptr(), Arc::as_ptr(&clip)));
            live.push(Arc::downgrade(&clip));
        }
        self.with_deck(|d, state| {
            anyhow::ensure!(matches!(state, State::Idle | State::Speaking), "đang thu âm, không đọc được");
            (d.clip, d.frame, d.playing, d.t0) = (Some(clip), 0, true, t0);
            Ok(())
        })?;
        if !job.complete() {
            let _ = self.speak_tx.send(Speak::Job(job)); // sau khi bản này đã được mở
        }
        self.edit(|s| s.history_rev += 1);
        Ok(())
    }
    pub fn stop_speak(&self) {
        self.with_deck(|d, _| d.playing = false);
    }
    pub fn resume(&self) -> Result<()> {
        let clip = self.deck.lock().unwrap().clip.clone().context("chưa có bản nào để nghe")?;
        if !clip.complete() {
            let _ = self.speak_tx.send(Speak::Job(clip));
        }
        self.with_deck(|d, state| {
            anyhow::ensure!(matches!(state, State::Idle | State::Speaking), "đang thu âm, không đọc được");
            if let Some(c) = &d.clip {
                if c.ended() && d.frame >= c.frames() {
                    d.frame = 0; // đã nghe hết thì nghe lại từ đầu
                }
                d.playing = true;
            }
            Ok(())
        })
    }
    pub fn toggle_pause(&self) -> Result<()> {
        if self.state() == State::Speaking {
            self.stop_speak();
            return Ok(());
        }
        self.resume()
    }
    pub fn seek(&self, to: impl FnOnce(i64) -> i64) {
        self.with_deck(|d, _| {
            if let Some(c) = &d.clip {
                let from = d.frame;
                let ms = to((from as u64 * FRAME_MS) as i64).max(0) as u64;
                d.frame = ((ms / FRAME_MS) as usize).min(c.frames());
                log!("tua bản {}: {} → {} ms", c.id, from as u64 * FRAME_MS, d.frame as u64 * FRAME_MS);
            }
        });
    }

    pub fn history(&self) -> (Vec<HistoryItem>, u64) {
        let h = self.history.lock().unwrap();
        (h.list(), h.bytes())
    }
    /// `None` là xóa hết.
    pub fn delete_history(&self, id: Option<u64>) {
        // Đánh dấu trước khi khóa `history`: `keep` xem dấu này trong lúc giữ khóa đó,
        // nên bản đang tạo dở không thể tự lưu lại sau khi bị xóa.
        for c in self.live.lock().unwrap().iter().filter_map(Weak::upgrade).filter(|c| id.is_none_or(|i| i == c.id)) {
            c.forget();
        }
        self.with_deck(|d, _| {
            if d.clip.take_if(|c| id.is_none_or(|i| i == c.id)).is_some() {
                (d.playing, d.frame) = (false, 0);
            }
        });
        let mut h = self.history.lock().unwrap();
        match id {
            Some(i) => h.delete(i),
            None => h.clear(),
        }
        drop(h);
        self.edit(|s| s.history_rev += 1);
    }
    fn keep(&self, c: &Clip) {
        if !self.config().history {
            return;
        }
        let mut h = self.history.lock().unwrap();
        if c.forgotten() {
            return;
        }
        let r = h.save(c);
        drop(h);
        if let Err(e) = r {
            log!("{e:#}");
            self.edit(|s| s.last_error = format!("{e:#}"));
        }
        self.edit(|s| s.history_rev += 1);
    }

    /// Lấy frame của bản đang mở, giải nén, đổi tốc độ, đưa ra loa.
    fn play_loop(&self) {
        let mut dec = Decoder::new().expect("bộ giải mã Opus");
        let mut st = Stretch::new(1.0);
        let mut out = vec![];
        let mut now = 0;
        loop {
            let (clip, frame, epoch) = {
                let mut d = self.deck.lock().unwrap();
                loop {
                    if let (true, Some(c)) = (d.playing, &d.clip) {
                        break (c.clone(), d.frame, self.epoch.load(SeqCst));
                    }
                    d = self.deck_changed.wait(d).unwrap();
                }
            };
            if epoch != now {
                now = epoch;
                st = Stretch::new(1.0);
                self.audio.begin();
            }
            st.set_speed(self.config().speed);
            let cancelled = || self.epoch.load(SeqCst) != epoch;
            out.clear();
            let ended = clip.ended(); // hỏi trước khi lấy frame, để không bỏ sót frame cuối
            let end = match dec.frame(&clip, frame) {
                Ok(Some(pcm)) => {
                    st.push(pcm, &mut out);
                    false
                }
                Ok(None) if !ended => {
                    thread::sleep(Duration::from_millis(3)); // model chưa tạo kịp
                    continue;
                }
                Ok(None) => {
                    st.finish(&mut out);
                    true
                }
                Err(e) => {
                    self.stop_speak();
                    self.fail("Không phát được", &e);
                    continue;
                }
            };
            let mut r = self.audio.push(&out, &cancelled);
            if end && r == Push::Done {
                r = self.audio.drain(&cancelled);
            }
            if r == Push::Stalled {
                self.stop_speak();
                self.fail("Không phát được", &anyhow::anyhow!("không có loa nào đang nhận audio"));
                continue;
            }
            let mut d = self.deck.lock().unwrap();
            if cancelled() {
                continue;
            }
            if let (Some(t0), Some(a)) = (d.t0, self.audio.first_sample_at()) {
                d.t0 = None;
                log!("có tiếng sau {} ms", a.saturating_duration_since(t0).as_millis());
                self.edit(|s| s.tts_first_audio_ms = Some(a.saturating_duration_since(t0).as_millis() as u32));
            }
            if end {
                log!("đã phát hết bản {}", clip.id);
                d.playing = false;
                self.edit(|s| if s.state == State::Speaking { s.state = State::Idle });
            } else {
                d.frame = frame + 1;
                if d.sent.is_empty() {
                    d.sent.push_back((0, frame));
                }
                d.sent.push_back((self.audio.pushed(), frame + 1));
                let gone = self.audio.gone();
                while d.sent.get(1).is_some_and(|x| x.0 <= gone) {
                    d.sent.pop_front();
                }
            }
        }
    }

    /// Tạo audio cho bản đang mở, từng đoạn một. Dừng ở ranh giới đoạn khi người dùng tạm dừng.
    fn speak_loop(&self, rx: Receiver<Speak>) {
        let mut engine: Option<Tts> = None;
        let mut threads = 0;
        self.load_tts(&mut engine, &mut threads);
        let mut enc = Encoder::new().expect("bộ nén Opus");
        let mut job: Option<Arc<Clip>> = None;
        let mut saved = 0;
        loop {
            // Đang mở bản khác thì bỏ việc này, nhưng giữ lại phần đã tạo.
            if let Some(c) = job.take_if(|c| !self.on_deck(c)) {
                self.keep(&c);
            }
            let wait = job.as_ref().map(|c| {
                let d = self.deck.lock().unwrap();
                let far = c.frames().saturating_sub(d.frame) as u64 * FRAME_MS > SYNTH_AHEAD.as_millis() as u64;
                (d.playing, far)
            });
            let msg = match wait {
                Some((true, false)) => rx.try_recv().ok(),
                Some((true, true)) => match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(m) => Some(m),
                    Err(_) => continue,
                },
                _ => {
                    if let Some(c) = job.as_ref().filter(|c| c.chunks_done() > saved) {
                        saved = c.chunks_done();
                        self.keep(c);
                    }
                    match rx.recv() {
                        Ok(m) => Some(m),
                        Err(_) => return,
                    }
                }
            };
            match msg {
                Some(Speak::Reload) => self.load_tts(&mut engine, &mut threads),
                Some(Speak::Wake) => {}
                Some(Speak::Job(c)) => {
                    if job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &c)) {
                        continue;
                    }
                    saved = c.chunks_done();
                    if let Some(old) = job.replace(c) {
                        self.keep(&old);
                    }
                }
                None => {
                    let Some(c) = &job else { continue };
                    let r = match &mut engine {
                        Some(t) => self.speak_chunk(t, &mut enc, c),
                        None => Err(anyhow::anyhow!("model đọc chưa sẵn sàng")),
                    };
                    if let Err(e) = &r {
                        c.rollback();
                        c.end();
                        self.fail("Không đọc được", e);
                    }
                    if r.is_err() || c.complete() {
                        self.keep(c);
                        job = None;
                    }
                }
            }
        }
    }
    fn on_deck(&self, c: &Arc<Clip>) -> bool {
        self.deck.lock().unwrap().clip.as_ref().is_some_and(|d| Arc::ptr_eq(d, c))
    }
    fn speak_chunk(&self, tts: &mut Tts, enc: &mut Encoder, c: &Arc<Clip>) -> Result<()> {
        let Some(text) = c.next_chunk() else { return Ok(()) };
        let t0 = Instant::now();
        tts.set_voice(&c.voice)?;
        enc.reset()?;
        let mut bad = None;
        let mut stopped = false;
        tts.speak(&text, &mut |pcm| {
            bad = enc.push(c, pcm).err();
            stopped = !self.on_deck(c);
            if stopped || bad.is_some() { Flow::Stop } else { Flow::Continue }
        })?;
        if let Some(e) = bad {
            return Err(e);
        }
        if stopped {
            c.rollback();
            return Ok(());
        }
        enc.finish_chunk(c)?;
        c.chunk_finished();
        log!("bản {}: xong đoạn {}, có {} ms audio, tạo trong {} ms", c.id, c.chunks_done(), c.ready_ms(), t0.elapsed().as_millis());
        Ok(())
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
                    log!("đã nạp model đọc");
                })
            }
        };
        let v = voices(&self.models.join("zerotts/voices"));
        self.edit(|s| {
            s.tts_ready = engine.is_some();
            s.voices = v;
        });
        if let Err(e) = r {
            self.fail("Không nạp được model đọc", &e);
        }
    }

    // ---- nhập giọng nói ----
    pub fn set_repeat_delay(&self, d: Duration) {
        self.ptt.lock().unwrap().set_delay(d);
    }
    pub fn dictate_pressed(&self) {
        self.dictate(|p, t| p.pressed(t));
    }
    pub fn dictate_released(&self) {
        self.dictate(|p, t| p.released(t));
    }
    pub fn toggle_dictate(&self) {
        self.dictate(|p, t| {
            let a = p.pressed(t);
            p.released(t);
            a
        });
    }
    /// Trả `true` nếu còn phải theo dõi việc giữ phím.
    pub fn dictate_tick(&self) -> bool {
        self.dictate(|p, t| p.tick(t));
        self.ptt.lock().unwrap().held()
    }

    /// Giữ khóa `ptt` đến khi gửi lệnh xong, để `Start` và `Stop` luôn tới đúng thứ tự.
    fn dictate(&self, f: impl FnOnce(&mut PushToTalk, Duration) -> Option<Action>) {
        let mut p = self.ptt.lock().unwrap();
        let r = match f(&mut p, self.born.elapsed()) {
            Some(Action::Start) if self.takes.load(SeqCst) >= MAX_TAKES => {
                log!("bỏ qua lệnh nói: còn {MAX_TAKES} câu chưa nhận dạng xong");
                p.reset();
                return;
            }
            Some(Action::Start) => self.start_recording().inspect_err(|_| p.reset()),
            Some(Action::Stop) => {
                let _ = self.dict_tx.send(Dictate::Stop(Instant::now()));
                Ok(())
            }
            Some(Action::StopWhenQuiet) => {
                let _ = self.dict_tx.send(Dictate::StopWhenQuiet);
                Ok(())
            }
            None => Ok(()),
        };
        drop(p);
        if let Err(e) = r {
            self.fail("Không nhập được giọng nói", &e);
        }
    }

    /// Mở mic ngay tại đây, không chờ câu trước nhận dạng xong, nên không mất đầu câu.
    fn start_recording(&self) -> Result<()> {
        let (ready, pinned) = self.edit(|s| (s.stt_ready, s.config.pinned_mic.clone()));
        if !ready {
            anyhow::bail!("model nhận dạng chưa sẵn sàng, hãy thử lại sau vài giây");
        }
        let mic = self.mics.lock().unwrap().choose(&pinned, unix()).context("không có mic nào đang kết nối")?;
        log!("thu âm: mic {} ({:?})", mic.id, mic.kind);
        self.set_recording(true);
        let rec = self.audio.record(&mic.id);
        let _ = self.dict_tx.send(Dictate::Start { mic, rec, at: Instant::now() });
        Ok(())
    }

    /// Loa im thì mic mới sạch. Đổi trạng thái trong lúc giữ khóa trình phát, nên không bản nào
    /// kịp phát chen vào.
    fn set_recording(&self, new: bool) {
        self.with_deck(|d, _| {
            d.playing = false;
            self.edit(|s| {
                self.takes.fetch_add(new as usize, SeqCst);
                s.state = State::Recording
            });
        });
    }

    pub fn copy_last(&self) {
        let _ = self.dict_tx.send(Dictate::CopyLast);
    }

    fn dictate_loop(&self, rx: Receiver<Dictate>) {
        let mut ins = Inserter::new().map_err(|e| log!("{e:#}")).ok();
        let mut engine = None;
        let mut last = String::new();
        self.load_stt(&mut engine);
        while let Ok(c) = rx.recv() {
            match c {
                Dictate::Reload => self.load_stt(&mut engine),
                Dictate::Stop(_) | Dictate::StopWhenQuiet => {}
                Dictate::CopyLast => self.copy(&mut ins, &last),
                Dictate::Start { mic, rec, at } => {
                    let mut reload = false;
                    let r = self.dictate_one(&rx, &mic, &rec, at, &mut engine, &mut ins, &mut last, &mut reload);
                    self.audio.stop_record(&rec);
                    // Người dùng có thể đã bắt đầu câu sau trong lúc câu này còn nhận dạng.
                    self.edit(|s| s.state = if self.takes.fetch_sub(1, SeqCst) > 1 { State::Recording } else { State::Idle });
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
    fn copy(&self, ins: &mut Option<Inserter>, last: &str) {
        if let (false, Some(i)) = (last.is_empty(), ins)
            && let Err(e) = i.copy(last)
        {
            self.fail("Không chép được", &e);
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
            Ok(s) => {
                log!("đã nạp model nhận dạng: {}", s.backend);
                *engine = Some(s)
            }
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
        self.set_recording(false);
        let mut pcm: Vec<f32> = Vec::with_capacity(REC_RATE as usize * 10);
        let mut stop_at: Option<Instant> = None;
        let mut unsure: Option<Instant> = None;
        let mut heard = false;
        let mut lost = false;
        let mut awake: Option<Instant> = None;
        loop {
            // Sau `Stop` thì không đọc lệnh nữa: lệnh kế tiếp thuộc về câu sau.
            if stop_at.is_none() {
                match rx.try_recv() {
                    Ok(Dictate::Stop(t)) => stop_at = Some(t),
                    Ok(Dictate::StopWhenQuiet) => unsure = Some(Instant::now()),
                    Ok(Dictate::Reload) => *reload = true,
                    Ok(Dictate::CopyLast) => self.copy(ins, last),
                    _ => {}
                }
            }
            // Audio vẫn vào hàng chờ trong lúc này, nên không mất mẫu nào.
            if stop_at.is_none() && awake.is_none_or(|t| t.elapsed() > Duration::from_millis(700)) {
                stt.keep_awake();
                awake = Some(Instant::now());
            }
            if stop_at.is_none() && started.elapsed() > MAX_RECORD {
                self.ptt.lock().unwrap().reset();
                notify::show("Đã dừng thu âm", "Mỗi lần nói tối đa 60 giây.");
                stop_at = Some(Instant::now());
            }
            if stop_at.is_none() && unsure.is_some_and(|t| t.elapsed() > UNSURE_MAX || stt::quiet_ms(&pcm) >= QUIET_MS) {
                log!("phím nói ngừng lặp và đã im lặng: dừng thu");
                self.ptt.lock().unwrap().reset();
                stop_at = Some(Instant::now());
                break; // phần đuôi câu đã nằm trong đoạn im lặng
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
        log!("thu xong: {} ms audio, có tín hiệu = {heard}, mic rút = {lost}", pcm.len() * 1000 / REC_RATE as usize);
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
            log!("không có tiếng nói");
            return Ok(());
        }
        self.mics.lock().unwrap().used(&mic.id, unix());
        self.edit(|s| if self.takes.load(SeqCst) == 1 { s.state = State::Transcribing });
        let text = stt.run(&pcm, &cfg.stt_language)?;
        log!("nhận dạng: {} ký tự, {} ms sau khi dừng", text.chars().count(), stopped.elapsed().as_millis());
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
        // Không có loa thì bỏ tiếng báo, không bắt việc thu âm phải chờ.
        let t = Instant::now();
        self.audio.push(&x, &|| t.elapsed() > Duration::from_millis(100));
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
