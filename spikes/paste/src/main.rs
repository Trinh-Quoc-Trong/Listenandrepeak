//! Gửi tổ hợp dán qua RemoteDesktop portal + libei. CÓ hộp thoại quyền ở lần đầu.
//! Dùng: spike-paste [shift-insert|ctrl-v|ctrl-shift-v] [giây chờ] [số lần]
//! Spike KHÔNG ghi clipboard. Tự copy một chuỗi thử trước khi chạy.
use ashpd::desktop::remote_desktop::{
    ConnectToEISOptions, DeviceType, RemoteDesktop, SelectDevicesOptions, StartOptions,
};
use ashpd::desktop::{CreateSessionOptions, PersistMode};
use futures_util::StreamExt;
use reis::{ei, event::DeviceCapability, event::EiEvent};
use std::os::unix::{fs::PermissionsExt, net::UnixStream};
use std::time::{Duration, Instant};

const APP_ID: &str = "io.github.listenandrepeak.SpikePaste";
const TOKEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/.restore_token");
// evdev keycode
const LCTRL: u32 = 29;
const LSHIFT: u32 = 42;
const KEY_V: u32 = 47;
const INSERT: u32 = 110;

type R<T> = Result<T, Box<dyn std::error::Error>>;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> R<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let keys: &[u32] = match args.first().map(String::as_str).unwrap_or("shift-insert") {
        "shift-insert" => &[LSHIFT, INSERT],
        "ctrl-v" => &[LCTRL, KEY_V],
        "ctrl-shift-v" => &[LCTRL, LSHIFT, KEY_V],
        x => return Err(format!("tổ hợp không biết: {x}").into()),
    };
    let delay: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    let times: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);

    match ashpd::register_host_app(APP_ID.try_into()?).await {
        Ok(()) => println!("Register: OK"),
        Err(e) => println!("Register: LỖI {e}"),
    }
    let t = Instant::now();
    let rd = RemoteDesktop::new().await?;
    let session = rd.create_session(CreateSessionOptions::default()).await?;
    let old = std::fs::read_to_string(TOKEN).ok();
    println!("có restore token cũ: {}", old.is_some());
    rd.select_devices(&session, SelectDevicesOptions::default()
        .set_devices(Some(DeviceType::KEYBOARD))
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(old.as_deref().map(str::trim)))
        .await?
        .response()?;
    let ts = Instant::now();
    let selected = rd.start(&session, None, StartOptions::default()).await?.response()?;
    println!("Start: {:.1} ms (gồm thời gian bạn bấm hộp thoại)", ms(ts));
    // Token chỉ dùng một lần: lưu lại token mới sau mỗi Start.
    match selected.restore_token() {
        Some(tok) => {
            std::fs::write(TOKEN, tok)?;
            std::fs::set_permissions(TOKEN, std::fs::Permissions::from_mode(0o600))?;
            println!("đã lưu restore token mới");
        }
        None => println!("portal KHÔNG trả restore token (chưa chọn Remember?)"),
    }
    let fd = rd.connect_to_eis(&session, ConnectToEISOptions::default()).await?;
    let context = ei::Context::new(UnixStream::from(fd))?;
    let (conn, mut events) = context.handshake_tokio("spike-paste", ei::handshake::ContextType::Sender).await?;
    let (device, mut serial) = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(ev) = events.next().await {
            match ev? {
                EiEvent::SeatAdded(s) => {
                    s.seat.bind_capabilities(DeviceCapability::Keyboard.into());
                    conn.flush()?;
                }
                EiEvent::DeviceResumed(d) if d.device.has_capability(DeviceCapability::Keyboard) => {
                    return Ok((d.device, d.serial));
                }
                _ => {}
            }
        }
        Err::<_, Box<dyn std::error::Error>>("EIS đóng kết nối".into())
    })
    .await??;
    println!("portal + EIS sẵn sàng: {:.1} ms", ms(t));
    let kb: ei::Keyboard = device.interface().ok_or("không có ei_keyboard")?;

    for n in 0..times {
        println!("Đặt con trỏ vào ô nhập. Gửi sau {delay} s...");
        let wait = tokio::time::sleep(Duration::from_secs(delay));
        tokio::pin!(wait);
        // Vẫn phải đọc event (ping, pause, resume) trong lúc chờ.
        loop {
            tokio::select! {
                _ = &mut wait => break,
                ev = events.next() => match ev {
                    Some(Ok(EiEvent::DeviceResumed(d))) => serial = d.serial,
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(e.into()),
                    None => return Err("session bị đóng (bấm dừng chia sẻ?)".into()),
                }
            }
        }
        let t = Instant::now();
        let dev = device.device();
        dev.start_emulating(serial, n);
        for &k in keys {
            kb.key(k, ei::keyboard::KeyState::Press);
            dev.frame(serial, t.elapsed().as_micros() as u64);
        }
        for &k in keys.iter().rev() {
            kb.key(k, ei::keyboard::KeyState::Released);
            dev.frame(serial, t.elapsed().as_micros() as u64);
        }
        dev.stop_emulating(serial);
        conn.flush()?;
        println!("đã gửi ({:.2} ms)", ms(t));
    }
    println!("Giữ session 10 s: quan sát chỉ báo chia sẻ màn hình trên top bar.");
    tokio::time::sleep(Duration::from_secs(10)).await;
    Ok(())
}
