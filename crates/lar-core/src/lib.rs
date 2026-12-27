//! Phần không phụ thuộc hệ điều hành hay model: cấu hình, IPC, tách câu, chấm điểm mic.
pub mod config;
pub mod hotkey;
pub mod ipc;
pub mod log;
pub mod mic;
pub mod paths;
pub mod text;

/// Reverse-DNS, dùng chung cho file `.desktop`, unit systemd và portal.
pub const APP_ID: &str = "io.github.listenandrepeak.App";
