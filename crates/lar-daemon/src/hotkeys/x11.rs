//! Bắt phím trực tiếp trong phiên X11. X11 luôn báo lúc nhả phím, kể cả khi Ctrl/Alt/Shift nhả trước.
use super::{End, KEYS, Keys, pretty, show};
use crate::app::App;
use anyhow::{Context, Result};
use lar_core::log;
use std::{sync::Arc, thread, time::Duration};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xkb::{self, ConnectionExt as _},
        xproto::{ConnectionExt as _, GrabMode, ModMask},
    },
    rust_connection::RustConnection,
};

enum Ev {
    Key(&'static str, bool),
    /// Đổi kiểu bàn phím: mã phím có thể khác.
    Remap,
    Lost,
}

/// Mã phím của hai phím tắt trên kiểu bàn phím đang dùng.
fn codes(x: &RustConnection) -> Result<Vec<(u8, &'static str)>> {
    let (lo, hi) = (x.setup().min_keycode, x.setup().max_keycode);
    let m = x.get_keyboard_mapping(lo, hi - lo + 1)?.reply()?;
    KEYS.iter()
        .map(|(id, _, key)| {
            // Mã keysym của chữ cái Latin trùng với ASCII.
            let sym = key.rsplit('+').next().and_then(|k| k.bytes().next()).unwrap_or(0) as u32;
            let i = m.keysyms.chunks(m.keysyms_per_keycode as usize).position(|c| c.contains(&sym)).with_context(|| format!("bàn phím không có phím {key}"))?;
            Ok((lo + i as u8, *id))
        })
        .collect()
}

fn open() -> Result<(RustConnection, Vec<(u8, &'static str)>, Duration)> {
    let (x, screen) = x11rb::connect(None).context("không nối được X11")?;
    x.xkb_use_extension(1, 0)?.reply()?;
    let core = xkb::ID::USE_CORE_KBD.into();
    // Giữ phím thì chỉ nhận "nhấn" lặp lại, không nhận cặp "nhả, nhấn" giả.
    let f = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
    x.xkb_per_client_flags(core, f, f, Default::default(), Default::default(), Default::default())?.reply()?;
    let delay = Duration::from_millis(x.xkb_get_controls(core)?.reply()?.repeat_delay.into());
    let root = x.setup().roots[screen].root;
    let codes = codes(&x)?;
    let want = ModMask::CONTROL | ModMask::M1 | ModMask::SHIFT;
    for (code, id) in &codes {
        // Caps Lock và Num Lock (Mod2) không được làm mất phím tắt.
        for lock in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
            x.grab_key(false, root, want | lock, *code, GrabMode::ASYNC, GrabMode::ASYNC)?.check().with_context(|| format!("app khác đang giữ phím của \"{id}\""))?;
        }
    }
    Ok((x, codes, delay))
}

/// Trả về khi kiểu bàn phím đổi.
fn pump(x: &RustConnection, codes: &[(u8, &'static str)], tx: &UnboundedSender<Ev>) -> Result<()> {
    loop {
        let id = |c: u8| codes.iter().find(|k| k.0 == c).map(|k| k.1);
        let ev = match x.wait_for_event()? {
            Event::KeyPress(e) => id(e.detail).map(|i| Ev::Key(i, true)),
            Event::KeyRelease(e) => id(e.detail).map(|i| Ev::Key(i, false)),
            Event::MappingNotify(_) => return Ok(()),
            _ => None,
        };
        if let Some(e) = ev {
            tx.send(e)?; // lỗi khi phiên phím tắt đã đóng
        }
    }
}

pub async fn session(app: &Arc<App>, cmd: &mut UnboundedReceiver<String>) -> Result<End> {
    loop {
        let (x, codes, delay) = open()?;
        log!("đã bắt phím qua X11, trễ tự lặp {} ms", delay.as_millis());
        show(app, KEYS.iter().map(|k| (k.0.to_owned(), pretty(&format!("<Control><Alt><Shift>{}", k.2.rsplit('+').next().unwrap_or(""))))).collect());
        let (tx, mut rx) = unbounded_channel();
        thread::Builder::new().name("x11".into()).spawn(move || {
            let r = pump(&x, &codes, &tx).inspect_err(|e| log!("X11: {e:#}"));
            drop(x); // nhả phím trước khi bên kia bắt lại
            let _ = tx.send(if r.is_ok() { Ev::Remap } else { Ev::Lost });
        })?;
        let mut keys = Keys::new(app, delay, true);
        loop {
            tokio::select! {
                Some(e) = rx.recv() => match e {
                    Ev::Key(id, true) => keys.down(id),
                    Ev::Key(id, false) => keys.up(id),
                    Ev::Remap => break,
                    Ev::Lost => return Ok(End::Again),
                },
                Some(id) = cmd.recv() => keys.down(&id),
                _ = keys.wait() => keys.tick(),
                _ = app.ask_hotkeys.notified() => {} // phím đã bắt được, không có gì để hỏi
            }
        }
    }
}
