//! Phím tắt toàn cục. Có ba cách nhận phím, app chọn theo máy:
//! - `portal`: GNOME 48 trở lên, KDE Plasma. Ubuntu hỏi người dùng một lần.
//! - `x11`: bắt phím trực tiếp, chỉ có trong phiên X11.
//! - `gnome`: GNOME Wayland cũ (Ubuntu 24.04). GNOME giữ phím và chạy `lar key <việc>`.
mod gnome;
mod portal;
mod x11;

use crate::{app::App, notify};
use lar_core::{
    hotkey::{Press, TapHold},
    log,
};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// (id, mô tả hiện trong cài đặt của Ubuntu, phím gợi ý). Chỉ hai phím: bấm và giữ làm
/// các việc khác nhau, thay cho nhiều phím phải nhớ.
const KEYS: [(&str, &str, &str); 2] = [
    ("speak", "Đọc: bấm để đọc, dừng, nghe tiếp; giữ để lùi 10 giây", "CTRL+ALT+SHIFT+s"),
    ("dictate", "Nói: giữ để nói, hoặc bấm để bật và tắt", "CTRL+ALT+SHIFT+d"),
];
const DENIED: &str = "Phím tắt chưa được cho phép";

enum End {
    Denied,
    /// Đăng ký lại từ đầu.
    Again,
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Way {
    Portal,
    X11,
    Gnome,
    Manual,
}

/// Xem file khai báo của portal thay vì hỏi portal: lúc vừa đăng nhập, portal có thể chưa chạy.
fn has_portal(desktop: &str) -> bool {
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.split(':')
        .filter_map(|d| std::fs::read_dir(format!("{d}/xdg-desktop-portal/portals")).ok())
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .any(|f| portal_file_fits(&f, desktop))
}
fn portal_file_fits(file: &str, desktop: &str) -> bool {
    let get = |k: &str| file.lines().find_map(|l| l.strip_prefix(k)?.trim_start().strip_prefix('=')).unwrap_or("");
    get("Interfaces").contains(".GlobalShortcuts") && get("UseIn").split(';').any(|u| !u.is_empty() && desktop.split(':').any(|d| d.eq_ignore_ascii_case(u.trim())))
}

fn choose() -> Way {
    let var = |k| std::env::var(k).unwrap_or_default();
    let desktop = var("XDG_CURRENT_DESKTOP");
    let x11 = match var("XDG_SESSION_TYPE").as_str() {
        "x11" => true,
        "wayland" => false,
        _ => var("WAYLAND_DISPLAY").is_empty() && !var("DISPLAY").is_empty(),
    };
    let way = if has_portal(&desktop) {
        Way::Portal
    } else if x11 {
        Way::X11
    } else if gnome::available() {
        Way::Gnome
    } else {
        Way::Manual
    };
    log!("cách nhận phím: {way:?} (màn hình: {}, X11 = {x11})", if desktop.is_empty() { "không rõ" } else { &desktop });
    way
}

pub fn spawn(app: Arc<App>) {
    let (tx, mut cmd) = unbounded_channel();
    *app.key_tx.lock().unwrap() = Some(tx);
    thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio");
            rt.block_on(async {
                let mut way = choose();
                if way == Way::Portal {
                    // Phải là lời gọi portal đầu tiên của tiến trình.
                    if let Err(e) = ashpd::register_host_app(lar_core::APP_ID.try_into().expect("app id")).await {
                        log!("portal không nhận app id: {e}");
                    }
                }
                if way != Way::Gnome {
                    gnome::remove(); // của bản cũ, hoặc còn lại sau khi nâng cấp Ubuntu
                }
                loop {
                    let r = match way {
                        Way::Portal => portal::session(&app, &mut cmd).await,
                        Way::X11 => x11::session(&app, &mut cmd).await,
                        Way::Gnome => gnome::session(&app, &mut cmd).await,
                        Way::Manual => manual(&app, &mut cmd).await,
                    };
                    match r {
                        Ok(End::Denied) => {
                            log!("phím tắt bị từ chối");
                            app.edit(|s| s.last_error = DENIED.into());
                            notify::show(DENIED, "Mở Listenandrepeak, vào Cài đặt và bấm Thiết lập phím tắt.");
                            app.ask_hotkeys.notified().await;
                            continue;
                        }
                        Ok(End::Again) => log!("đăng ký lại phím tắt"),
                        Err(e) => {
                            log!("lỗi phím tắt: {e:#}");
                            if way == Way::X11 && gnome::available() {
                                way = Way::Gnome;
                                log!("chuyển sang phím tắt của GNOME");
                                continue;
                            }
                        }
                    }
                    app.edit(|s| s.hotkeys.clear());
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            });
        })
        .expect("tạo luồng phím tắt");
}

/// Không có cách nào tự động: người dùng tự gán phím cho lệnh `lar key`.
async fn manual(app: &Arc<App>, cmd: &mut UnboundedReceiver<String>) -> anyhow::Result<End> {
    app.edit(|s| s.last_error = "Hãy tự gán phím tắt".into());
    notify::show("Hãy tự gán phím tắt", "Trong cài đặt bàn phím, tạo hai phím chạy lệnh: lar key speak và lar key dictate.");
    let mut keys = Keys::new(app, repeat_delay(), false);
    loop {
        tokio::select! {
            Some(id) = cmd.recv() => keys.down(&id),
            _ = keys.wait() => keys.tick(),
        }
    }
}

