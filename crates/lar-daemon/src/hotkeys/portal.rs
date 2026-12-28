//! Phím tắt qua portal GlobalShortcuts.
use super::{End, KEYS, Keys, pretty, repeat_delay, show};
use crate::app::App;
use ashpd::desktop::{
    CreateSessionOptions,
    global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut, Shortcut},
};
use futures_util::StreamExt;
use lar_core::log;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;

pub async fn session(app: &Arc<App>, cmd: &mut UnboundedReceiver<String>) -> anyhow::Result<End> {
    let bus = zbus::Connection::session().await?;
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut owner = dbus.receive_name_owner_changed_with_args(&[(0, "org.freedesktop.portal.Desktop")]).await?;

    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(CreateSessionOptions::default()).await?;
    let mut on = portal.receive_activated().await?;
    let mut off = portal.receive_deactivated().await?;
    let mut closed = session.receive_closed().await?;
    let mut changed = portal.receive_shortcuts_changed().await?;
    let new: Vec<NewShortcut> = KEYS.iter().map(|(id, what, key)| NewShortcut::new(*id, *what).preferred_trigger(*key)).collect();
    let bound = match portal.bind_shortcuts(&session, &new, None, BindShortcutsOptions::default()).await?.response() {
        Ok(b) => b,
        Err(ashpd::Error::Response(_)) => return Ok(End::Denied),
        Err(e) => return Err(e.into()),
    };
    let named = |l: &[Shortcut]| l.iter().map(|s| (s.id().to_owned(), pretty(s.trigger_description()))).collect();
    show(app, named(bound.shortcuts()));
    log!("phím tắt được phép: {:?}", bound.shortcuts().iter().map(|s| (s.id(), s.trigger_description())).collect::<Vec<_>>());

    let mut keys = Keys::new(app, repeat_delay(), false);
    loop {
        tokio::select! {
            Some(e) = on.next() => keys.down(e.shortcut_id()),
            Some(e) = off.next() => keys.up(e.shortcut_id()),
            Some(id) = cmd.recv() => keys.down(&id),
            Some(e) = changed.next() => show(app, named(e.shortcuts())),
            _ = keys.wait() => keys.tick(),
            Some(_) = closed.next() => {
                log!("portal đã đóng phiên phím tắt");
                return Ok(End::Again);
            }
            Some(_) = owner.next() => return Ok(End::Again),
            _ = app.ask_hotkeys.notified() => {
                let _ = session.close().await;
                return Ok(End::Again);
            }
            else => return Ok(End::Again),
        }
    }
}
