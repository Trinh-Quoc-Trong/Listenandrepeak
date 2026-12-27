//! Một luồng PipeWire: phát, thu, và theo dõi mic cắm/rút.
use lar_core::log;
use anyhow::{Context, Result};
use lar_core::mic::Kind;
use pipewire as pw;
use pw::{properties::properties, spa, stream::StreamFlags, types::ObjectType};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::*},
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
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Push {
    Done,
    Cancelled,
    /// Không có loa nào lấy audio.
    Stalled,
}

pub struct Audio {
    tx: pw::channel::Sender<Cmd>,
    prod: Mutex<rtrb::Producer<f32>>,
    shared: Arc<Shared>,
}

impl Audio {
    /// `on_sources` được gọi mỗi khi danh sách mic đổi.
    pub fn start(on_sources: impl Fn(Vec<Source>) + 'static + Send) -> Result<Arc<Audio>> {
        let (prod, cons) = rtrb::RingBuffer::new(RING);
        let (tx, rx) = pw::channel::channel();
        let shared = Arc::new(Shared {
            pushed: 0.into(),
            popped: 0.into(),
            drop_to: 0.into(),
            played: 0.into(),
            first: Mutex::new(None),
            last_active: Mutex::new(Instant::now()),
        });
        let (s, (ready_tx, ready_rx)) = (shared.clone(), mpsc::channel());
        thread::Builder::new().name("pipewire".into()).spawn(move || {
            if let Err(e) = run(rx, cons, s, on_sources, &ready_tx) {
                let _ = ready_tx.send(Err(e));
            }
            // Mất kết nối PipeWire: thoát để systemd khởi động lại daemon.
            log!("luồng PipeWire đã dừng");
            std::process::exit(1);
        })?;
        ready_rx.recv_timeout(Duration::from_secs(5)).context("PipeWire không phản hồi")??;
        Ok(Arc::new(Audio { tx, prod: Mutex::new(prod), shared }))
    }

