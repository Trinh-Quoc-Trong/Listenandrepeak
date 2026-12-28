//! ZeroTTS (MIT) trên ONNX Runtime. Chuyển từ `zerotts/synthesizer.py` và `codec.py`.
//!
//! text_encoder chạy một lần cho mỗi đoạn. Sau đó mỗi frame 80 ms cần hai lần gọi:
//! local_frame_decode lấy mẫu 16 codebook, prefix_step cập nhật KV cache.
use anyhow::{Context, Result, ensure};
use ort::{
    memory::Allocator,
    session::{Session, SessionInputValue, builder::GraphOptimizationLevel},
    value::{DynValue, Tensor},
};
use std::{borrow::Cow, path::Path, sync::OnceLock};
use tokenizers::Tokenizer;

pub const SAMPLE_RATE: u32 = 48_000;
const K: usize = 16;
const CODES: usize = 1024;
const D: usize = 768;
const LAYERS: usize = 9;
const HEADS: usize = 12;
const D_HEAD: usize = 64;
const MIN_FRAMES: usize = 4;
/// 40 s cho một đoạn khoảng 15 s: chặn trường hợp model không tự dừng.
const MAX_FRAMES: usize = 500;
const MAX_TEXT_TOKENS: usize = 512;

#[derive(PartialEq, Clone, Copy)]
pub enum Flow {
    Continue,
    Stop,
}

/// Một cặp input/output trạng thái của codec, ví dụ `attn_offset_0` và `attn_offset_out_0`.
struct Slot {
    input: String,
    output: String,
    shape: Vec<usize>,
    kind: SlotKind,
}
enum SlotKind {
    Zero,
    Cache,
    Position,
}

pub struct Tts {
    encoder: Session,
    step: Session,
    frame: Session,
    codec: Session,
    slots: Vec<Slot>,
    tok: Tokenizer,
    voice: Vec<f32>,
    voice_name: String,
    voices_dir: std::path::PathBuf,
    rng: fastrand::Rng,
}

type Inputs<'a> = Vec<(Cow<'a, str>, SessionInputValue<'a>)>;

fn t<T: ort::value::PrimitiveTensorElementType + std::fmt::Debug + Clone + 'static>(shape: &[usize], v: Vec<T>) -> Result<SessionInputValue<'static>> {
    Ok(Tensor::from_array((shape.to_vec(), v))?.into())
}

