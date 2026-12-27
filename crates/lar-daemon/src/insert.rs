//! Đọc text bôi đen và điền text vào con trỏ.
//!
//! GNOME Wayland không cho app nền chạm vào clipboard, nhưng Mutter đồng bộ clipboard với
//! XWayland, nên ở đây dùng X11. Phím dán đi qua `/dev/uinput`.
use lar_core::log;
use anyhow::{Context, Result};
use arboard::{Clipboard, GetExtLinux as _, LinuxClipboardKind::Primary, SetExtLinux as _};
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, uinput::VirtualDevice};
use std::{thread::sleep, time::Duration};

pub struct Inserter {
    clip: Clipboard,
    kbd: Option<VirtualDevice>,
}

enum Old {
    Files(Vec<std::path::PathBuf>),
    Html(String, Option<String>),
    Text(String),
    Image(arboard::ImageData<'static>),
    Nothing,
}

pub enum Outcome {
    Pasted,
    /// Text đang nằm trong clipboard, người dùng tự dán.
    CopiedOnly,
}

pub fn selected_text() -> Result<String> {
    match Clipboard::new()?.get().clipboard(Primary).text() {
        Ok(t) => Ok(t),
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(e) => Err(e).context("không đọc được text bôi đen"),
    }
}

impl Inserter {
    /// Đặt `LAR_NO_UINPUT` khi chạy thử, để không gửi phím vào cửa sổ đang dùng.
    pub fn new() -> Result<Inserter> {
        let kbd = (if std::env::var_os("LAR_NO_UINPUT").is_some() { Err(anyhow::anyhow!("đã tắt")) } else { keyboard() }).map_err(|e| log!("không tạo được bàn phím ảo: {e:#}")).ok();
        Ok(Inserter { clip: Clipboard::new().context("không mở được clipboard")?, kbd })
    }
    pub fn can_paste(&self) -> bool {
        self.kbd.is_some()
    }

    pub fn copy(&mut self, text: &str) -> Result<()> {
        Ok(self.clip.set_text(text)?)
    }

    /// Lấy dạng giàu thông tin nhất trước: file, text có định dạng, text, ảnh.
    fn backup(&mut self) -> Old {
        if let Ok(f) = self.clip.get().file_list() {
            return Old::Files(f);
        }
        let text = self.clip.get_text().ok();
        match self.clip.get().html() {
            Ok(h) => Old::Html(h, text),
            Err(_) => match (text, self.clip.get_image()) {
                (Some(t), _) => Old::Text(t),
                (None, Ok(i)) => Old::Image(i),
                _ => Old::Nothing,
            },
        }
    }

    pub fn insert(&mut self, text: &str, restore: bool) -> Result<Outcome> {
        let old = if restore && self.kbd.is_some() { self.backup() } else { Old::Nothing };
        let old_primary = self.clip.get().clipboard(Primary).text().ok();
        self.clip.set().clipboard(arboard::LinuxClipboardKind::Clipboard).exclude_from_history().text(text)?;
        let Some(k) = &mut self.kbd else { return Ok(Outcome::CopiedOnly) };
        // Terminal VTE dán PRIMARY khi nhận Shift+Insert, app khác dán CLIPBOARD.
        self.clip.set().clipboard(Primary).exclude_from_history().text(text)?;
        sleep(Duration::from_millis(30)); // chờ Mutter chuyển quyền sở hữu sang Wayland
        let key = |c: KeyCode, v| InputEvent::new(EventType::KEY.0, c.code(), v);
        for (c, v) in [(KeyCode::KEY_LEFTSHIFT, 1), (KeyCode::KEY_INSERT, 1), (KeyCode::KEY_INSERT, 0), (KeyCode::KEY_LEFTSHIFT, 0)] {
            k.emit(&[key(c, v)])?;
            sleep(Duration::from_millis(4));
        }
        if restore {
            // Không có tín hiệu "đã dán xong", nên chờ đủ lâu cho app chậm.
            sleep(Duration::from_millis(600));
            let set = self.clip.set().exclude_from_history();
            match old {
                Old::Files(f) => set.file_list(&f)?,
                Old::Html(h, t) => set.html(h, t)?,
                Old::Text(t) => set.text(t)?,
                Old::Image(i) => set.image(i)?,
                Old::Nothing => {}
            }
            match old_primary {
                Some(t) => self.clip.set().clipboard(Primary).text(t)?,
                None => self.clip.set().clipboard(Primary).text("")?,
            }
        }
        Ok(Outcome::Pasted)
    }
}

fn keyboard() -> Result<VirtualDevice> {
    let mut keys = AttributeSet::<KeyCode>::new();
    keys.insert(KeyCode::KEY_LEFTSHIFT);
    keys.insert(KeyCode::KEY_INSERT);
    Ok(VirtualDevice::builder()?.name("Listenandrepeak virtual keyboard").with_keys(&keys)?.build()?)
}
