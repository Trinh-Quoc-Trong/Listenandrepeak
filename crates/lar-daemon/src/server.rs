//! Nhận lệnh từ CLI và cửa sổ cài đặt qua Unix socket.
use crate::app::App;
use anyhow::{Result, bail};
use lar_core::{ipc::{Request, Response}, paths};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const MAX_LINE: u64 = 4 << 20;

/// Lỗi nếu đã có một daemon đang chạy.
pub fn listen() -> Result<UnixListener> {
    let p = paths::socket();
    if UnixStream::connect(&p).is_ok() {
        bail!("Listenandrepeak đang chạy rồi");
    }
    let _ = std::fs::remove_file(&p);
    Ok(UnixListener::bind(&p)?)
}

pub fn serve(app: Arc<App>, l: UnixListener) {
    for s in l.incoming() {
        match s {
            Ok(s) => {
                let app = app.clone();
                thread::spawn(move || {
                    if let Err(e) = handle(&app, s) {
                        eprintln!("lỗi kết nối: {e:#}");
                    }
                });
            }
            Err(e) => {
                eprintln!("lỗi socket: {e}");
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn handle(app: &Arc<App>, mut s: UnixStream) -> Result<()> {
    let t0 = Instant::now();
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new((&s).take(MAX_LINE)).read_line(&mut line)?;
    if line.is_empty() {
        return Ok(()); // lần thử xem daemon có đang chạy
    }
    let r = match serde_json::from_str(&line) {
        Ok(r) => run(app, r, t0),
        Err(e) => Response::Error { message: format!("lệnh sai: {e}") },
    };
    writeln!(s, "{}", serde_json::to_string(&r)?)?;
    Ok(())
}

fn run(app: &Arc<App>, r: Request, t0: Instant) -> Response {
    match r {
        Request::ToggleSpeak => app.toggle_speak(),
        Request::Speak { text } => app.speak(text, t0),
        Request::StopSpeak => app.stop_speak(),
        Request::ToggleDictate => app.toggle_dictate(),
        Request::CopyLast => app.copy_last(),
        Request::Status => return Response::Status { status: Box::new(app.status()) },
        Request::SetConfig { config } => {
            if let Err(e) = app.set_config(config) {
                return Response::Error { message: format!("{e:#}") };
            }
        }
        Request::DownloadModels => app.download(),
    }
    Response::Ok
}
