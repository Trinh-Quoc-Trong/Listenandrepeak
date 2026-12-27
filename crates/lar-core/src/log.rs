//! Log có giờ tới mili giây, ghi ra stderr (journald) và một file xoay vòng.
//!
//! Log không bao giờ chứa nội dung text người dùng đọc hay nói, chỉ có độ dài.
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

const MAX: u64 = 2 << 20;

struct Out {
    path: PathBuf,
    file: Option<File>,
    size: u64,
}
static OUT: OnceLock<Mutex<Out>> = OnceLock::new();

/// `name` là "lar" cho phần chạy nền, "lar-ui" cho cửa sổ: mỗi tiến trình một file,
/// vì hai tiến trình cùng xoay vòng một file thì mất dòng.
pub fn file(name: &str) -> PathBuf {
    crate::paths::mic_history().with_file_name(format!("{name}.log"))
}

/// Mở file log. Không mở được thì vẫn chạy, chỉ còn stderr.
pub fn init(name: &str) {
    let path = file(name);
    if let Some(d) = path.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = OUT.set(Mutex::new(open(path)));
    std::panic::set_hook(Box::new(|p| {
        let bt = std::backtrace::Backtrace::force_capture();
        line(&format!("CHẾT LUỒNG {:?}: {p}\n{bt}", std::thread::current().name().unwrap_or("?")));
    }));
}

fn open(path: PathBuf) -> Out {
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
    Out { path, file, size }
}

pub fn line(msg: &str) {
    let s = format!("{} [{}] {msg}\n", stamp(), std::thread::current().name().unwrap_or("-"));
    let _ = std::io::stderr().write_all(s.as_bytes());
    let Some(out) = OUT.get() else { return };
    let Ok(mut o) = out.lock() else { return };
    if o.size > MAX {
        // Giữ lại một file cũ: lar.log.1
        let old = o.path.with_extension("log.1");
        let _ = fs::rename(&o.path, old);
        *o = open(o.path.clone());
    }
    if let Some(f) = &mut o.file {
        let _ = f.write_all(s.as_bytes());
    }
    o.size += s.len() as u64;
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

#[macro_export]
macro_rules! log {
    ($($a:tt)*) => { $crate::log::line(&format!($($a)*)) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn gio_dung_dinh_dang() {
        let s = super::stamp();
        assert_eq!(s.len(), 23, "{s}");
        assert!(s.starts_with("20"));
    }
}
