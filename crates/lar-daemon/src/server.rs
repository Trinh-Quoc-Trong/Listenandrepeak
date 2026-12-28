//! Nhận lệnh từ CLI và cửa sổ cài đặt qua Unix socket.
use lar_core::log;
use crate::{app::App, history::LIMIT};
use anyhow::{Result, bail};
use lar_core::{ipc::{Request, Response, State}, paths};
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
                        log!("lỗi kết nối: {e:#}");
                    }
                });
            }
            Err(e) => {
                log!("lỗi socket: {e}");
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

/// Chỉ khi lệnh làm app bắt đầu đọc. Lệnh bị từ chối hay lệnh tạm dừng mà cũng ghi nhận thì lần bấm
/// phím sau sẽ bỏ qua đoạn mới bôi đen.
fn started(app: &Arc<App>, r: Result<()>) -> Result<()> {
    if r.is_ok() && app.state() == State::Speaking {
        app.note_selection();
    }
    r
}

fn run(app: &Arc<App>, r: Request, t0: Instant) -> Response {
    if !matches!(r, Request::Status | Request::History | Request::Key { .. }) {
        // Chỉ tên lệnh: nội dung text không được vào log.
        let s = format!("{r:?}");
        log!("lệnh: {}", s.split([' ', '{']).next().unwrap_or(""));
    }
    let r = match r {
        Request::ToggleSpeak => app.toggle_speak(),
        Request::Speak { text } => started(app, app.speak(&text, t0)),
        Request::StopSpeak => {
            app.stop_speak();
            Ok(())
        }
        Request::Resume => started(app, app.resume()),
        Request::TogglePause => started(app, app.toggle_pause()),
        Request::Play { id } => started(app, app.play_history(id)),
        Request::Seek { ms } => {
            app.seek(|_| ms.min(i64::MAX as u64) as i64);
            Ok(())
        }
        Request::Skip { ms } => {
            app.seek(|at| at.saturating_add(ms));
            Ok(())
        }
        Request::History => {
            let (items, bytes) = app.history();
            return Response::History { items, bytes, limit: LIMIT };
        }
        Request::DeleteHistory { id } => {
            app.delete_history(Some(id));
            Ok(())
        }
        Request::ClearHistory => {
            app.delete_history(None);
            Ok(())
        }
        Request::ToggleDictate => {
            app.toggle_dictate();
            Ok(())
        }
        Request::CopyLast => {
            app.copy_last();
            Ok(())
        }
        Request::Status => return Response::Status { status: Box::new(app.status()) },
        Request::SetConfig { config } => app.set_config(config),
        Request::DownloadModels => {
            app.download();
            Ok(())
        }
        Request::Key { id } => match &*app.key_tx.lock().unwrap() {
            Some(tx) => tx.send(id).map_err(Into::into),
            None => Err(anyhow::anyhow!("phím tắt đang tắt")),
        },
        Request::BindHotkeys => {
            app.ask_hotkeys.notify_one();
            Ok(())
        }
    };
    match r {
        Ok(()) => Response::Ok,
        Err(e) => Response::Error { message: format!("{e:#}") },
    }
}
