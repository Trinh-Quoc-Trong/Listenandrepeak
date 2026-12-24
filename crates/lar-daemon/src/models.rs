//! Danh sách model và việc tải. Chỉ tải khi người dùng yêu cầu.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

pub struct ModelFile {
    url: &'static str,
    pub path: &'static str,
    pub size: u64,
    sha256: &'static str,
}
const fn m(url: &'static str, path: &'static str, size: u64, sha256: &'static str) -> ModelFile {
    ModelFile { url, path, size, sha256 }
}

/// Cohere Transcribe 2.0 2B, Apache-2.0.
pub const STT_GPU: ModelFile = m(
    "handy-computer/cohere-transcribe-2.0-gguf/resolve/c5ee570b152bafdede71a08da15a10526d889209/cohere-transcribe-2.0-Q5_K_M.gguf",
    "stt/cohere-transcribe-2.0-Q5_K_M.gguf",
    1660023168,
    "dc4636fdfaee6f073eedc9f596277571b0d8ae978d5cb350aea1b68f9b1d6c72",
);
/// Cohere Transcribe 2.0 Nano, Apache-2.0.
pub const STT_CPU: ModelFile = m(
    "handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf",
    "stt/cohere-transcribe-2.0-nano-Q8_0.gguf",
    527797280,
    "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
);
/// ZeroTTS, MIT; codec MOSS, Apache-2.0.
#[rustfmt::skip]
pub const TTS: &[ModelFile] = &[
    m("cuongyd196/ZeroTTS-int8/resolve/6859efd3f14ad759bb1048b9fb5f9c4fea70b113/onnx/text_encoder.onnx", "zerotts/onnx/text_encoder.onnx", 100154855, "6bb80d08a436f451f57d3500e0586ba4fd2d2651097dcde5e59ca900272ccf1f"),
    m("cuongyd196/ZeroTTS-int8/resolve/6859efd3f14ad759bb1048b9fb5f9c4fea70b113/onnx/prefix_step.onnx", "zerotts/onnx/prefix_step.onnx", 125373723, "b15b9abccf6226eef5b41d6effee2e4ca36155d63b883a149021da1bd6c8e48f"),
    m("cuongyd196/ZeroTTS-int8/resolve/6859efd3f14ad759bb1048b9fb5f9c4fea70b113/onnx/local_frame_decode.onnx", "zerotts/onnx/local_frame_decode.onnx", 83087317, "0348d1b75d9e3383b27af5b4e9772dedc03a60bcc3f029c8df88505352710340"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/onnx/codec/moss_audio_tokenizer_decode_step.onnx", "zerotts/onnx/codec/moss_audio_tokenizer_decode_step.onnx", 351400, "9527c86a29e1837edec1f74db57d5eeaadb3a715af3382703566460afed25855"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/onnx/codec/moss_audio_tokenizer_decode_shared.data", "zerotts/onnx/codec/moss_audio_tokenizer_decode_shared.data", 44198912, "e69d52e0f4e84ca27850557ee54face46632d3a5a16c89bd246c7c408466dcad"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/onnx/codec/codec_browser_onnx_meta.json", "zerotts/onnx/codec/codec_browser_onnx_meta.json", 14056, "32009d6ac1cd2663bbbf5c06d6835b3a862c02f7de121663071938f2edac8e92"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/onnx/codec/LICENSE-Apache-2.0.txt", "zerotts/onnx/codec/LICENSE-Apache-2.0.txt", 359, "38ab08051cc3a06dd39507b77d7e8b928b563c49288eb7263339712652d41c6d"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/tokenizer.json", "zerotts/tokenizer.json", 191542, "4fd646e8a1fd6694cb9c876c914a516ef8dd84b4f84db2605be1a7388885ae91"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/baotrang/voice.bin", "zerotts/voices/baotrang/voice.bin", 30720, "db21fd1342da2d7d213f6b81d4795eee1be13f65410da99cfef4c92f3a80e29f"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/baotrang/meta.json", "zerotts/voices/baotrang/meta.json", 305, "eb2f68dde7d10da196b23adf0e276f77f9b4304e07e6517fc42b7a52104133f1"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/giahuy/voice.bin", "zerotts/voices/giahuy/voice.bin", 30720, "1367686f7b5b154dc75b83d108487794c781812c6695a302f1b71afc821050ad"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/giahuy/meta.json", "zerotts/voices/giahuy/meta.json", 284, "6cea4affa14ab3bcf1ceb6be3a5dab21271463db447f5486b8c5a94ec3e8714c"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/hamy/voice.bin", "zerotts/voices/hamy/voice.bin", 30720, "e137f9544c20c491b3d139aeebb1d8549f8bd6f84f035a2df78830d3baec025d"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/hamy/meta.json", "zerotts/voices/hamy/meta.json", 270, "9b29222f8a8c4b73a6738fae2b62f322be3085f63888409fab93d3b6b1459b5d"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/huuduc/voice.bin", "zerotts/voices/huuduc/voice.bin", 30720, "82db4e47cea838d8678962b174ba5e141bf772f943e87f9115b303b1f8c3afe2"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/huuduc/meta.json", "zerotts/voices/huuduc/meta.json", 301, "84869f386fe884418da285a22b95d6a79da5037d029425e44f81f5e9ce54ee19"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/kimoanh/voice.bin", "zerotts/voices/kimoanh/voice.bin", 30720, "125a9dd8580ee96902868ea75ace8f572950a80a03b49e1cf4583332668844a0"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/kimoanh/meta.json", "zerotts/voices/kimoanh/meta.json", 303, "84f61033f18ca44dabdf6733c6e963678673b627eb9b3499ad91ea835d4f9e96"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/maichi/voice.bin", "zerotts/voices/maichi/voice.bin", 30720, "487e082d0287d7f18414fe87839a9861a564757bf7932b413e9fb25ce2624f2b"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/maichi/meta.json", "zerotts/voices/maichi/meta.json", 260, "39cb20636913f2ad28294a4d2aaeb7fa811c0412a29713b8c0fec37bd2ae165c"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/quangminh/voice.bin", "zerotts/voices/quangminh/voice.bin", 30720, "5e1073679c7b82ce817f01ea5269307bbb9bb5c22717d218a419ca4185be390c"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/quangminh/meta.json", "zerotts/voices/quangminh/meta.json", 282, "eeb63a9835974d1122f9b6fb94bd5a8bfb3bcf7d718cf13ad75e5bc618a5d17f"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/tiendat/voice.bin", "zerotts/voices/tiendat/voice.bin", 30720, "59cc88e2144054b244e34f402e51bcf6342f6affde31c92ff1ce80d58c0ab5dd"),
    m("zeroweight-ai/ZeroTTS/resolve/18d6681518a4becaed3c125ceb3c7db59905fe86/voices/tiendat/meta.json", "zerotts/voices/tiendat/meta.json", 303, "a62d71ef35fc9e6b01bae0ba3fdfbfeee660bb1052a52077dcbb09db7f2d0f21"),
];

