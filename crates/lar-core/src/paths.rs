use std::path::PathBuf;

fn base(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback))
}
pub fn config_file() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("listenandrepeak/config.toml")
}
pub fn models_dir() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share").join("listenandrepeak/models")
}
/// Các bản đã đọc, để nghe lại.
pub fn history_dir() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share").join("listenandrepeak/history")
}
pub fn mic_history() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state").join("listenandrepeak/mics.json")
}
/// Socket nằm trong thư mục chỉ người dùng hiện tại đọc được.
pub fn socket() -> PathBuf {
    base("XDG_RUNTIME_DIR", ".cache").join("listenandrepeak.sock")
}
/// Để cửa sổ mở sau thay cửa sổ mở trước.
pub fn window_socket() -> PathBuf {
    socket().with_file_name("listenandrepeak-ui.sock")
}
