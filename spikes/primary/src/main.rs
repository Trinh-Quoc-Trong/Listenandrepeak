//! Đọc PRIMARY selection qua XWayland. Chỉ in độ dài, không in nội dung.
//! Dùng: spike-primary [số lần đọc] [--watch giây]
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{atom_manager, CURRENT_TIME};

atom_manager! { pub Atoms: AtomsCookie { UTF8_STRING, TARGETS, INCR, LAR_SEL, } }

type R<T> = Result<T, Box<dyn std::error::Error>>;

fn wait<C: Connection>(c: &C, until: Instant, f: impl Fn(&Event) -> bool) -> R<Event> {
    loop {
        while let Some(ev) = c.poll_for_event()? {
            if f(&ev) {
                return Ok(ev);
            }
        }
        if Instant::now() > until {
            return Err("timeout".into());
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// Trả về (số byte, số ký tự, dùng INCR).
fn read<C: Connection>(c: &C, win: Window, a: &Atoms) -> R<Option<(usize, usize, bool)>> {
    let until = Instant::now() + Duration::from_secs(1);
    c.delete_property(win, a.LAR_SEL)?;
    c.convert_selection(win, AtomEnum::PRIMARY.into(), a.UTF8_STRING, a.LAR_SEL, CURRENT_TIME)?;
    c.flush()?;
    let ev = wait(c, until, |e| matches!(e, Event::SelectionNotify(_)))?;
    let Event::SelectionNotify(n) = ev else { unreachable!() };
    if n.property == x11rb::NONE {
        return Ok(None);
    }
    let first = c.get_property(true, win, a.LAR_SEL, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
    let mut data = first.value;
    let incr = first.type_ == a.INCR;
    if incr {
        data.clear();
        loop {
            wait(c, until, |e| {
                matches!(e, Event::PropertyNotify(p) if p.atom == a.LAR_SEL && p.state == Property::NEW_VALUE)
            })?;
            let part = c.get_property(true, win, a.LAR_SEL, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
            c.flush()?;
            if part.value.is_empty() {
                break;
            }
            data.extend(part.value);
        }
    }
    let chars = String::from_utf8_lossy(&data).chars().count();
    Ok(Some((data.len(), chars, incr)))
}

fn main() -> R<()> {
    let args: Vec<String> = std::env::args().collect();
    let runs: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let t0 = Instant::now();
    let (c, screen) = x11rb::connect(None)?;
    let a = Atoms::new(&c)?.reply()?;
    let win = c.generate_id()?;
    let root = c.setup().roots[screen].root;
    c.create_window(0, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    c.sync()?;
    println!("connect + setup: {:.2} ms", t0.elapsed().as_secs_f64() * 1e3);
    let owner = c.get_selection_owner(AtomEnum::PRIMARY.into())?.reply()?.owner;
    println!("PRIMARY có owner: {}", owner != x11rb::NONE);

    // Danh sách TARGETS chỉ chứa tên MIME type, không chứa nội dung.
    c.convert_selection(win, AtomEnum::PRIMARY.into(), a.TARGETS, a.LAR_SEL, CURRENT_TIME)?;
    c.flush()?;
    if let Event::SelectionNotify(n) = wait(&c, Instant::now() + Duration::from_secs(1), |e| matches!(e, Event::SelectionNotify(_)))? {
        if n.property != x11rb::NONE {
            let p = c.get_property(true, win, a.LAR_SEL, AtomEnum::ANY, 0, 1024)?.reply()?;
            let names: Vec<String> = p.value32().into_iter().flatten()
                .filter_map(|x| c.get_atom_name(x).ok()?.reply().ok())
                .map(|r| String::from_utf8_lossy(&r.name).into_owned())
                .collect();
            println!("TARGETS: {names:?}");
        }
    }

    let mut ms = Vec::new();
    for i in 0..runs {
        let t = Instant::now();
        match read(&c, win, &a) {
            Ok(Some((bytes, chars, incr))) => {
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                if i == 0 {
                    println!("độ dài: {bytes} byte, {chars} ký tự, INCR={incr}");
                }
            }
            Ok(None) => {
                println!("không có selection ({:.2} ms)", t.elapsed().as_secs_f64() * 1e3);
                break;
            }
            Err(e) => {
                println!("lỗi: {e}");
                break;
            }
        }
    }
    if !ms.is_empty() {
        ms.sort_by(f64::total_cmp);
        println!("n={} p50={:.2} ms p95={:.2} ms max={:.2} ms", ms.len(), ms[ms.len() / 2],
            ms[(ms.len() * 95 / 100).min(ms.len() - 1)], ms[ms.len() - 1]);
    }

    if args.get(2).map(String::as_str) == Some("--watch") {
        let secs: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(60);
        c.xfixes_query_version(5, 0)?.reply()?;
        c.xfixes_select_selection_input(win, AtomEnum::PRIMARY.into(), SelectionEventMask::SET_SELECTION_OWNER)?;
        c.flush()?;
        println!("Theo dõi {secs} s. Hãy bôi đen rồi bỏ bôi đen trong các app.");
        let until = Instant::now() + Duration::from_secs(secs);
        while wait(&c, until, |e| matches!(e, Event::XfixesSelectionNotify(_))).is_ok() {
            match read(&c, win, &a) {
                Ok(Some((b, ch, _))) => println!("owner đổi: {b} byte, {ch} ký tự"),
                Ok(None) => println!("owner đổi: không có text"),
                Err(e) => println!("owner đổi: lỗi {e}"),
            }
        }
    }
    Ok(())
}
