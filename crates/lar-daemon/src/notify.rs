use lar_core::log;
use std::collections::HashMap;

/// Hiện thông báo. Lỗi chỉ ghi log, vì thông báo không được làm hỏng việc chính.
pub fn show(title: &str, body: &str) {
    let (title, body) = (title.to_owned(), body.to_owned());
    log!("thông báo: {title}");
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio");
        if let Err(e) = rt.block_on(send(&title, &body)) {
            log!("không hiện được thông báo: {e}");
        }
    });
}

async fn send(title: &str, body: &str) -> zbus::Result<()> {
    let name = "org.freedesktop.Notifications";
    let hints = HashMap::<&str, zbus::Variant>::new();
    let actions: [&str; 0] = [];
    zbus::Connection::session()
        .await?
        .call_method(
            Some(name),
            "/org/freedesktop/Notifications",
            Some(name),
            "Notify",
            &("Listenandrepeak", 0u32, "audio-input-microphone", title, body, &actions[..], hints, 5000i32),
        )
        .await?;
    Ok(())
}