pub fn wanted(gpu: bool) -> Vec<&'static ModelFile> {
    let mut v: Vec<_> = TTS.iter().collect();
    v.push(&STT_CPU);
    if gpu {
        v.push(&STT_GPU);
    }
    v
}

/// File chỉ có tên chính thức sau khi SHA-256 đúng, nên so kích thước là đủ.
pub fn present(dir: &Path, f: &ModelFile) -> bool {
    fs::metadata(dir.join(f.path)).is_ok_and(|m| m.len() == f.size)
}
pub fn tts_present(dir: &Path) -> bool {
    TTS.iter().all(|f| present(dir, f))
}
pub fn stt_present(dir: &Path) -> bool {
    present(dir, &STT_CPU) || present(dir, &STT_GPU)
}

/// Tải các file còn thiếu. `progress` nhận phần trăm 0–100.
pub fn download(dir: &Path, gpu: bool, progress: &dyn Fn(u8)) -> Result<()> {
    let todo: Vec<_> = wanted(gpu).into_iter().filter(|f| !present(dir, f)).collect();
    let total: u64 = todo.iter().map(|f| f.size).sum::<u64>().max(1);
    let mut done = 0;
    for f in todo {
        fetch(dir, f, &|n| progress(((done + n) * 100 / total) as u8))?;
        done += f.size;
    }
    Ok(())
}

