//! Một bản đọc: text và audio đã nén Opus. Cùng một dạng dữ liệu cho lúc đang tạo, lúc phát,
//! lúc tua và lúc lưu ra đĩa, nên bản dài hàng giờ vẫn chỉ tốn vài MB RAM.
use anyhow::{Context, Result, ensure};
use lar_core::text;
use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusReader, OggOpusWriter, OpusDecoder, OpusEncoder, OpusHead, OpusTags, RateControl};
use std::{
    io::{Read, Write},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};

pub const RATE: u32 = 48_000;
/// 20 ms mỗi frame.
pub const FRAME: usize = 960;
pub const FRAME_MS: u64 = 20;
/// Giải mã lại vài frame trước chỗ tua tới, để decoder ổn định rồi mới phát.
const PREROLL: usize = 4;

pub struct Clip {
    pub id: u64,
    pub text: String,
    pub voice: String,
    chunks: Vec<String>,
    inner: Mutex<Inner>,
    /// Người dùng đã xóa bản này: không được lưu lại nữa.
    forgotten: AtomicBool,
}

#[derive(Default)]
struct Inner {
    packets: Vec<Box<[u8]>>,
    /// Số đoạn đã tạo xong, và số frame của các đoạn đó.
    chunks_done: usize,
    solid: usize,
    /// Frame kết thúc của từng đoạn đã xong. Rỗng nếu file lưu từ bản cũ, chưa ghi mốc.
    marks: Vec<usize>,
    /// Không còn frame nào được thêm nữa, kể cả khi bản đọc chưa trọn vẹn vì lỗi.
    ended: bool,
}

impl Clip {
    /// `None` nếu text không có gì để đọc.
    pub fn new(id: u64, text: String, voice: String) -> Option<Clip> {
        let chunks = text::chunks(&text);
        (!chunks.is_empty()).then(|| Clip { id, text, voice, chunks, inner: Mutex::default(), forgotten: false.into() })
    }

    pub fn forget(&self) {
        self.forgotten.store(true, SeqCst);
    }
    pub fn forgotten(&self) -> bool {
        self.forgotten.load(SeqCst)
    }
    pub fn frames(&self) -> usize {
        self.inner.lock().unwrap().packets.len()
    }
    pub fn packet(&self, i: usize) -> Option<Box<[u8]>> {
        self.inner.lock().unwrap().packets.get(i).cloned()
    }
    pub fn ended(&self) -> bool {
        self.inner.lock().unwrap().ended
    }
    pub fn complete(&self) -> bool {
        self.inner.lock().unwrap().chunks_done == self.chunks.len()
    }
    pub fn chunks_done(&self) -> usize {
        self.inner.lock().unwrap().chunks_done
    }
    /// Đoạn kế tiếp cần tạo. Mở lại bản đã kết thúc vì lỗi để thử lại.
    pub fn next_chunk(&self) -> Option<String> {
        let mut i = self.inner.lock().unwrap();
        let c = self.chunks.get(i.chunks_done).cloned();
        i.ended = c.is_none();
        c
    }
    fn add(&self, p: &[u8]) {
        self.inner.lock().unwrap().packets.push(p.into());
    }
    pub fn chunk_finished(&self) {
        let mut i = self.inner.lock().unwrap();
        i.solid = i.packets.len();
        if i.marks.len() == i.chunks_done {
            let n = i.solid;
            i.marks.push(n);
        }
        i.chunks_done += 1;
        i.ended = i.chunks_done == self.chunks.len();
    }
    /// Bỏ phần của đoạn đang tạo dở.
    pub fn rollback(&self) {
        let mut i = self.inner.lock().unwrap();
        let n = i.solid;
        i.packets.truncate(n);
    }
    pub fn end(&self) {
        self.inner.lock().unwrap().ended = true;
    }

