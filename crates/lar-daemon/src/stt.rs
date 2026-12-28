//! Cohere Transcribe 2.0 qua transcribe.cpp. GPU (Vulkan) trước, CPU là dự phòng.
use lar_core::log;
use crate::models;
use anyhow::{Context, Result, bail};
use std::{path::Path, sync::Once};
use transcribe_cpp::{Backend, DeviceType, Model, ModelOptions, RunOptions, Session};

/// Khoảng 2 s tiếng nói do ZeroTTS sinh ra, s16le 16 kHz mono.
const WARMUP: &[u8] = include_bytes!("warmup.pcm");

pub struct Stt {
    s: Session,
    pub backend: String,
    gpu: bool,
}

/// Nạp các module tính toán nằm cạnh `libtranscribe`: thư viện tự chọn bản hợp với CPU của máy,
/// và bỏ qua Vulkan nếu máy không có.
fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Err(e) = transcribe_cpp::init_backends_default() {
            log!("không nạp được module nhận dạng: {e}");
        }
        for d in transcribe_cpp::devices() {
            log!("thiết bị nhận dạng: {} ({}, {:?})", d.description, d.kind, d.device_type);
        }
    });
}

impl Stt {
    /// `device`: "auto", "gpu" hoặc "cpu".
    pub fn load(dir: &Path, device: &str) -> Result<Stt> {
        init();
        let big = dir.join(models::STT_GPU.path);
        let small = dir.join(models::STT_CPU.path);
        if device != "cpu" && has_gpu() {
            for f in [&big, &small] {
                if !f.exists() {
                    continue;
                }
                match Self::open(f, Backend::Vulkan) {
                    Ok(s) => return Ok(s),
                    Err(e) => log!("không nạp được {} lên GPU: {e:#}", f.display()),
                }
            }
        }
        if device == "gpu" {
            bail!("không dùng được GPU cho nhận dạng giọng nói");
        }
        let f = if small.exists() { &small } else { &big };
        Self::open(f, Backend::Cpu)
    }

    fn open(f: &Path, backend: Backend) -> Result<Stt> {
        let m = Model::load_with(f, &ModelOptions { backend, ..Default::default() })
            .with_context(|| format!("không nạp được {}", f.display()))?;
        let gpu = backend == Backend::Vulkan;
        let name = if f.ends_with(models::STT_GPU.path) { "Cohere 2.0" } else { "Cohere 2.0 Nano" };
        let mut stt = Stt { s: m.session()?, backend: format!("{name}, {}", if gpu { "GPU" } else { "CPU" }), gpu };
        // Driver biên dịch shader theo độ dài audio và chỉ khi có chữ để sinh ra, nên chạy nháp
        // bằng tiếng nói thật. Lần nạp đầu mất khoảng 15 s, các lần sau dùng cache của driver.
        let clip: Vec<f32> = WARMUP.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0).collect();
        for n in if gpu { &[1usize, 2, 4][..] } else { &[1][..] } {
            stt.run(&clip.repeat(*n), "vi")?;
        }
        Ok(stt)
    }

    /// GPU hạ xung sau khoảng 1 s rảnh, làm lần nhận dạng kế tiếp chậm thêm khoảng 250 ms.
    /// Gọi đều trong lúc thu âm để GPU sẵn sàng khi người dùng dứt lời.
    pub fn keep_awake(&mut self) {
        if self.gpu {
            let _ = self.run(&[0.0; 8000], "vi");
        }
    }

    pub fn run(&mut self, pcm: &[f32], lang: &str) -> Result<String> {
        let language = (lang != "auto").then(|| lang.to_owned());
        let r = self.s.run(pcm, &RunOptions { language, ..Default::default() })?;
        Ok(r.text.trim().to_owned())
    }
}

/// Chỉ tính GPU rời: iGPU chạy model 2B chậm hơn CPU chạy bản Nano.
pub fn has_gpu() -> bool {
    init();
    transcribe_cpp::devices().iter().any(|d| d.kind == "vulkan" && matches!(d.device_type, DeviceType::Gpu))
}

/// Có ít nhất 120 ms tiếng nói. Chặn đoạn im lặng, vì model có thể tự bịa chữ.
pub fn has_speech(pcm: &[f32]) -> bool {
    let mut rms: Vec<f32> = pcm.chunks_exact(320).map(|f| (f.iter().map(|x| x * x).sum::<f32>() / 320.0).sqrt()).collect();
    if rms.len() < 10 {
        return false;
    }
    let loud = rms.clone();
    rms.sort_by(f32::total_cmp);
    let floor = rms[rms.len() / 10];
    let th = (floor * 2.0).clamp(0.003, 0.02);
    loud.iter().filter(|r| **r > th).count() >= 6
}

/// Người nói đã im bao lâu, tính từ cuối đoạn thu. Ngưỡng nằm giữa mức nền và mức nói của chính
/// đoạn này, vì tiếng quạt hay điều hòa có thể lớn hơn một ngưỡng cố định.
pub fn quiet_ms(pcm: &[f32]) -> usize {
    let rms: Vec<f32> = pcm.chunks_exact(320).map(|f| (f.iter().map(|x| x * x).sum::<f32>() / 320.0).sqrt()).collect();
    if rms.is_empty() {
        return 0;
    }
    let mut v = rms.clone();
    v.sort_by(f32::total_cmp);
    let (floor, loud) = (v[v.len() / 10], v[v.len() * 9 / 10]);
    if loud < (floor * 2.0).max(0.003) {
        return rms.len() * 20; // chỉ có nền, chưa ai nói
    }
    let th = (floor * loud).sqrt().max(0.003);
    rms.iter().rev().take_while(|r| **r <= th).count() * 20
}

#[cfg(test)]
mod tests {
    use super::*;
    fn noise(n: usize, a: f32) -> Vec<f32> {
        let mut r = fastrand::Rng::with_seed(1);
        (0..n).map(|_| (r.f32() * 2.0 - 1.0) * a).collect()
    }
    #[test]
    fn im_lang_va_nhieu_nen_bi_bo() {
        assert!(!has_speech(&[]));
        assert!(!has_speech(&vec![0.0; 32_000]));
        assert!(!has_speech(&noise(32_000, 0.004)));
        assert!(!has_speech(&noise(32_000, 0.02)), "nhiễu đều không phải tiếng nói");
    }
    #[test]
    fn tieng_noi_giua_im_lang() {
        let mut x = noise(32_000, 0.002);
        for (i, v) in x[8000..16000].iter_mut().enumerate() {
            *v += (i as f32 * 0.08).sin() * 0.05;
        }
        assert!(has_speech(&x));
    }
    #[test]
    fn dem_thoi_gian_im_lang_o_cuoi() {
        for nen in [0.0005, 0.03] {
            // 1 s nền, 1 s "tiếng nói", rồi 0,6 s nền.
            let mut x = noise(41_600, nen);
            for (i, v) in x[16_000..32_000].iter_mut().enumerate() {
                *v += (i as f32 * 0.08).sin() * 0.15;
            }
            assert_eq!(quiet_ms(&x), 600, "nền {nen}");
            assert_eq!(quiet_ms(&x[..30_000]), 0, "đang nói thì chưa im, nền {nen}");
        }
        assert_eq!(quiet_ms(&noise(32_000, 0.02)), 2000, "chỉ có nền");
        assert_eq!(quiet_ms(&[]), 0);
    }
}
