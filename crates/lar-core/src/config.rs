use serde::{Deserialize, Serialize};
use std::{io, path::Path};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub voice: String,
    /// Tốc độ đọc, 0.5–2.0.
    pub speed: f32,
    /// "vi", "en" hoặc "auto".
    pub stt_language: String,
    /// "auto", "gpu" hoặc "cpu".
    pub stt_device: String,
    /// `node.name` của mic được ghim. Rỗng nghĩa là tự chọn.
    pub pinned_mic: String,
    /// Phát tiếng báo khi bắt đầu và kết thúc thu âm.
    pub cues: bool,
    /// Khôi phục clipboard cũ sau khi dán.
    pub restore_clipboard: bool,
    pub tts_threads: usize,
    /// Lưu các bản đã đọc để nghe lại.
    pub history: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            voice: "maichi".into(),
            speed: 1.0,
            stt_language: "vi".into(),
            stt_device: "auto".into(),
            pinned_mic: String::new(),
            cues: true,
            restore_clipboard: true,
            tts_threads: 4,
            history: true,
        }
    }
}

impl Config {
    /// File chưa có hoặc hỏng thì dùng mặc định. File hỏng được chép sang `.bak`,
    /// vì lần lưu kế tiếp sẽ ghi đè nó.
    pub fn load(p: &Path) -> Config {
        let Ok(s) = std::fs::read_to_string(p) else { return Config::default() };
        toml::from_str::<Config>(&s)
            .unwrap_or_else(|e| {
                eprintln!("file cài đặt hỏng, dùng mặc định: {e}");
                let _ = std::fs::copy(p, p.with_extension("toml.bak"));
                Config::default()
            })
            .sanitized()
    }
    pub fn save(&self, p: &Path) -> io::Result<()> {
        write_atomic(p, toml::to_string_pretty(self).map_err(io::Error::other)?.as_bytes())
    }
    pub fn sanitized(mut self) -> Config {
        self.speed = if self.speed.is_finite() { self.speed.clamp(0.5, 2.0) } else { 1.0 };
        self.tts_threads = self.tts_threads.clamp(1, 16);
        if !["vi", "en", "auto"].contains(&self.stt_language.as_str()) {
            self.stt_language = "vi".into();
        }
        if !["auto", "gpu", "cpu"].contains(&self.stt_device.as_str()) {
            self.stt_device = "auto".into();
        }
        // Tên giọng được ghép vào đường dẫn, nên chỉ nhận chữ, số, `-` và `_`.
        if self.voice.is_empty() || !self.voice.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
            self.voice = "maichi".into();
        }
        self
    }
}

pub fn write_atomic(p: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("tmp");
    let r = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, p));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp); // đĩa đầy thì đừng để lại phần ghi dở
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ghi_roi_doc_lai() {
        let p = std::env::temp_dir().join(format!("lar-cfg-{}/c.toml", std::process::id()));
        let c = Config { speed: 1.25, voice: "giahuy".into(), ..Default::default() };
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), c);
        std::fs::write(&p, "voice = [hỏng").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        assert!(p.with_extension("toml.bak").exists());
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
    #[test]
    fn gia_tri_sai_duoc_sua() {
        let c = Config { speed: f32::NAN, voice: "../../etc".into(), stt_language: "xx".into(), ..Default::default() }.sanitized();
        assert_eq!(c, Config::default());
    }
}
