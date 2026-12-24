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
    /// Đọc đoạn đang bôi đen, hoặc dừng nếu đang đọc.
    ToggleSpeak,
    Speak { text: String },
    StopSpeak,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Status {
    pub state: State,
    pub tts_ready: bool,
    pub stt_ready: bool,
    pub stt_backend: String,
    pub hotkeys: Vec<(String, String)>,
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
