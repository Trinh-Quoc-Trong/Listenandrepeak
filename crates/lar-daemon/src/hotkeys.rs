//! Phím tắt toàn cục qua portal GlobalShortcuts.
use crate::{app::App, notify};
use ashpd::desktop::{
    CreateSessionOptions,
    global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut},
};
use futures_util::StreamExt;
use lar_core::hotkey::Debounce;
use std::{sync::Arc, thread, time::Duration};

const SPEAK: &str = "speak";
const DICTATE: &str = "dictate";

enum End {
    /// Người dùng từ chối: không hỏi lại cho đến lần khởi động sau.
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
                    eprintln!("portal không nhận app id: {e}");
                }
                loop {
                    match session(&app).await {
                        Ok(End::Denied) => {
                            app.edit(|s| s.last_error = "Phím tắt chưa được cho phép".into());
                            notify::show("Phím tắt chưa được cho phép", "Khởi động lại Listenandrepeak để được hỏi lại.");
                            return;
                        }
                        Ok(End::PortalGone) => eprintln!("portal khởi động lại, đăng ký lại phím tắt"),
                        Err(e) => eprintln!("lỗi phím tắt: {e:#}"),
                    }
                    app.edit(|s| s.hotkeys.clear());
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            });
        })
        .expect("tạo luồng phím tắt");
}

async fn session(app: &App) -> anyhow::Result<End> {
    let bus = zbus::Connection::session().await?;
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut owner = dbus.receive_name_owner_changed_with_args(&[(0, "org.freedesktop.portal.Desktop")]).await?;

    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(CreateSessionOptions::default()).await?;
    let mut on = portal.receive_activated().await?;
    let mut off = portal.receive_deactivated().await?;
    let mut closed = session.receive_closed().await?;
    let mut changed = portal.receive_shortcuts_changed().await?;
    let keys = [
        NewShortcut::new(SPEAK, "Đọc text bôi đen, bấm lại để dừng").preferred_trigger("LOGO+ALT+r"),
        NewShortcut::new(DICTATE, "Giữ để nói, hoặc bấm để bật và tắt").preferred_trigger("LOGO+ALT+d"),
    ];
    let bound = match portal.bind_shortcuts(&session, &keys, None, BindShortcutsOptions::default()).await?.response() {
        Ok(b) => b,
        Err(ashpd::Error::Response(_)) => return Ok(End::Denied),
        Err(e) => return Err(e.into()),
    };
    let show = |l: &[ashpd::desktop::global_shortcuts::Shortcut]| {
        let v = l.iter().map(|s| (s.id().to_owned(), s.trigger_description().to_owned())).collect();
        app.edit(|s| s.hotkeys = v);
    };
    show(bound.shortcuts());

    let mut speak = Debounce::default();
    let t0 = std::time::Instant::now();
    let mut watch = false;
    loop {
        tokio::select! {
            Some(e) = on.next() => match e.shortcut_id() {
                SPEAK => if speak.pressed(t0.elapsed()) { app.toggle_speak() },
                DICTATE => {
                    app.dictate_pressed();
                    watch = true;
                }
                _ => {}
            },
            Some(e) = off.next() => match e.shortcut_id() {
                SPEAK => speak.released(),
                DICTATE => app.dictate_released(),
                _ => {}
            },
            Some(e) = changed.next() => show(e.shortcuts()),
            _ = tokio::time::sleep(Duration::from_millis(50)), if watch => watch = app.dictate_tick(),
            Some(_) = closed.next() => return Ok(End::PortalGone),
            Some(_) = owner.next() => return Ok(End::PortalGone),
            else => return Ok(End::PortalGone),
        }
    }
}
