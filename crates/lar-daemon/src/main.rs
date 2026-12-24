use anyhow::{Result, bail};
use lar_core::ipc::{self, Request, Response};
use lar_daemon::{app::App, hotkeys, server, tray};

const HELP: &str = "Cách dùng: lar <lệnh>
  daemon          chạy nền (systemd gọi lệnh này)
  speak [text]    đọc đoạn bôi đen, hoặc text được đưa vào; gọi lại để dừng
  stop            dừng đọc
  dictate         bắt đầu nói, gọi lại để dừng và điền text
  last            chép lại câu vừa nói vào clipboard
  status          in trạng thái dạng JSON
  download        tải các model còn thiếu
  window          mở cửa sổ cài đặt";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let req = match args.first().map(String::as_str) {
        Some("daemon") => {
            let l = server::listen()?;
            let app = App::start()?;
            tray::spawn(app.clone());
            if args.iter().any(|a| a == "--no-hotkeys") {
                eprintln!("không đăng ký phím tắt");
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
        Ok(Response::Error { message }) => bail!(message),
        Err(e) => bail!("không nối được daemon ({e}). Chạy: systemctl --user start app-{}.service", lar_core::APP_ID),
    }
    Ok(())
}