    /// Chuẩn bị cho một lượt phát mới.
    pub fn begin(&self) {
        *self.shared.last_active.lock().unwrap() = Instant::now();
        self.shared.played.store(0, SeqCst);
        *self.shared.first.lock().unwrap() = None;
        let _ = self.tx.send(Cmd::Play(true));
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
            let last = std::mem::replace(&mut *self.shared.last_active.lock().unwrap(), Instant::now());
            if last.elapsed() > Duration::from_secs(1) {
                let _ = self.tx.send(Cmd::Play(true)); // stream có thể đã bị tắt vì rảnh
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
        let _ = self.tx.send(Cmd::Record { id, target: source.to_owned(), tx });
        Recording { id, rx }
    }
    pub fn stop_record(&self, r: &Recording) {
        let _ = self.tx.send(Cmd::StopRecord(r.id));
    }
}

fn format(rate: u32) -> Vec<u8> {
    let mut i = spa::param::audio::AudioInfoRaw::new();
    i.set_format(spa::param::audio::AudioFormat::F32LE);
    i.set_rate(rate);
    i.set_channels(1);
    let mut pos = [0; spa::param::audio::MAX_CHANNELS];
    pos[0] = spa::sys::SPA_AUDIO_CHANNEL_MONO;
    i.set_position(pos);
    let obj = spa::pod::Value::Object(spa::pod::Object {
        type_: spa::sys::SPA_TYPE_OBJECT_Format,
        id: spa::sys::SPA_PARAM_EnumFormat,
        properties: i.into(),
    });
    spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(vec![]), &obj).expect("định dạng audio hợp lệ").0.into_inner()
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

fn run(
    rx: pw::channel::Receiver<Cmd>,
    mut cons: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    on_sources: impl Fn(Vec<Source>) + 'static,
    ready: &mpsc::Sender<Result<()>>,
) -> Result<()> {
    pw::init();
    let ml = pw::main_loop::MainLoopRc::new(None)?;
    let ctx = pw::context::ContextRc::new(&ml, None)?;
    let core = ctx.connect_rc(None).context("không nối được PipeWire")?;
    let _core_l = {
        let ml = ml.clone();
        core.add_listener_local()
            .error(move |id, _seq, res, msg| {
                if id == 0 {
                    log!("PipeWire báo lỗi {res}: {msg}");
                    // Chỉ -EPIPE là mất kết nối. Rút mic cũng sinh ra lỗi (-ENOENT), không được dừng vì nó.
                    if res == -32 {
                        ml.quit();
                    }
                }
            })
            .register()
    };

    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Playback",
        *pw::keys::MEDIA_ROLE => "Accessibility",
        *pw::keys::NODE_LATENCY => "480/48000",
        *pw::keys::APP_NAME => "Listenandrepeak",
    };
    // Chỉ dùng khi chạy thử, để không phát ra loa thật.
    if let Ok(t) = std::env::var("LAR_TEST_SINK") {
        props.insert("target.object", t);
    }
    let play = pw::stream::StreamRc::new(core.clone(), "Listenandrepeak", props)?;
    let s = shared.clone();
    let _play_l = play
        .add_local_listener::<()>()
        .state_changed(|_, _, old, new| log!("loa: {old:?} → {new:?}"))
        .process(move |st, _| {
            let Some(mut b) = st.dequeue_buffer() else { return };
            let want = b.requested() as usize;
            let Some(d) = b.datas_mut().first_mut() else { return };
            let mut n = 0;
            if let Some(out) = d.data() {
                let stale = s.drop_to.load(SeqCst).saturating_sub(s.popped.load(Relaxed)) as usize;
                if stale > 0 && let Ok(c) = cons.read_chunk(stale.min(cons.slots())) {
                    s.popped.fetch_add(c.len() as u64, SeqCst);
                    c.commit_all();
                }
                let max = out.len() / 4;
                n = if want > 0 { want.min(max) } else { max.min(1024) };
                let mut real = 0u64;
                for f in out[..n * 4].as_chunks_mut::<4>().0 {
                    *f = match cons.pop() {
                        Ok(v) => {
                            real += 1;
                            v
                        }
                        Err(_) => 0.0,
                    }
                    .to_le_bytes();
                }
                s.popped.fetch_add(real, SeqCst);
                // `try_lock`: luồng realtime không được chờ khóa.
                if real > 0 && s.played.fetch_add(real, Relaxed) == 0 && let Ok(mut f) = s.first.try_lock() {
                    *f = Some(Instant::now());
                }
            }
            let c = d.chunk_mut();
            *c.offset_mut() = 0;
            *c.stride_mut() = 4;
            *c.size_mut() = (n * 4) as u32;
        })
        .register()?;
    let fmt = format(PLAY_RATE);
    play.connect(
        spa::utils::Direction::Output,
        None,
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS | StreamFlags::INACTIVE,
        &mut [spa::pod::Pod::from_bytes(&fmt).context("pod")?],
    )?;

    // Chỉ mở stream thu khi người dùng nói, để biểu báo mic của hệ thống đúng sự thật.
    type Rec = (String, pw::stream::StreamRc, pw::stream::StreamListener<Option<mpsc::Sender<Chunk>>>);
    let rec: Rc<RefCell<HashMap<u64, Rec>>> = Rc::default();

    // Danh sách mic.
    let registry = core.get_registry_rc()?;
    let found: Rc<RefCell<HashMap<u32, Source>>> = Rc::default();
    let on = Rc::new(on_sources);
    let publish = {
        let (found, on) = (found.clone(), on.clone());
        Rc::new(move || on(found.borrow().values().cloned().collect()))
    };
    let rec2 = rec.clone();
    let (f1, p1, f2, p2) = (found.clone(), publish.clone(), found, publish.clone());
    let _reg_l = registry
        .add_listener_local()
        .global(move |g| {
            let (ObjectType::Node, Some(p)) = (&g.type_, g.props) else { return };
            // Chỉ nhận mic thật: monitor của loa không có class Audio/Source.
            if !p.get("media.class").unwrap_or("").starts_with("Audio/Source") {
                return;
            }
            let Some(id) = p.get("node.name") else { return };
            if id.ends_with(".monitor") {
                return;
            }
            let get = |k| p.get(k).unwrap_or("");
            let src = Source {
                id: id.to_owned(),
                name: p.get("node.description").or(p.get("node.nick")).unwrap_or(id).to_owned(),
                kind: kind_of(id, get("device.api"), get("device.bus")),
            };
            f1.borrow_mut().insert(g.id, src);
            p1();
        })
        .global_remove(move |id| {
            let gone = f2.borrow_mut().remove(&id);
            if let Some(g) = gone {
                // Mic bị rút: đóng kênh để bên thu biết ngay.
                let dead: Vec<Rec> = rec2.borrow_mut().extract_if(|_, r| r.0 == g.id).map(|x| x.1).collect();
                dead.into_iter().for_each(close_capture);
                p2();
            }
        })
        .register();