    pub fn ready_ms(&self) -> u64 {
        self.frames() as u64 * FRAME_MS
    }
    /// Độ dài cả bản, và chỗ kết thúc của từng đoạn, tính bằng ms.
    /// Đoạn chưa tạo xong thì ước lượng theo số ký tự. Không có mốc thì danh sách rỗng.
    pub fn timeline(&self) -> (u64, Vec<u64>) {
        let i = self.inner.lock().unwrap();
        let ready = i.packets.len() as u64 * FRAME_MS;
        let known = i.marks.len() == i.chunks_done;
        let mut ends: Vec<u64> = i.marks.iter().map(|f| *f as u64 * FRAME_MS).collect();
        let mut total = ready;
        if !i.ended {
            let len = |c: &[String]| c.iter().map(|s| s.chars().count()).sum::<usize>();
            let solid = i.solid as u64 * FRAME_MS;
            let done = len(&self.chunks[..i.chunks_done]);
            let per_char = if done > 0 { solid as f64 / done as f64 } else { 70.0 };
            let mut chars = 0;
            for c in &self.chunks[i.chunks_done..] {
                chars += c.chars().count();
                total = ready.max(solid + (chars as f64 * per_char) as u64);
                ends.push(total);
            }
        }
        (total, if known { ends } else { vec![] })
    }
    pub fn marks(&self) -> Vec<usize> {
        self.inner.lock().unwrap().marks.clone()
    }

    /// Ghi thành file Ogg Opus chuẩn, mở được bằng mọi trình phát nhạc.
    pub fn write_ogg<W: Write>(&self, w: W) -> Result<W> {
        let i = self.inner.lock().unwrap();
        let mut tags = OpusTags::new();
        tags.push("ARTIST", &self.voice)?;
        let mut o = OggOpusWriter::with_tags(w, OpusHead::new(1, RATE)?, tags)?;
        for p in &i.packets[..i.solid] {
            o.write_packet(p)?;
        }
        Ok(o.finish()?)
    }

    pub fn from_ogg(id: u64, text: String, voice: String, chunks_done: usize, mut marks: Vec<usize>, r: impl Read) -> Result<Clip> {
        let clip = Clip::new(id, text, voice).context("bản đọc không có text")?;
        ensure!((1..=clip.chunks.len()).contains(&chunks_done), "số đoạn không khớp với text");
        let mut o = OggOpusReader::new_strict(r)?;
        ensure!(o.head().channel_count == 1, "file không phải mono");
        let mut packets = vec![];
        for p in o.packets() {
            packets.push(p?.data.into_boxed_slice());
        }
        ensure!(!packets.is_empty(), "file không có audio");
        let (solid, ended) = (packets.len(), chunks_done == clip.chunks.len());
        if marks.len() != chunks_done || marks.last() != Some(&solid) || !marks.is_sorted() {
            marks.clear(); // mốc không khớp với audio thì thà không có
        }
        *clip.inner.lock().unwrap() = Inner { packets, chunks_done, solid, marks, ended };
        Ok(clip)
    }
}

/// Nén PCM 48 kHz mono thành các frame 20 ms của một `Clip`.
pub struct Encoder {
    enc: OpusEncoder,
    rest: Vec<f32>,
    out: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Result<Encoder> {
        let mut enc = OpusEncoder::new(RATE as i32, 1, Application::Audio)?;
        enc.bitrate_bps = 64_000;
        enc.rate_control = RateControl::Vbr;
        Ok(Encoder { enc, rest: Vec::with_capacity(FRAME * 2), out: vec![0; MAX_PACKET_BYTES] })
    }
    pub fn push(&mut self, clip: &Clip, pcm: &[f32]) -> Result<()> {
        self.rest.extend(pcm.iter().map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 }));
        let n = self.rest.len() / FRAME * FRAME;
        for f in self.rest[..n].chunks_exact(FRAME) {
            let k = self.enc.encode(f, FRAME, &mut self.out)?;
            clip.add(&self.out[..k]);
        }
        self.rest.drain(..n);
        Ok(())
    }
    /// Cuối mỗi đoạn: đệm im lặng cho đủ frame, để đoạn nào cũng kết thúc đúng ranh giới.
    pub fn finish_chunk(&mut self, clip: &Clip) -> Result<()> {
        let pad = (FRAME - self.rest.len() % FRAME) % FRAME;
        self.push(clip, &vec![0.0; pad])
    }
    pub fn reset(&mut self) -> Result<()> {
        self.rest.clear();
        Ok(self.enc.reset_state()?)
    }
}

pub struct Decoder {
    dec: OpusDecoder,
    buf: Vec<f32>,
    next: Option<(u64, usize)>,
}

