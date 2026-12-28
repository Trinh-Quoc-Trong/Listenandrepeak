//! Mỗi dòng trên Unix socket là một JSON.
use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    /// Đọc đoạn đang bôi đen. Nếu đang đọc: chuyển sang đoạn mới bôi đen, không có thì dừng.
    ToggleSpeak,
    Speak { text: String },
    /// Dừng tại chỗ; `Resume` nghe tiếp từ đó.
    StopSpeak,
    Resume,
    TogglePause,
    /// Tới một thời điểm của bản đang mở.
    Seek { ms: u64 },
    /// Lùi (âm) hoặc tới (dương) so với chỗ đang nghe.
    Skip { ms: i64 },
    /// Nghe lại một bản trong danh sách, từ đầu.
    Play { id: u64 },
    History,
    DeleteHistory { id: u64 },
    ClearHistory,
    /// Xin Ubuntu cho dùng phím tắt, khi lần trước bị từ chối.
    BindHotkeys,
    /// Một lần nhấn phím tắt, do màn hình nền chạy `lar key` gửi tới.
    Key { id: String },
    /// Bắt đầu thu, hoặc dừng thu rồi điền text.
    ToggleDictate,
    /// Chép lại câu vừa nói vào clipboard, khi lần dán bị hụt.
    CopyLast,
    Status,
    SetConfig { config: Config },
    DownloadModels,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Idle,
    Speaking,
    Recording,
    Transcribing,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MicInfo {
    pub id: String,
    pub name: String,
    pub score: f64,
    pub active: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
}

/// Bản đang mở trong trình phát, kể cả khi đã dừng.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlayerInfo {
    pub id: u64,
    pub title: String,
    pub pos_ms: u64,
    /// Phần đã có audio, tua được tới đây.
    pub ready_ms: u64,
    /// Độ dài cả bản; là số ước lượng khi `complete` sai.
    pub total_ms: u64,
    /// Chỗ kết thúc của từng đoạn (một hoặc vài câu); rỗng khi không biết.
    pub ends: Vec<u64>,
    pub complete: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HistoryItem {
    pub id: u64,
    pub title: String,
    pub voice: String,
    /// Giây Unix.
    pub at: u64,
    pub ms: u64,
    pub complete: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Status {
    pub state: State,
    pub tts_ready: bool,
    pub stt_ready: bool,
    pub stt_backend: String,
    /// Còn thiếu file model, người dùng phải bấm tải.
    pub missing: bool,
    pub hotkeys: Vec<(String, String)>,
    pub player: Option<PlayerInfo>,
    /// Đổi mỗi khi danh sách bản đã đọc đổi, để cửa sổ biết lúc cần lấy lại.
    pub history_rev: u64,
    pub mics: Vec<MicInfo>,
    pub voices: Vec<VoiceInfo>,
    pub config: Config,
    /// 0–100 khi đang tải model.
    pub download: Option<u8>,
    pub last_error: String,
    /// Từ lúc nhận lệnh đến mẫu audio đầu tiên.
    pub tts_first_audio_ms: Option<u32>,
    /// Từ lúc dừng thu đến khi dán xong.
    pub stt_latency_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    Ok,
    Status { status: Box<Status> },
    History { items: Vec<HistoryItem>, bytes: u64, limit: u64 },
    Error { message: String },
}

pub fn call(req: &Request) -> anyhow::Result<Response> {
    let mut s = UnixStream::connect(crate::paths::socket())?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    writeln!(s, "{}", serde_json::to_string(req)?)?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}
