//! Đăng ký GlobalShortcuts qua portal và in Activated/Deactivated.
//! --probe          chỉ Register + CreateSession, KHÔNG hiện hộp thoại.
//! [trigger_tts] [trigger_stt]  BindShortcuts, CÓ hộp thoại ở lần đầu.
use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use ashpd::desktop::CreateSessionOptions;
use futures_util::StreamExt;
use std::time::Instant;

const APP_ID: &str = "io.github.listenandrepeak.SpikeHotkey";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ashpd::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let probe = args.first().map(String::as_str) == Some("--probe");
    println!("cgroup: {}", std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default().trim()
        .rsplit('/').next().unwrap_or(""));
    // Register phải là lời gọi portal đầu tiên trên connection này.
    match ashpd::register_host_app(APP_ID.try_into().expect("app id")).await {
        Ok(()) => println!("Register({APP_ID}): OK"),
        Err(e) => println!("Register({APP_ID}): LỖI {e}"),
    }
    let portal = GlobalShortcuts::new().await?;
    let session = match portal.create_session(CreateSessionOptions::default()).await {
        Ok(s) => s,
        Err(e) => {
            println!("CreateSession: LỖI {e}");
            return Ok(());
        }
    };
    println!("CreateSession: OK (portal version {})", portal.version());
    if probe {
        return Ok(());
    }
    let tts = args.first().cloned().unwrap_or("CTRL+ALT+r".into());
    let stt = args.get(1).cloned().unwrap_or("F9".into());
    let mut on = portal.receive_activated().await?;
    let mut off = portal.receive_deactivated().await?;
    let shortcuts = [
        NewShortcut::new("tts", "Đọc text bôi đen").preferred_trigger(tts.as_str()),
        NewShortcut::new("stt", "Giữ để nói").preferred_trigger(stt.as_str()),
    ];
    let bound = portal
        .bind_shortcuts(&session, &shortcuts, None, BindShortcutsOptions::default())
        .await?
        .response()?;
    for s in bound.shortcuts() {
        println!("đã gắn: {} -> {}", s.id(), s.trigger_description());
    }
    println!("Thử: giữ 2 s; nhả phím chính trước; nhả modifier trước. Ctrl+C để thoát.");
    let start = Instant::now();
    loop {
        let t = |x: &str, id: &str, ts: std::time::Duration| {
            println!("{:8.3} s  {x:11} {id}  (ts {} ms)", start.elapsed().as_secs_f64(), ts.as_millis())
        };
        tokio::select! {
            Some(e) = on.next() => t("Activated", e.shortcut_id(), e.timestamp()),
            Some(e) = off.next() => t("Deactivated", e.shortcut_id(), e.timestamp()),
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}