fn fetch(dir: &Path, f: &ModelFile, progress: &dyn Fn(u64)) -> Result<()> {
    let dst = dir.join(f.path);
    let part = dir.join(format!("{}.part", f.path));
    fs::create_dir_all(dst.parent().context("đường dẫn model")?)?;
    // Mạng rớt giữa chừng: tải tiếp từ chỗ đã có. Chỉ bỏ cuộc sau 5 lần liền không thêm được gì.
    let len = || fs::metadata(&part).map_or(0, |m| m.len());
    let mut stuck = 0;
    loop {
        let before = len();
        let Err(e) = pull(f, &part, progress) else { break };
        stuck = if len() > before { 0 } else { stuck + 1 };
        if stuck == 5 {
            return Err(e.context(format!("tải {} thất bại", f.path)));
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    let mut h = Sha256::new();
    std::io::copy(&mut File::open(&part)?, &mut h)?;
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != f.sha256 {
        fs::remove_file(&part)?;
        anyhow::bail!("{} sai SHA-256, đã xóa file tải về", f.path);
    }
    fs::rename(&part, &dst)?;
    Ok(())
}

fn pull(f: &ModelFile, part: &Path, progress: &dyn Fn(u64)) -> Result<()> {
    let mut have = fs::metadata(part).map_or(0, |m| m.len());
    if have > f.size {
        fs::remove_file(part)?;
        have = 0;
    }
    if have == f.size {
        return Ok(());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("model-downloader")
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_recv_response(Some(std::time::Duration::from_secs(30)))
        // Hết giờ thì `fetch` tải tiếp; nhờ vậy kết nối treo không giữ việc tải mãi.
        .timeout_recv_body(Some(std::time::Duration::from_secs(120)))
        .build()
        .into();
    let mut req = agent.get(format!("https://huggingface.co/{}", f.url));
    if have > 0 {
        req = req.header("Range", format!("bytes={have}-"));
    }
    let res = req.call()?;
    if res.status() != 206 {
        have = 0; // server không hỗ trợ tải tiếp
    }
    let mut out = OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(part)?;
    let mut body = res.into_body().into_reader();
    let mut buf = vec![0; 1 << 18];
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        have += n as u64;
        progress(have.min(f.size));
    }
    ensure!(have == f.size, "nhận {have} trên {} byte", f.size);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Cần mạng: `cargo test -- --ignored tai_file_nho`.
    #[test]
    #[ignore]
    fn tai_file_nho_va_tai_tiep() {
        let d = std::env::temp_dir().join(format!("lar-dl-{}", std::process::id()));
        let f = TTS.iter().find(|f| f.path.ends_with("tokenizer.json")).unwrap();
        fetch(&d, f, &|_| ()).unwrap();
        assert!(present(&d, f));
        let full = fs::read(d.join(f.path)).unwrap();
        fs::remove_file(d.join(f.path)).unwrap();
        fs::write(d.join(format!("{}.part", f.path)), &full[..full.len() / 2]).unwrap();
        fetch(&d, f, &|_| ()).unwrap();
        assert_eq!(fs::read(d.join(f.path)).unwrap(), full);
        fs::write(d.join(format!("{}.part", f.path)), vec![0; full.len()]).unwrap();
        assert!(fetch(&d, f, &|_| ()).is_err(), "file sai nội dung phải bị từ chối");
        fs::remove_dir_all(d).unwrap();
    }
}
