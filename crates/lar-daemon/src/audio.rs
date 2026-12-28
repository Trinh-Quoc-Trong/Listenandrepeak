//! Một luồng âm thanh: phát, thu, và theo dõi mic cắm/rút.
//!
//! Dùng `libpulse` vì mọi bản Ubuntu đều nhận nó: PulseAudio thật ở 22.04, `pipewire-pulse` từ 22.10.
use lar_core::log;
use anyhow::{Context, Result};
use lar_core::mic::Kind;
use libpulse_binding as pulse;
use pulse::{
    callbacks::ListResult,
    context::{Context as Server, FlagSet as ConnectFlags, State, subscribe::{Facility, InterestMaskSet, Operation as Change}},
    def::BufferAttr,
    mainloop::{api::Mainloop as _, events::io::FlagSet as IoFlags, standard::Mainloop},
    proplist::{Proplist, properties as prop},
    sample::{Format, Spec},
    stream::{FlagSet as StreamFlags, PeekResult, SeekMode, State as StreamState, Stream},
    time::MicroSeconds,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub const PLAY_RATE: u32 = 48_000;
pub const REC_RATE: u32 = 16_000;
const RING: usize = PLAY_RATE as usize * 2;
/// Chỉ đưa trước 0,5 s vào hàng chờ: đủ để không vấp khi máy bận, và đổi tốc độ có tác dụng ngay.
const AHEAD: usize = PLAY_RATE as usize / 2;
/// Loa Bluetooth có thể mất 1–2 s để thức dậy; lâu hơn mức này là không có loa nào nhận audio.
const STALL: Duration = Duration::from_secs(5);
/// Lượng audio nằm ở máy chủ âm thanh. Càng ít thì bấm dừng càng im ngay. Máy nào không theo kịp
/// thì app tự tăng dần đến mức tối đa.
const SERVER_MS: u32 = 30;
const SERVER_MAX_MS: u32 = 120;
/// Lượng tối thiểu để bắt đầu phát.
const START_MS: u32 = 10;
/// Cỡ mỗi khúc audio nhận từ mic.
const MIC_MS: u32 = 10;
const IDLE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

/// Một khúc audio thu được, kèm lúc nhận.
pub type Chunk = (Instant, Vec<f32>);

/// Một lần thu. Kênh `rx` đóng khi mic bị rút hoặc không mở được.
pub struct Recording {
    id: u64,
    pub rx: mpsc::Receiver<Chunk>,
}

enum Cmd {
    Play(bool),
    Record { id: u64, target: String, tx: mpsc::Sender<Chunk> },
    StopRecord(u64),
}

struct Shared {
    /// Tổng số mẫu đã đưa vào hàng chờ, và đã lấy ra.
    pushed: AtomicU64,
    popped: AtomicU64,
    /// Mọi mẫu có số thứ tự nhỏ hơn mốc này phải bị bỏ.
    drop_to: AtomicU64,
    /// Số mẫu thật đã phát kể từ lần `begin` gần nhất.
    played: AtomicU64,
    first: Mutex<Option<Instant>>,
    last_active: Mutex<Instant>,
    /// Loa đang chờ mẫu mà hàng chờ rỗng: có mẫu mới thì phải đánh thức luồng âm thanh.
    hungry: AtomicBool,
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Push {
    Done,
    Cancelled,
    /// Không có loa nào lấy audio.
    Stalled,
}

pub struct Audio {
    tx: mpsc::Sender<Cmd>,
    /// Ghi một byte để đánh thức luồng âm thanh.
    bell: UnixStream,
    prod: Mutex<rtrb::Producer<f32>>,
    shared: Arc<Shared>,
}

impl Audio {
    /// `on_sources` được gọi mỗi khi danh sách mic đổi.
    pub fn start(on_sources: impl Fn(Vec<Source>) + 'static + Send) -> Result<Arc<Audio>> {
        let (prod, cons) = rtrb::RingBuffer::new(RING);
        let (tx, rx) = mpsc::channel();
        let (bell, ring) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        ring.set_nonblocking(true)?;
        let shared = Arc::new(Shared {
            pushed: 0.into(),
            popped: 0.into(),
            drop_to: 0.into(),
            played: 0.into(),
            first: Mutex::new(None),
            last_active: Mutex::new(Instant::now()),
            hungry: false.into(),
        });
        let (s, (ready_tx, ready_rx)) = (shared.clone(), mpsc::channel());
        thread::Builder::new().name("audio".into()).spawn(move || {
            if let Err(e) = run(rx, ring, cons, s, on_sources, &ready_tx) {
                let _ = ready_tx.send(Err(e));
            }
            // Mất kết nối với máy chủ âm thanh: thoát để systemd khởi động lại daemon.
            log!("luồng âm thanh đã dừng");
            std::process::exit(1);
        })?;
        ready_rx.recv_timeout(Duration::from_secs(5)).context("máy chủ âm thanh không phản hồi")??;
        Ok(Arc::new(Audio { tx, bell, prod: Mutex::new(prod), shared }))
    }
    fn wake(&self) {
        let _ = (&self.bell).write(&[1]); // đầy thì luồng kia đã có việc để thức dậy
    }
    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
        self.wake();
    }

    /// Chuẩn bị cho một lượt phát mới.
    pub fn begin(&self) {
        *self.shared.last_active.lock().unwrap() = Instant::now();
        self.shared.played.store(0, SeqCst);
        *self.shared.first.lock().unwrap() = None;
        self.send(Cmd::Play(true));
    }

    /// Tổng số mẫu đã đưa vào từ lúc khởi động.
    pub fn pushed(&self) -> u64 {
        self.shared.pushed.load(SeqCst)
    }
    /// Tổng số mẫu đã phát hoặc đã bỏ.
    pub fn gone(&self) -> u64 {
        self.shared.popped.load(SeqCst).max(self.shared.drop_to.load(SeqCst))
    }
    /// Số mẫu đã đưa vào mà chưa phát.
    fn ahead(&self) -> usize {
        self.pushed().saturating_sub(self.gone()) as usize
    }

    /// Chờ đến khi hàng chờ còn dưới `below` mẫu.
    fn wait_below(&self, below: usize, cancelled: &dyn Fn() -> bool) -> Push {
        let (mut last, mut since) = (self.shared.popped.load(SeqCst), Instant::now());
        while self.ahead() >= below {
            if cancelled() {
                return Push::Cancelled;
            }
            let now = self.shared.popped.load(SeqCst);
            if now != last {
                (last, since) = (now, Instant::now());
            } else if since.elapsed() > STALL {
                return Push::Stalled;
            }
            *self.shared.last_active.lock().unwrap() = Instant::now();
            thread::sleep(Duration::from_millis(5));
        }
        Push::Done
    }

    /// Đưa mẫu vào hàng chờ.
    pub fn push(&self, mut pcm: &[f32], cancelled: &dyn Fn() -> bool) -> Push {
        // Hàng chờ đầy mẫu đã bị bỏ mà không ai lấy ra: cũng là không có loa.
        let mut stuck: Option<(u64, Instant)> = None;
        while !pcm.is_empty() {
            let r = self.wait_below(AHEAD, cancelled);
            if r != Push::Done {
                return r;
            }
            let mut p = self.prod.lock().unwrap();
            // Kiểm tra trong lúc giữ khóa: `flush` của người bấm dừng cũng cần khóa này,
            // nên không mẫu nào lọt vào sau khi đã dừng.
            if cancelled() {
                return Push::Cancelled;
            }
            let n = p.slots().min(pcm.len());
            for &x in &pcm[..n] {
                let _ = p.push(x);
            }
            self.shared.pushed.fetch_add(n as u64, SeqCst);
            drop(p);
            if n > 0 && self.shared.hungry.swap(false, SeqCst) {
                self.wake();
            }
            let last = std::mem::replace(&mut *self.shared.last_active.lock().unwrap(), Instant::now());
            if last.elapsed() > Duration::from_secs(1) {
                self.send(Cmd::Play(true)); // stream có thể đã bị tắt vì rảnh
            }
            if n == 0 {
                let popped = self.shared.popped.load(SeqCst);
                match stuck {
                    Some((p, t)) if p == popped && t.elapsed() > STALL => return Push::Stalled,
                    Some((p, _)) if p == popped => {}
                    _ => stuck = Some((popped, Instant::now())),
                }
                thread::sleep(Duration::from_millis(5));
            } else {
                stuck = None;
            }
            pcm = &pcm[n..];
        }
        Push::Done
    }

    /// Chờ phát hết hàng chờ.
    pub fn drain(&self, cancelled: &dyn Fn() -> bool) -> Push {
        self.wait_below(1, cancelled)
    }

    /// Bỏ ngay mọi mẫu chưa phát.
    pub fn flush(&self) {
        let _p = self.prod.lock().unwrap();
        self.shared.drop_to.store(self.shared.pushed.load(SeqCst), SeqCst);
    }

    pub fn first_sample_at(&self) -> Option<Instant> {
        *self.shared.first.lock().unwrap()
    }

    pub fn record(&self, source: &str) -> Recording {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (tx, rx) = mpsc::channel();
        let id = NEXT.fetch_add(1, Relaxed);
        self.send(Cmd::Record { id, target: source.to_owned(), tx });
        Recording { id, rx }
    }
    pub fn stop_record(&self, r: &Recording) {
        self.send(Cmd::StopRecord(r.id));
    }
}

fn kind_of(name: &str, api: &str, bus: &str) -> Kind {
    if name.starts_with("bluez") || api == "bluez5" {
        Kind::Bluetooth
    } else if bus == "usb" || name.contains(".usb-") {
        Kind::Usb
    } else if name.contains(".pci-") || name.contains(".platform-") || bus == "pci" {
        Kind::Builtin
    } else {
        Kind::Unknown
    }
}

fn spec(rate: u32) -> Spec {
    Spec { format: Format::F32le, channels: 1, rate }
}
const fn bytes(rate: u32, ms: u32) -> u32 {
    rate / 1000 * ms * 4
}

/// Đưa mẫu từ hàng chờ sang máy chủ, chỉ vừa đủ phần nó đang cần.
fn feed(play: &mut Stream, cons: &mut rtrb::Consumer<f32>, s: &Shared) -> Result<()> {
    loop {
        let stale = s.drop_to.load(SeqCst).saturating_sub(s.popped.load(Relaxed)) as usize;
        if stale > 0 && let Ok(c) = cons.read_chunk(stale.min(cons.slots())) {
            s.popped.fetch_add(c.len() as u64, SeqCst);
            c.commit_all();
        }
        let want = play.writable_size().unwrap_or(0) / 4;
        if want == 0 {
            return Ok(());
        }
        let n = want.min(cons.slots());
        if n == 0 {
            // Báo "đang chờ" rồi xem lại một lần, để không lỡ mẫu vừa được đưa vào giữa chừng.
            if s.hungry.swap(true, SeqCst) || cons.slots() == 0 {
                return Ok(());
            }
            continue;
        }
        let Ok(c) = cons.read_chunk(n) else { return Ok(()) };
        let (a, b) = c.as_slices();
        let raw: Vec<u8> = a.iter().chain(b).flat_map(|x| x.to_le_bytes()).collect();
        play.write_copy(&raw, 0, SeekMode::Relative).context("không ghi được ra loa")?;
        c.commit_all();
        s.popped.fetch_add(n as u64, SeqCst);
        if s.played.fetch_add(n as u64, Relaxed) == 0 {
            *s.first.lock().unwrap() = Some(Instant::now());
        }
    }
}

struct Capture {
    source: String,
    stream: Stream,
    tx: mpsc::Sender<Chunk>,
}

impl Capture {
    fn open(server: &mut Server, source: String, tx: mpsc::Sender<Chunk>) -> Result<Capture> {
        let mut stream = Stream::new(server, "Listenandrepeak (thu âm)", &spec(REC_RATE), None).context("không tạo được stream thu")?;
        let attr = BufferAttr { maxlength: u32::MAX, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: bytes(REC_RATE, MIC_MS) };
        // Rút mic giữa chừng thì dừng, không tự nhảy sang nguồn khác (có thể là tiếng loa).
        stream.connect_record(Some(&source), Some(&attr), StreamFlags::ADJUST_LATENCY | StreamFlags::DONT_MOVE)?;
        Ok(Capture { source, stream, tx })
    }
    /// Chuyển mọi audio đang có. Trả về `false` khi mic đã mất.
    fn pump(&mut self) -> bool {
        match self.stream.get_state() {
            StreamState::Ready => {}
            StreamState::Failed | StreamState::Terminated => return false,
            _ => return true,
        }
        while self.stream.readable_size().is_some_and(|n| n > 0) {
            match self.stream.peek() {
                Ok(PeekResult::Data(d)) => {
                    let _ = self.tx.send((Instant::now(), d.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()));
                }
                Ok(PeekResult::Hole(n)) => {
                    let _ = self.tx.send((Instant::now(), vec![0.0; n / 4]));
                }
                Ok(PeekResult::Empty) | Err(_) => return true,
            }
            let _ = self.stream.discard();
        }
        true
    }
    fn close(mut self) {
        let _ = self.stream.disconnect();
    }
}

/// Mọi việc làm trong vòng lặp, sau mỗi lượt xử lý sự kiện. Callback chỉ đặt cờ.
fn run(
    rx: mpsc::Receiver<Cmd>,
    ring: UnixStream,
    mut cons: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    on_sources: impl Fn(Vec<Source>),
    ready: &mpsc::Sender<Result<()>>,
) -> Result<()> {
    let mut ml = Mainloop::new().context("libpulse")?;
    let mut p = Proplist::new().context("libpulse")?;
    let _ = p.set_str(prop::APPLICATION_NAME, "Listenandrepeak");
    let _ = p.set_str(prop::APPLICATION_ID, lar_core::APP_ID);
    let mut server = Server::new_with_proplist(&ml, "Listenandrepeak", &p).context("libpulse")?;
    server.connect(None, ConnectFlags::NOFLAGS, None).context("không nối được máy chủ âm thanh")?;
    loop {
        match server.get_state() {
            State::Ready => break,
            State::Failed | State::Terminated => anyhow::bail!("không nối được máy chủ âm thanh: {}", server.errno()),
            _ => anyhow::ensure!(ml.iterate(true).is_success(), "libpulse dừng"),
        }
    }
    let fd = ring.as_raw_fd();
    let _bell = ml.new_io_event(fd, IoFlags::INPUT, Box::new(move |_, _, _| while matches!((&ring).read(&mut [0; 64]), Ok(1..)) {})).context("libpulse")?;

    // Chỉ dùng biến này khi chạy thử, để không phát ra loa thật.
    let test_sink = std::env::var("LAR_TEST_SINK").ok();
    let mut p = Proplist::new().context("libpulse")?;
    let _ = p.set_str(prop::MEDIA_ROLE, "a11y");
    let play_attr = |ms| {
        let b = |ms| bytes(PLAY_RATE, ms);
        BufferAttr { maxlength: u32::MAX, tlength: b(ms), prebuf: b(START_MS), minreq: b(START_MS), fragsize: u32::MAX }
    };
    let gap = Rc::new(Cell::new(false));
    let g = gap.clone();
    let open_play = move |server: &mut Server, p: &mut Proplist, ms: u32| -> Result<Stream> {
        let mut st = Stream::new_with_proplist(server, "Listenandrepeak", &spec(PLAY_RATE), None, p).context("không tạo được stream phát")?;
        let g = g.clone();
        st.set_underflow_callback(Some(Box::new(move || g.set(true))));
        st.connect_playback(test_sink.as_deref(), Some(&play_attr(ms)), StreamFlags::ADJUST_LATENCY | StreamFlags::START_CORKED, None, None)?;
        Ok(st)
    };
    let mut server_ms = SERVER_MS;
    let mut play = open_play(&mut server, &mut p, server_ms)?;
    let mut playing = false;
    // Trạng thái muốn có, áp dụng khi stream đã sẵn sàng.
    let mut want_play = false;
    let mut retry_at: Option<Instant> = None;

    // Danh sách mic, và có loa thật hay không. PulseAudio thay loa đã rút bằng loa giả `auto_null`.
    let stale = Rc::new(Cell::new(true));
    let no_sink = Rc::new(Cell::new(false));
    let listed: Rc<RefCell<Option<Vec<Source>>>> = Rc::default();
    let mut sources: Vec<Source> = vec![];
    let f = stale.clone();
    server.set_subscribe_callback(Some(Box::new(move |what, change, _| {
        if what == Some(Facility::Server) || change != Some(Change::Changed) {
            f.set(true);
        }
    })));
    server.subscribe(InterestMaskSet::SOURCE | InterestMaskSet::SINK | InterestMaskSet::SERVER, |_| {});

    // Chỉ mở stream thu khi người dùng nói, để biểu báo mic của hệ thống đúng sự thật.
    let mut rec: HashMap<u64, Capture> = HashMap::new();
    let _ = ready.send(Ok(()));
    loop {
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Play(on) => want_play = on,
                Cmd::StopRecord(id) => {
                    if let Some(c) = rec.remove(&id) {
                        c.close();
                    }
                }
                Cmd::Record { id, target, tx } => match Capture::open(&mut server, target, tx) {
                    Ok(c) => drop(rec.insert(id, c)),
                    Err(e) => log!("không mở được mic: {e:#}"),
                },
            }
        }
        if stale.take() {
            let (mut found, out) = (vec![], listed.clone());
            let q = server.introspect();
            q.get_source_info_list(move |r| match r {
                ListResult::Item(s) => {
                    // Chỉ nhận mic thật, không nhận tiếng loa.
                    if let (None, Some(id)) = (s.monitor_of_sink, &s.name) {
                        let get = |k| s.proplist.get_str(k).unwrap_or_default();
                        found.push(Source {
                            id: id.to_string(),
                            name: s.description.as_ref().unwrap_or(id).to_string(),
                            kind: kind_of(id, &get("device.api"), &get("device.bus")),
                        });
                    }
                }
                ListResult::End => *out.borrow_mut() = Some(std::mem::take(&mut found)),
                ListResult::Error => {}
            });
            let f = no_sink.clone();
            q.get_server_info(move |i| f.set(i.default_sink_name.as_deref() == Some("auto_null")));
        }
        if let Some(new) = listed.take() && new != sources {
            sources = new;
            on_sources(sources.clone());
        }
        for (_, c) in rec.extract_if(|_, c| !c.pump() || !sources.iter().any(|s| s.id == c.source)) {
            log!("mic đã mất: {}", c.source);
            c.close(); // đóng kênh để bên thu biết ngay
        }

        match play.get_state() {
            StreamState::Ready => {
                if want_play && shared.last_active.lock().unwrap().elapsed() > IDLE {
                    want_play = false; // loa được nghỉ, app không tốn CPU
                }
                if want_play != playing {
                    playing = want_play;
                    log!("loa: {}", if playing { "mở" } else { "nghỉ" });
                    play.set_corked_state(!playing, None);
                }
                // Loa hết mẫu trong khi hàng chờ vẫn còn: luồng này đến muộn. Hết câu thì hàng chờ rỗng.
                if gap.take() && playing && cons.slots() > PLAY_RATE as usize / 20 && server_ms < SERVER_MAX_MS {
                    server_ms *= 2;
                    log!("tiếng bị ngắt, tăng bộ đệm loa lên {server_ms} ms");
                    play.set_buffer_attr(&play_attr(server_ms), |_| {});
                }
                if playing && !no_sink.get() {
                    feed(&mut play, &mut cons, &shared)?;
                }
            }
            // Loa bị rút mà không có loa thay thế thì máy chủ đóng stream. Mở lại khi cần.
            StreamState::Failed | StreamState::Terminated if want_play && retry_at.is_none_or(|t| t <= Instant::now()) => {
                log!("mở lại loa");
                retry_at = Some(Instant::now() + Duration::from_millis(500));
                playing = false;
                play = open_play(&mut server, &mut p, server_ms)?;
            }
            _ => {}
        }

        ml.prepare(want_play.then_some(MicroSeconds(500_000)))?;
        ml.poll()?;
        ml.dispatch()?;
        if matches!(server.get_state(), State::Failed | State::Terminated) {
            log!("mất kết nối với máy chủ âm thanh: {}", server.errno());
            return Ok(());
        }
    }
}