impl Tts {
    pub fn load(dir: &Path, voice: &str, threads: usize) -> Result<Tts> {
        // Không gửi telemetry: app phải offline hoàn toàn.
        // Cả tiến trình chỉ được có một `Environment`, nên phải giữ lại cho lần nạp sau.
        static ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
        let env = match ENV.get() {
            Some(e) => e,
            None => {
                let e = ort::init().with_telemetry(false).build()?;
                ENV.get_or_init(|| e)
            }
        };
        let open = |f: &str| -> Result<Session> {
            let p = dir.join("onnx").join(f);
            let b = Session::builder(env)?;
            let b = b.with_optimization_level(GraphOptimizationLevel::Level3).map_err(|e| anyhow::anyhow!("{e}"))?;
            let b = b.with_intra_threads(threads).map_err(|e| anyhow::anyhow!("{e}"))?;
            // Không để luồng quay chờ: gần 0% CPU khi rảnh, và bớt 1/3 CPU khi đọc (chỉ chậm thêm 3 ms).
            let mut b = b.with_config_entry("session.intra_op.allow_spinning", "0").map_err(|e| anyhow::anyhow!("{e}"))?;
            b.commit_from_file(&p).with_context(|| format!("không mở được {}", p.display()))
        };
        let meta: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("onnx/codec/codec_browser_onnx_meta.json"))?)?;
        let mut tts = Tts {
            encoder: open("text_encoder.onnx")?,
            step: open("prefix_step.onnx")?,
            frame: open("local_frame_decode.onnx")?,
            codec: open("codec/moss_audio_tokenizer_decode_step.onnx")?,
            slots: slots(&meta["streaming_decode"])?,
            tok: Tokenizer::from_file(dir.join("tokenizer.json")).map_err(anyhow::Error::msg)?,
            voice: vec![],
            voice_name: String::new(),
            voices_dir: dir.join("voices"),
            rng: fastrand::Rng::new(),
        };
        tts.set_voice(voice)?;
        // Chạy nháp để lần đọc đầu tiên không phải chờ cấp phát bộ nhớ.
        let mut n = 0;
        tts.speak("Xin chào.", &mut |_| {
            n += 1;
            if n >= 3 { Flow::Stop } else { Flow::Continue }
        })?;
        Ok(tts)
    }

    pub fn set_voice(&mut self, name: &str) -> Result<()> {
        if self.voice_name == name {
            return Ok(());
        }
        let p = self.voices_dir.join(name).join("voice.bin");
        let raw = std::fs::read(&p).with_context(|| format!("không có giọng {name}"))?;
        let v: Vec<f32> = raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        ensure!(!v.is_empty() && v.len() % D == 0 && raw.len() % 4 == 0, "file giọng {name} sai kích thước");
        self.voice = v;
        self.voice_name = name.to_owned();
        Ok(())
    }

    pub fn seed(&mut self, s: u64) {
        self.rng.seed(s);
    }

    pub fn token_ids(&self, text: &str) -> Result<Vec<i64>> {
        let e = self.tok.encode(text, false).map_err(anyhow::Error::msg)?;
        let body = e.get_ids().iter().take(MAX_TEXT_TOKENS).map(|&i| i as i64);
        Ok(std::iter::once(1).chain(body).chain([2]).collect())
    }

    /// Sinh audio mono 48 kHz cho một đoạn. `out` nhận từng khúc và trả `Stop` để hủy.
    pub fn speak(&mut self, text: &str, out: &mut dyn FnMut(&[f32]) -> Flow) -> Result<()> {
        let ids = self.token_ids(text)?;
        let n = ids.len();
        let v = self.voice.len() / D;
        let mut enc = self.encoder.run(vec![("text_ids", t(&[1, n], ids)?), ("txt_lengths", t(&[1], vec![n as i64])?)])?;
        let text_valid = enc.remove("text_valid").context("thiếu text_valid")?;
        let cross_kv = enc.remove("cross_kv").context("thiếu cross_kv")?;
        let mut embed = self.voice.clone();
        embed.extend_from_slice(enc["soa_embed"].try_extract_tensor::<f32>()?.1);
        drop(enc);

        let tl = v + 1;
        let mut bidir = vec![true; tl];
        bidir[v] = false;
        let empty_kv = Tensor::<f32>::new(&Allocator::default(), [LAYERS, 2, 1, HEADS, 0, D_HEAD])?;
        let empty_valid = Tensor::<bool>::new(&Allocator::default(), [1usize, 0])?;
        let mut state = run_step(&mut self.step, StepIn {
            embed, use_embed: true, codes: vec![0; tl * K], pos: (0..tl as i64).collect(), bidir,
            kv: empty_kv.into_dyn(), valid: empty_valid.into_dyn(), cross_kv: &cross_kv, text_valid: &text_valid,
        })?;

        let mut codec = self.codec_state()?;
        let mut seen = vec![false; K * CODES];
        let mut buf: Vec<i32> = vec![];
        let mut target = 1; // số frame của khúc kế tiếp: 1, 2, 4, 8, 16
        let mut last = false;
        for i in 0..MAX_FRAMES {
            let (eoa, codes) = self.sample(&state.hidden, i < MIN_FRAMES || last, &seen)?;
            for (k, &c) in codes.iter().enumerate() {
                if let Some(s) = seen.get_mut(k * CODES + c as usize) { *s = true; }
            }
            buf.extend(&codes);
            // Giữ frame lấy mẫu cùng lúc với <eoa>: đó là khoảng lặng cuối câu.
            last = eoa;
            if last || buf.len() >= target * K {
                let pcm = self.decode(std::mem::take(&mut buf), &mut codec)?;
                if out(&pcm) == Flow::Stop || last {
                    return Ok(());
                }
                target = (target * 2).min(16);
            }
            state = run_step(&mut self.step, StepIn {
                embed: vec![0.0; D], use_embed: false, codes: codes.iter().map(|&c| c as i64).collect(),
                pos: vec![(v + 1 + i) as i64], bidir: vec![false], kv: state.kv, valid: state.valid,
                cross_kv: &cross_kv, text_valid: &text_valid,
            })?;
        }
        if !buf.is_empty() {
            let pcm = self.decode(buf, &mut codec)?;
            out(&pcm);
        }
        Ok(())
    }

    fn sample(&mut self, hidden: &[f32], forbid_eoa: bool, seen: &[bool]) -> Result<(bool, Vec<i32>)> {
        let u: Vec<f32> = (0..K).map(|_| self.rng.f32()).collect();
        let o = self.frame.run(vec![
            ("global_hidden", t(&[1, D], hidden.to_vec())?),
            ("forbid_eoa", t(&[1], vec![forbid_eoa])?),
            ("text_temperature", t(&[1], vec![1.0f32])?),
            ("text_topk", t(&[1], vec![50i64])?),
            ("audio_temperature", t(&[1], vec![0.8f32])?),
            ("audio_topk", t(&[1], vec![25i64])?),
            ("audio_topp", t(&[1], vec![0.95f32])?),
            ("audio_repetition_penalty", t(&[1], vec![1.2f32])?),
            ("seen_mask", t(&[1, K, CODES], seen.to_vec())?),
            ("ctrl_random_u", t(&[1], vec![self.rng.f32()])?),
            ("audio_random_u", t(&[1, K], u)?),
            ("cfg_scale", t(&[1], vec![1.0f32])?),
        ])?;
        let eoa = o["is_eoa"].try_extract_tensor::<i32>()?.1[0] != 0;
        Ok((eoa, o["codes"].try_extract_tensor::<i32>()?.1.to_vec()))
    }

    fn codec_state(&self) -> Result<Vec<DynValue>> {
        self.slots.iter().map(|s| {
            let n = s.shape.iter().product();
            Ok(match s.kind {
                SlotKind::Zero => Tensor::from_array((s.shape.clone(), vec![0i32; n]))?.into_dyn(),
                // -1 là ô trống; 0 là một vị trí thật.
                SlotKind::Position => Tensor::from_array((s.shape.clone(), vec![-1i32; n]))?.into_dyn(),
                SlotKind::Cache => Tensor::from_array((s.shape.clone(), vec![0f32; n]))?.into_dyn(),
            })
        }).collect()
    }

    fn decode(&mut self, codes: Vec<i32>, state: &mut Vec<DynValue>) -> Result<Vec<f32>> {
        let n = codes.len() / K;
        let mut inp: Inputs = vec![
            ("audio_codes".into(), t(&[1, n, K], codes)?),
            ("audio_code_lengths".into(), t(&[1], vec![n as i32])?),
        ];
        for (s, v) in self.slots.iter().zip(state.drain(..)) {
            inp.push((s.input.as_str().into(), v.into()));
        }
        let mut o = self.codec.run(inp)?;
        for s in &self.slots {
            state.push(o.remove(&s.output).with_context(|| format!("codec thiếu {}", s.output))?);
        }
        let len = o["audio_lengths"].try_extract_tensor::<i32>()?.1[0].max(0) as usize;
        let (shape, a) = o["audio"].try_extract_tensor::<f32>()?;
        let (ch, total) = (shape[1] as usize, shape[2] as usize);
        Ok((0..len.min(total)).map(|i| (0..ch).map(|c| a[c * total + i]).sum::<f32>() / ch as f32).collect())
    }
}