impl Decoder {
    pub fn new() -> Result<Decoder> {
        Ok(Decoder { dec: OpusDecoder::new(RATE as i32, 1)?, buf: vec![0.0; opus_pure::MAX_PACKET_SAMPLES], next: None })
    }
    /// Giải mã frame `i`. `None` nếu frame đó chưa có.
    pub fn frame(&mut self, clip: &Clip, i: usize) -> Result<Option<&[f32]>> {
        let Some(p) = clip.packet(i) else { return Ok(None) };
        if self.next != Some((clip.id, i)) {
            self.dec.reset_state()?;
            for k in i.saturating_sub(PREROLL)..i {
                if let Some(p) = clip.packet(k) {
                    self.dec.decode(&p, self.buf.len(), &mut self.buf)?;
                }
            }
        }
        let n = self.dec.decode(&p, self.buf.len(), &mut self.buf)?;
        self.next = Some((clip.id, i + 1));
        Ok(Some(&self.buf[..n]))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn tone(hz: f32, secs: f32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize).map(|i| (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin() * 0.4).collect()
    }
    pub fn made(id: u64, text: &str, secs: f32) -> Clip {
        let c = Clip::new(id, text.into(), "maichi".into()).unwrap();
        let mut e = Encoder::new().unwrap();
        while c.next_chunk().is_some() {
            for x in tone(300.0, secs).chunks(777) {
                e.push(&c, x).unwrap();
            }
            e.finish_chunk(&c).unwrap();
            c.chunk_finished();
        }
        c
    }
    fn hz(x: &[f32]) -> f32 {
        x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f32 * RATE as f32 / x.len() as f32
    }
    #[test]
    fn nen_giai_nen_va_tua() {
        let c = made(1, "Một câu.", 2.0);
        assert!(c.complete() && c.ended());
        assert_eq!(c.ready_ms(), 2000);
        assert_eq!(c.timeline(), (2000, vec![2000]));
        let mut d = Decoder::new().unwrap();
        for start in [0, 60] {
            let mut x = vec![];
            for i in start..start + 40 {
                x.extend_from_slice(d.frame(&c, i).unwrap().unwrap());
            }
            assert_eq!(x.len(), 40 * FRAME);
            let mid = &x[FRAME..];
            assert!((hz(mid) - 300.0).abs() < 5.0, "{} Hz", hz(mid));
            let peak = mid.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!((peak - 0.4).abs() < 0.05, "đỉnh {peak}");
        }
        assert!(d.frame(&c, 100).unwrap().is_none());
    }
    #[test]
    fn ghi_ogg_roi_doc_lai() {
        let c = made(1, "Một câu.", 1.0);
        let f = c.write_ogg(vec![]).unwrap();
        assert!(f.len() < 12_000, "1 s phải nhỏ hơn 12 kB: {}", f.len());
        let open = |marks| Clip::from_ogg(1, c.text.clone(), c.voice.clone(), 1, marks, &f[..]).unwrap();
        let r = open(c.marks());
        assert_eq!(r.timeline(), (1000, vec![1000]));
        for bad in [vec![], vec![7], vec![20, 50]] {
            assert_eq!(open(bad).timeline(), (1000, vec![]));
        }
        assert_eq!(r.frames(), c.frames());
        assert!((0..50).all(|i| r.packet(i) == c.packet(i)));
        assert!(Clip::from_ogg(1, c.text.clone(), "x".into(), 1, vec![], &f[..f.len() / 2]).is_err(), "file cụt phải bị từ chối");
        assert!(Clip::from_ogg(1, c.text.clone(), "x".into(), 1, vec![], &b"rac"[..]).is_err());
        assert!(Clip::from_ogg(1, c.text.clone(), "x".into(), 9, vec![], &f[..]).is_err());
    }
    #[test]
    fn bo_phan_dang_do_va_uoc_luong_do_dai() {
        let c = Clip::new(1, "Câu một dài dài. Câu hai cũng dài.".into(), "v".into()).unwrap();
        let mut e = Encoder::new().unwrap();
        assert!(c.timeline().0 > 1000);
        e.push(&c, &tone(300.0, 1.0)).unwrap();
        e.finish_chunk(&c).unwrap();
        c.chunk_finished();
        e.push(&c, &tone(300.0, 0.5)).unwrap();
        assert_eq!(c.frames(), 75);
        let (total, ends) = c.timeline();
        assert!(total > 1900 && total < 2400, "{total}");
        assert_eq!(ends, [1000, total]);
        c.rollback();
        assert_eq!((c.frames(), c.chunks_done(), c.ended()), (50, 1, false));
    }
    #[test]
    fn text_khong_co_chu() {
        assert!(Clip::new(1, " \n *** ".into(), "v".into()).is_none());
    }
}