/// Biến nhấn và nhả phím thành việc, giống nhau cho mọi cách nhận phím.
struct Keys<'a> {
    app: &'a Arc<App>,
    read: TapHold,
    t0: Instant,
    /// Đang giữ phím nói, và cách nhận phím này có thể không báo lúc nhả.
    watch: bool,
    sure_release: bool,
    last: (String, Instant),
}

impl Keys<'_> {
    /// `sure_release`: luôn được báo khi phím được nhả.
    fn new(app: &Arc<App>, delay: Duration, sure_release: bool) -> Keys<'_> {
        app.set_repeat_delay(delay);
        Keys { app, read: TapHold::new(delay), t0: Instant::now(), watch: false, sure_release, last: (String::new(), Instant::now()) }
    }
    fn down(&mut self, id: &str) {
        // Giữ phím sinh khoảng 30 lần nhấn mỗi giây: chỉ ghi lần đầu.
        if self.last.0 != id || self.last.1.elapsed() > Duration::from_millis(200) {
            log!("phím {id}: nhấn");
        }
        self.last = (id.to_owned(), Instant::now());
        match id {
            "dictate" => {
                self.app.dictate_pressed();
                self.watch = !self.sure_release;
            }
            "speak" => act(self.app, self.read.pressed(self.t0.elapsed())),
            _ => {}
        }
    }
    fn up(&mut self, id: &str) {
        log!("phím {id}: nhả");
        match id {
            "dictate" => self.app.dictate_released(),
            "speak" => self.read.released(),
            _ => {}
        }
    }
    /// Xong khi đến lúc gọi `tick`; không bao giờ xong nếu không có gì phải theo dõi.
    fn wait(&self) -> impl Future<Output = ()> + use<> {
        let on = self.watch || self.read.waiting();
        async move {
            if on { tokio::time::sleep(Duration::from_millis(50)).await } else { std::future::pending().await }
        }
    }
    fn tick(&mut self) {
        act(self.app, self.read.tick(self.t0.elapsed()));
        self.watch = self.watch && self.app.dictate_tick();
    }
}

fn show(app: &App, keys: Vec<(String, String)>) {
    app.edit(|s| {
        s.hotkeys = keys;
        if s.last_error == DENIED {
            s.last_error.clear();
        }
    });
}

/// Trễ autorepeat trong cài đặt bàn phím của GNOME, dạng "uint32 500".
fn repeat_delay() -> Duration {
    let ms = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.peripherals.keyboard", "delay"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().last()?.parse().ok())
        .filter(|ms| (150..=2000).contains(ms));
    log!("trễ tự lặp của bàn phím: {ms:?} ms");
    Duration::from_millis(ms.unwrap_or(500))
}

fn act(app: &Arc<App>, p: Option<Press>) {
    match p {
        Some(Press::Tap) => app.report(app.toggle_speak()),
        Some(Press::Hold) => app.hold_speak(),
        None => {}
    }
}

/// "Press <Shift><Control><Alt>s" → "Ctrl + Alt + Shift + S".
fn pretty(s: &str) -> String {
    let plain = s.replace("<Primary>", "<Control>");
    let mut key = plain.strip_prefix("Press ").unwrap_or(&plain);
    let mut mods = [("<Super>", "Super", false), ("<Control>", "Ctrl", false), ("<Alt>", "Alt", false), ("<Shift>", "Shift", false)];
    while let Some(m) = mods.iter_mut().find(|m| key.starts_with(m.0)) {
        key = &key[m.0.len()..];
        m.2 = true;
    }
    if key.is_empty() || key.contains('<') {
        return s.to_owned();
    }
    let key = if key.chars().count() == 1 { key.to_uppercase() } else { key.to_owned() };
    let mut out: Vec<&str> = mods.iter().filter(|m| m.2).map(|m| m.1).collect();
    out.push(&key);
    out.join(" + ")
}

#[cfg(test)]
mod tests {
    use super::{portal_file_fits, pretty};
    #[test]
    fn ten_phim_de_doc() {
        assert_eq!(pretty("Press <Shift><Control><Alt>s"), "Ctrl + Alt + Shift + S");
        assert_eq!(pretty("Press <Super><Alt>r"), "Super + Alt + R");
        assert_eq!(pretty("Press F9"), "F9");
        assert_eq!(pretty("Nhấn <Hyper>x"), "Nhấn <Hyper>x");
        assert_eq!(pretty(""), "");
        assert_eq!(pretty("<Primary><Shift><Alt>d"), "Ctrl + Alt + Shift + D");
    }
    #[test]
    fn chi_dung_portal_cua_dung_man_hinh() {
        let moi = "[portal]\nInterfaces=org.freedesktop.impl.portal.Access;org.freedesktop.impl.portal.GlobalShortcuts;\nUseIn=gnome\n";
        assert!(portal_file_fits(moi, "ubuntu:GNOME"));
        assert!(!portal_file_fits(moi, "KDE"));
        assert!(!portal_file_fits(moi, ""));
        assert!(!portal_file_fits("[portal]\nInterfaces=org.freedesktop.impl.portal.Access;\nUseIn=gnome\n", "ubuntu:GNOME"));
    }
}