struct StepIn<'a> {
    embed: Vec<f32>,
    use_embed: bool,
    codes: Vec<i64>,
    pos: Vec<i64>,
    bidir: Vec<bool>,
    kv: DynValue,
    valid: DynValue,
    cross_kv: &'a DynValue,
    text_valid: &'a DynValue,
}
struct StepOut {
    hidden: Vec<f32>,
    kv: DynValue,
    valid: DynValue,
}

fn run_step(s: &mut Session, i: StepIn) -> Result<StepOut> {
    let n = i.pos.len();
    let mut o = s.run(vec![
        ("external_embed", t(&[1, n, D], i.embed)?),
        ("use_external_embed", t(&[1, n], vec![i.use_embed; n])?),
        ("frame_codes", t(&[1, n, K], i.codes)?),
        ("new_pos", t(&[1, n], i.pos)?),
        ("new_valid", t(&[1, n], vec![true; n])?),
        ("new_bidirectional", t(&[1, n], i.bidir)?),
        ("packed_kv", i.kv.into()),
        ("past_valid", i.valid.into()),
        ("cross_kv", i.cross_kv.into()),
        ("text_valid", i.text_valid.into()),
    ])?;
    let kv = o.remove("new_packed_kv").context("thiếu new_packed_kv")?;
    let valid = o.remove("full_valid").context("thiếu full_valid")?;
    let h = o["hidden"].try_extract_tensor::<f32>()?.1;
    Ok(StepOut { hidden: h[h.len() - D..].to_vec(), kv, valid })
}

fn slots(m: &serde_json::Value) -> Result<Vec<Slot>> {
    let shape = |v: &serde_json::Value| -> Vec<usize> {
        v.as_array().into_iter().flatten().filter_map(|x| x.as_u64()).map(|x| x as usize).collect()
    };
    let name = |v: &serde_json::Value| v.as_str().map(str::to_owned).context("meta của codec thiếu tên");
    let mut out = vec![];
    for s in m["transformer_offsets"].as_array().context("meta của codec sai")? {
        out.push(Slot { input: name(&s["input_name"])?, output: name(&s["output_name"])?, shape: shape(&s["shape"]), kind: SlotKind::Zero });
    }
    for s in m["attention_caches"].as_array().context("meta của codec sai")? {
        for (k, sh, kind) in [
            ("offset", "offset_shape", SlotKind::Zero),
            ("cached_keys", "cache_shape", SlotKind::Cache),
            ("cached_values", "cache_shape", SlotKind::Cache),
            ("cached_positions", "positions_shape", SlotKind::Position),
        ] {
            out.push(Slot {
                input: name(&s[format!("{k}_input_name")])?,
                output: name(&s[format!("{k}_output_name")])?,
                shape: shape(&s[sh]),
                kind,
            });
        }
    }
    Ok(out)
}
