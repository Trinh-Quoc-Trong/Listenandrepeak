//! Mỗi lúc chỉ có một cửa sổ. Bản mở sau thay bản mở trước và nhận lại trang cùng text đang gõ dở.
//! Không gọi cửa sổ cũ lên trước, vì Wayland không cho app tự giành quyền đứng trước.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    thread,
    time::Duration,
};

#[derive(Default, Serialize, Deserialize)]
pub struct Left {
    pub page: i32,
    pub draft: String,
}

/// Bảo cửa sổ cũ đóng lại. `None` nếu không có cửa sổ nào đang mở.
pub fn replace() -> Option<Left> {
    let mut s = UnixStream::connect(lar_core::paths::window_socket()).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    let mut b = vec![];
    s.read_to_end(&mut b).ok()?;
    serde_json::from_slice(&b).ok()
}

/// `on_replaced` trả về phần cần giao lại, rồi đóng cửa sổ.
pub fn watch(on_replaced: impl Fn(Box<dyn FnOnce(Left) + Send>) + Send + 'static) {
    let p = lar_core::paths::window_socket();
    let _ = fs::remove_file(&p);
    let l = match UnixListener::bind(&p) {
        Ok(l) => l,
        Err(e) => return lar_core::log!("không tạo được {}: {e}", p.display()),
    };
    thread::spawn(move || {
        if let Some(Ok(mut s)) = l.incoming().next() {
            let _ = fs::remove_file(&p);
            on_replaced(Box::new(move |left| {
                let _ = s.write_all(&serde_json::to_vec(&left).unwrap_or_default());
            }));
        }
    });
}
