use lar_core::log;
use anyhow::{Context, Result, bail};
use lar_core::ipc::{self, Request, Response};
use lar_daemon::{app::App, hotkeys, server, tray};

const HELP: &str = "Cách dùng: lar <lệnh>
  daemon          chạy nền (systemd gọi lệnh này)
  speak [text]    đọc đoạn bôi đen, hoặc text được đưa vào; gọi lại để dừng
  stop            dừng đọc
  pause           tạm dừng, gọi lại để nghe tiếp
  seek <giây>     tua: 12 là tới giây 12, -10 là lùi 10 s, +10 là tới 10 s
  history         in danh sách các bản đã đọc dạng JSON
  play <id>       nghe lại một bản trong danh sách
  dictate         bắt đầu nói, gọi lại để dừng và điền text
  last            chép lại câu vừa nói vào clipboard
  status          in trạng thái dạng JSON
  hotkeys         xin Ubuntu cho dùng phím tắt
  key <speak|dictate>  như bấm phím tắt; gán lệnh này cho một phím nếu app không tự gán được
  download        tải các model còn thiếu
  window          mở cửa sổ cài đặt";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let req = match args.first().map(String::as_str) {
        Some("daemon") => {
            lar_core::log::init("lar");
            log!("khởi động, phiên bản {}, pid {}", env!("CARGO_PKG_VERSION"), std::process::id());
            let l = server::listen()?;
            let app = App::start()?;
            tray::spawn(app.clone());
            if args.iter().any(|a| a == "--no-hotkeys") {
                log!("không đăng ký phím tắt");
            } else {
                hotkeys::spawn(app.clone());
            }
            server::serve(app, l);
            return Ok(());
        }
        Some("window") => {
            tray::open_window();
            return Ok(());
        }
        Some("speak") if args.len() > 1 => Request::Speak { text: args[1..].join(" ") },
        Some("speak") => Request::ToggleSpeak,
        Some("stop") => Request::StopSpeak,
        Some("pause") => Request::TogglePause,
        Some("seek") if args.len() == 2 => {
            let s: f64 = args[1].parse().context("số giây không đúng")?;
            let ms = (s * 1000.0) as i64;
            if args[1].starts_with(['+', '-']) { Request::Skip { ms } } else { Request::Seek { ms: ms as u64 } }
        }
        Some("history") => Request::History,
        Some("play") if args.len() == 2 => Request::Play { id: args[1].parse().context("id không đúng")? },
        Some("hotkeys") => Request::BindHotkeys,
        Some("key") if args.len() == 2 => Request::Key { id: args[1].clone() },
        Some("dictate") => Request::ToggleDictate,
        Some("last") => Request::CopyLast,
        Some("status") => Request::Status,
        Some("download") => Request::DownloadModels,
        _ => {
            println!("{HELP}");
            return Ok(());
        }
    };
    match ipc::call(&req) {
        Ok(Response::Ok) => {}
        Ok(Response::Status { status }) => println!("{}", serde_json::to_string_pretty(&status)?),
        Ok(Response::History { items, .. }) => println!("{}", serde_json::to_string_pretty(&items)?),
        Ok(Response::Error { message }) => bail!(message),
        Err(e) => bail!("không nối được daemon ({e}). Chạy: systemctl --user start app-{}.service", lar_core::APP_ID),
    }
    Ok(())
}
