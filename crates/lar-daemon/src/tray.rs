//! Biểu tượng trên thanh trên cùng.
use lar_core::log;
use crate::app::App;
use ksni::{MenuItem, blocking::TrayMethods, menu::StandardItem};
use lar_core::ipc::State;
use std::{sync::Arc, thread};

struct Tray {
    app: Arc<App>,
    state: State,
}

pub fn open_window() {
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("lar-ui"))).filter(|p| p.exists());
    match std::process::Command::new(exe.unwrap_or_else(|| "lar-ui".into())).spawn() {
        Ok(mut c) => {
            thread::spawn(move || c.wait());
        }
        Err(e) => log!("không mở được cửa sổ: {e}"),
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        lar_core::APP_ID.into()
    }
    fn title(&self) -> String {
        "Listenandrepeak".into()
    }
    fn icon_name(&self) -> String {
        // Biểu tượng riêng của app (packaging/linux/icons). Không dùng hình micro của hệ thống,
        // vì GNOME đã hiện hình đó khi có app thu âm.
        let s = match self.state {
            State::Idle => "idle",
            State::Speaking => "speaking",
            State::Recording => "recording",
            State::Transcribing => "busy",
        };
        format!("{}-{s}-symbolic", lar_core::APP_ID)
    }
    fn activate(&mut self, _: i32, _: i32) {
        open_window();
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        true // GNOME Shell khởi động lại thì chờ nó quay lại
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, f: fn(&mut Tray)| StandardItem { label: label.into(), activate: Box::new(f), ..Default::default() }.into();
        vec![
            if self.state == State::Speaking {
                item("Tạm dừng đọc", |t| t.app.stop_speak())
            } else {
                item("Đọc text bôi đen", |t| t.app.report(t.app.toggle_speak()))
            },
            item("Nghe tiếp", |t| t.app.report(t.app.resume())),
            item(if self.state == State::Recording { "Dừng và điền text" } else { "Nhập giọng nói" }, |t| t.app.toggle_dictate()),
            item("Chép lại câu vừa nói", |t| t.app.copy_last()),
            MenuItem::Separator,
            item("Mở Listenandrepeak", |_| open_window()),
            item("Thoát", |_| std::process::exit(0)),
        ]
    }
}

pub fn spawn(app: Arc<App>) {
    thread::spawn(move || {
        let tray = Tray { app: app.clone(), state: State::Idle };
        match tray.assume_sni_available(true).spawn() {
            Ok(h) => {
                let mut st = State::Idle;
                loop {
                    st = app.wait_state(st);
                    h.update(|t| t.state = st);
                }
            }
            Err(e) => log!("không có thanh biểu tượng: {e}"),
        }
    });
}
