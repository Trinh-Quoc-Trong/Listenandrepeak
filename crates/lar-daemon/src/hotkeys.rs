//! Phím tắt toàn cục qua portal GlobalShortcuts.
use lar_core::log;
use crate::{app::App, notify};
use ashpd::desktop::{
    CreateSessionOptions,
    global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut},
};
use futures_util::StreamExt;
use lar_core::hotkey::Debounce;
use std::{collections::HashMap, sync::Arc, thread, time::Duration};

/// (id, mô tả hiện trong hộp thoại của Ubuntu, phím gợi ý). Hai phím đầu là phím chính.
const KEYS: [(&str, &str, &str); 5] = [
    ("speak", "Đọc text bôi đen. Đang đọc thì dừng, hoặc chuyển sang đoạn vừa bôi đen", "CTRL+ALT+SHIFT+s"),
    ("dictate", "Giữ để nói, hoặc bấm để bật và tắt", "CTRL+ALT+SHIFT+d"),
    ("pause", "Tạm dừng, bấm lại để nghe tiếp", "CTRL+ALT+SHIFT+a"),
    ("back", "Lùi 10 giây", "CTRL+ALT+SHIFT+z"),
    ("forward", "Tới 10 giây", "CTRL+ALT+SHIFT+x"),
];

enum End {
    Denied,
    PortalGone,
}

pub fn spawn(app: Arc<App>) {
    thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio");
            rt.block_on(async {
                // Phải là lời gọi portal đầu tiên của tiến trình.
                if let Err(e) = ashpd::register_host_app(lar_core::APP_ID.try_into().expect("app id")).await {
                    log!("portal không nhận app id: {e}");
                }
                let mut keys = &KEYS[..];
                loop {
                    match session(&app, keys).await {
                        // Người dùng từ chối các phím mới thêm thì vẫn giữ những phím họ đã cho phép trước đó.
                        Ok(End::Denied) if keys.len() > 2 && marker().exists() => {
                            keys = &KEYS[..2];
                            continue;
                        }
                        Ok(End::Denied) => {
                            log!("phím tắt bị từ chối");
                            app.edit(|s| s.last_error = "Phím tắt chưa được cho phép".into());
                            notify::show("Phím tắt chưa được cho phép", "Mở Listenandrepeak, vào Cài đặt và bấm Thiết lập phím tắt.");
                            app.ask_hotkeys.notified().await;
                            keys = &KEYS[..];
                            continue;
                        }
                        Ok(End::PortalGone) => log!("portal khởi động lại, đăng ký lại phím tắt"),
                        Err(e) => log!("lỗi phím tắt: {e:#}"),
                    }
                    app.edit(|s| s.hotkeys.clear());
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            });
        })
        .expect("tạo luồng phím tắt");
}

/// File này có nghĩa là người dùng đã từng cho phép phím tắt.
fn marker() -> std::path::PathBuf {
    lar_core::paths::mic_history().with_file_name("hotkeys-allowed")
}

async fn session(app: &Arc<App>, keys: &[(&str, &str, &str)]) -> anyhow::Result<End> {
    let bus = zbus::Connection::session().await?;
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut owner = dbus.receive_name_owner_changed_with_args(&[(0, "org.freedesktop.portal.Desktop")]).await?;

    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(CreateSessionOptions::default()).await?;
    let mut on = portal.receive_activated().await?;
    let mut off = portal.receive_deactivated().await?;
    let mut closed = session.receive_closed().await?;
    let mut changed = portal.receive_shortcuts_changed().await?;
    let new: Vec<NewShortcut> = keys.iter().map(|(id, what, key)| NewShortcut::new(*id, *what).preferred_trigger(*key)).collect();
    let bound = match portal.bind_shortcuts(&session, &new, None, BindShortcutsOptions::default()).await?.response() {
        Ok(b) => b,
        Err(ashpd::Error::Response(_)) => return Ok(End::Denied),
        Err(e) => return Err(e.into()),
    };
    let show = |l: &[ashpd::desktop::global_shortcuts::Shortcut]| {
        let v = l.iter().map(|s| (s.id().to_owned(), pretty(s.trigger_description()))).collect();
        app.edit(|s| s.hotkeys = v);
    };
    show(bound.shortcuts());
    log!("phím tắt được phép: {:?}", bound.shortcuts().iter().map(|s| (s.id(), s.trigger_description())).collect::<Vec<_>>());
    if !bound.shortcuts().is_empty() {
        let _ = lar_core::config::write_atomic(&marker(), b"");
        app.edit(|s| if s.last_error == "Phím tắt chưa được cho phép" { s.last_error.clear() });
    }

    let delay = repeat_delay();
    app.set_repeat_delay(delay);
    let mut tap: HashMap<String, Debounce> = HashMap::new();
    let t0 = std::time::Instant::now();
    let mut watch = false;
    loop {
        tokio::select! {
            Some(e) = on.next() => match { log!("phím {}: nhấn", e.shortcut_id()); e.shortcut_id() } {
                "dictate" => {
                    app.dictate_pressed();
                    watch = true;
                }
                id => if tap.entry(id.to_owned()).or_insert_with(|| Debounce::new(delay)).pressed(t0.elapsed()) {
                    act(app, id);
                },
            },
            Some(e) = off.next() => match { log!("phím {}: nhả", e.shortcut_id()); e.shortcut_id() } {
                "dictate" => app.dictate_released(),
                id => if let Some(d) = tap.get_mut(id) { d.released() },
            },
            Some(e) = changed.next() => show(e.shortcuts()),
            _ = tokio::time::sleep(Duration::from_millis(50)), if watch => watch = app.dictate_tick(),
            Some(_) = closed.next() => {
                log!("portal đã đóng phiên phím tắt");
                return Ok(End::PortalGone);
            }
            Some(_) = owner.next() => return Ok(End::PortalGone),
            _ = app.ask_hotkeys.notified() => {
                let _ = session.close().await;
                return Ok(End::PortalGone);
            }
            else => return Ok(End::PortalGone),
        }
    }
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

fn act(app: &Arc<App>, id: &str) {
    match id {
        "speak" => app.report(app.toggle_speak()),
        "pause" => {
            app.note_selection();
            // Chưa có bản nào mở thì phím này không làm gì.
            if let Err(e) = app.toggle_pause() {
                log!("tạm dừng: {e:#}");
            }
        }
        "back" => app.seek(|at| at - 10_000),
        "forward" => app.seek(|at| at + 10_000),
        _ => {}
    }
}

/// "Press <Shift><Control><Alt>s" → "Ctrl + Alt + Shift + S".
fn pretty(s: &str) -> String {
    let mut key = s.strip_prefix("Press ").unwrap_or(s);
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
    use super::pretty;
    #[test]
    fn ten_phim_de_doc() {
        assert_eq!(pretty("Press <Shift><Control><Alt>s"), "Ctrl + Alt + Shift + S");
        assert_eq!(pretty("Press <Super><Alt>r"), "Super + Alt + R");
        assert_eq!(pretty("Press F9"), "F9");
        assert_eq!(pretty("Nhấn <Hyper>x"), "Nhấn <Hyper>x");
        assert_eq!(pretty(""), "");
    }
}