    let (c2, play2) = (core.clone(), play.clone());
    let _rx = rx.attach(ml.loop_(), move |c| match c {
        Cmd::Play(on) => {
            let _ = play2.set_active(on);
        }
        Cmd::StopRecord(id) => {
            let r = rec.borrow_mut().remove(&id);
            r.into_iter().for_each(close_capture);
        }
        Cmd::Record { id, target, tx } => match open_capture(&c2, &target, tx) {
            Ok((s, l)) => drop(rec.borrow_mut().insert(id, (target, s, l))),
            Err(e) => log!("không mở được mic: {e:#}"),
        },
    });

    // Tắt stream phát khi rảnh 3 s để daemon không tốn CPU và loa được nghỉ.
    let idle = {
        let (play, shared) = (play.clone(), shared.clone());
        ml.loop_().add_timer(move |_| {
            if shared.last_active.lock().unwrap().elapsed() > Duration::from_secs(3) {
                let _ = play.set_active(false);
            }
        })
    };
    idle.update_timer(Some(Duration::from_secs(2)), Some(Duration::from_secs(2))).into_result()?;
    let _ = ready.send(Ok(()));
    ml.run();
    Ok(())
}

fn close_capture<T>((_, s, l): (String, pw::stream::StreamRc, T)) {
    drop(l);
    let _ = s.disconnect();
}

fn open_capture(
    core: &pw::core::CoreRc,
    target: &str,
    tx: mpsc::Sender<Chunk>,
) -> Result<(pw::stream::StreamRc, pw::stream::StreamListener<Option<mpsc::Sender<Chunk>>>)> {
    let st = pw::stream::StreamRc::new(core.clone(), "Listenandrepeak (thu âm)", properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Communication",
        *pw::keys::NODE_LATENCY => "320/16000",
        *pw::keys::APP_NAME => "Listenandrepeak",
        "target.object" => target,
        // Rút mic giữa chừng thì dừng, không tự nhảy sang nguồn khác (có thể là tiếng loa).
        "node.dont-reconnect" => "true",
        "node.dont-fallback" => "true",
    })?;
    let l = st
        .add_local_listener_with_user_data(Some(tx))
        .state_changed(|_, tx, old, new| {
            log!("mic: {old:?} → {new:?}");
            if let pw::stream::StreamState::Error(e) = &new {
                log!("mic báo lỗi: {e}");
            }
            if matches!(new, pw::stream::StreamState::Error(_) | pw::stream::StreamState::Unconnected) {
                *tx = None;
            }
        })
        .process(|st, tx| {
            let Some(mut b) = st.dequeue_buffer() else { return };
            let Some(d) = b.datas_mut().first_mut() else { return };
            let (off, n) = (d.chunk().offset() as usize, d.chunk().size() as usize);
            if let (Some(tx), Some(raw)) = (tx, d.data().and_then(|r| r.get(off..off + n))) {
                let _ = tx.send((Instant::now(), raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()));
            }
        })
        .register()?;
    let fmt = format(REC_RATE);
    st.connect(
        spa::utils::Direction::Input,
        None,
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
        &mut [spa::pod::Pod::from_bytes(&fmt).context("pod")?],
    )?;
    Ok((st, l))
}
