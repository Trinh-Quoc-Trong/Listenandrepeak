//! Một luồng PipeWire: phát, thu, và theo dõi mic cắm/rút.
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
/// 20 s audio chờ phát: đủ để model chạy trước, không giữ quá nhiều RAM.
const RING: usize = PLAY_RATE as usize * 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

enum Cmd {
    Play(bool),
    Record(Option<(String, mpsc::Sender<Vec<f32>>)>),
}

struct Shared {
    /// Tổng số mẫu đã đưa vào hàng chờ.
    pushed: AtomicU64,
    /// Mọi mẫu có số thứ tự nhỏ hơn mốc này phải bị bỏ.
    drop_to: AtomicU64,
    /// Số mẫu thật đã phát kể từ lần `begin` gần nhất.
    played: AtomicU64,
    first: Mutex<Option<Instant>>,
    last_active: Mutex<Instant>,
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
            eprintln!("luồng PipeWire đã dừng");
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

    /// Đưa mẫu vào hàng chờ. Trả `false` nếu `cancelled` thành đúng.
    pub fn push(&self, mut pcm: &[f32], cancelled: &dyn Fn() -> bool) -> bool {
        while !pcm.is_empty() {
            if cancelled() {
                return false;
            }
            let mut p = self.prod.lock().unwrap();
            let n = p.slots().min(pcm.len());
            if n == 0 {
                drop(p);
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            for &x in &pcm[..n] {
                let _ = p.push(x);
            }
            self.shared.pushed.fetch_add(n as u64, SeqCst);
            *self.shared.last_active.lock().unwrap() = Instant::now();
            pcm = &pcm[n..];
        }
        !cancelled()
    }

    /// Chờ phát hết hàng chờ.
    pub fn drain(&self, cancelled: &dyn Fn() -> bool) {
        loop {
            let empty = {
                let p = self.prod.lock().unwrap();
                p.slots() == p.buffer().capacity()
            };
            if empty || cancelled() {
                return;
            }
            *self.shared.last_active.lock().unwrap() = Instant::now();
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Bỏ ngay mọi mẫu chưa phát.
    pub fn flush(&self) {
        let _p = self.prod.lock().unwrap();
        self.shared.drop_to.store(self.shared.pushed.load(SeqCst), SeqCst);
    }

    pub fn first_sample_at(&self) -> Option<Instant> {
        *self.shared.first.lock().unwrap()
    }

    pub fn record(&self, source: &str) -> mpsc::Receiver<Vec<f32>> {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(Cmd::Record(Some((source.to_owned(), tx))));
        rx
    }
    pub fn stop_record(&self) {
        let _ = self.tx.send(Cmd::Record(None));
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
                    eprintln!("PipeWire báo lỗi {res}: {msg}");
                    ml.quit();
                }
            })
            .register()
    };

    let play = pw::stream::StreamRc::new(core.clone(), "Listenandrepeak", properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Playback",
        *pw::keys::MEDIA_ROLE => "Accessibility",
        *pw::keys::NODE_LATENCY => "480/48000",
        *pw::keys::APP_NAME => "Listenandrepeak",
    })?;
    let s = shared.clone();
    let mut popped = 0u64;
    let _play_l = play
        .add_local_listener::<()>()
        .process(move |st, _| {
            let Some(mut b) = st.dequeue_buffer() else { return };
            let want = b.requested() as usize;
            let Some(d) = b.datas_mut().first_mut() else { return };
            let mut n = 0;
            if let Some(out) = d.data() {
                let stale = s.drop_to.load(SeqCst).saturating_sub(popped) as usize;
                if stale > 0 && let Ok(c) = cons.read_chunk(stale.min(cons.slots())) {
                    popped += c.len() as u64;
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
                popped += real;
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

    // Danh sách mic.
    let registry = core.get_registry_rc()?;
    let found: Rc<RefCell<HashMap<u32, Source>>> = Rc::default();
    let on = Rc::new(on_sources);
    let publish = {
        let (found, on) = (found.clone(), on.clone());
        Rc::new(move || on(found.borrow().values().cloned().collect()))
    };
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
            if f2.borrow_mut().remove(&id).is_some() {
                p2();
            }
        })
        .register();

    // Chỉ mở stream thu khi người dùng nói, để biểu báo mic của hệ thống đúng sự thật.
    type Rec = (pw::stream::StreamRc, pw::stream::StreamListener<mpsc::Sender<Vec<f32>>>);
    let rec: Rc<RefCell<Option<Rec>>> = Rc::default();
    let (c2, play2) = (core.clone(), play.clone());
    let _rx = rx.attach(ml.loop_(), move |c| match c {
        Cmd::Play(on) => {
            let _ = play2.set_active(on);
        }
        Cmd::Record(None) => {
            if let Some((s, l)) = rec.borrow_mut().take() {
                drop(l);
                let _ = s.disconnect();
            }
        }
        Cmd::Record(Some((target, tx))) => match open_capture(&c2, &target, tx) {
            Ok(r) => *rec.borrow_mut() = Some(r),
            Err(e) => eprintln!("không mở được mic: {e:#}"),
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

fn open_capture(
    core: &pw::core::CoreRc,
    target: &str,
    tx: mpsc::Sender<Vec<f32>>,
) -> Result<(pw::stream::StreamRc, pw::stream::StreamListener<mpsc::Sender<Vec<f32>>>)> {
    let st = pw::stream::StreamRc::new(core.clone(), "Listenandrepeak (thu âm)", properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Communication",
        *pw::keys::NODE_LATENCY => "320/16000",
        *pw::keys::APP_NAME => "Listenandrepeak",
        "target.object" => target,
        // Rút mic giữa chừng thì dừng, không tự nhảy sang nguồn khác (có thể là tiếng loa).
        "node.dont-reconnect" => "true",
    })?;
    let l = st
        .add_local_listener_with_user_data(tx)
        .process(|st, tx| {
            let Some(mut b) = st.dequeue_buffer() else { return };
            let Some(d) = b.datas_mut().first_mut() else { return };
            let (off, n) = (d.chunk().offset() as usize, d.chunk().size() as usize);
            if let Some(raw) = d.data().and_then(|r| r.get(off..off + n)) {
                let _ = tx.send(raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect());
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
