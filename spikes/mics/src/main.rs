//! Liệt kê Device, Audio/Source và in sự kiện cắm/rút. Chỉ đọc, không đổi gì.
//! Dùng: spike-mics [giây theo dõi]
use pipewire as pw;
use pw::metadata::Metadata;
use pw::node::Node;
use pw::types::ObjectType;
use std::{any::Any, cell::RefCell, collections::HashMap, rc::Rc, time::{Duration, Instant}};

/// Che địa chỉ MAC trong tên node Bluetooth.
fn redact(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let mac = i + 17 <= c.len() && (0..17).all(|k| {
            let x = c[i + k];
            if k % 3 == 2 { x == ':' || x == '_' } else { x.is_ascii_hexdigit() }
        });
        if mac { out.push_str("XX:XX"); i += 17; } else { out.push(c[i]); i += 1; }
    }
    out
}

const KEYS: &[&str] = &["node.name", "media.class", "device.id", "device.api", "device.bus",
    "device.form-factor", "priority.session", "bluez5.loopback", "bluez5.profile", "api.alsa.card.name"];

fn fmt(props: &pw::spa::utils::dict::DictRef) -> String {
    KEYS.iter().filter_map(|k| props.get(k).map(|v| format!("{k}={}", redact(v)))).collect::<Vec<_>>().join(" ")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(3);
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;
    let start = Instant::now();

    // Giữ proxy và listener sống theo global id.
    let held: Rc<RefCell<HashMap<u32, Vec<Box<dyn Any>>>>> = Default::default();
    let interesting: Rc<RefCell<HashMap<u32, String>>> = Default::default();
    let weak = registry.downgrade();
    let (h2, i2) = (held.clone(), interesting.clone());
    let _listener = registry
        .add_listener_local()
        .global(move |g| {
            let Some(registry) = weak.upgrade() else { return };
            let Some(props) = g.props else { return };
            let id = g.id;
            match g.type_ {
                ObjectType::Node => {
                    let class = props.get("media.class").unwrap_or("");
                    if !(class.starts_with("Audio/Source") || class == "Audio/Duplex") { return }
                    i2.borrow_mut().insert(id, redact(props.get("node.name").unwrap_or("?")));
                    let node: Node = match registry.bind(g) { Ok(n) => n, Err(_) => return };
                    let seen = std::cell::Cell::new(false);
                    let l = node.add_listener_local().info(move |info| {
                        let Some(p) = info.props() else { return };
                        if !seen.replace(true) {
                            println!("{:7.3}s + source #{id}: {}", start.elapsed().as_secs_f64(), fmt(p));
                        }
                    }).register();
                    h2.borrow_mut().insert(id, vec![Box::new(l), Box::new(node)]);
                }
                ObjectType::Device => {
                    if props.get("media.class") != Some("Audio/Device") { return }
                    i2.borrow_mut().insert(id, redact(props.get("device.name").unwrap_or("?")));
                    println!("{:7.3}s + device #{id}: device.name={} device.api={}", start.elapsed().as_secs_f64(),
                        redact(props.get("device.name").unwrap_or("?")), props.get("device.api").unwrap_or("?"));
                }
                ObjectType::Metadata => {
                    if props.get("metadata.name") != Some("default") { return }
                    let md: Metadata = match registry.bind(g) { Ok(m) => m, Err(_) => return };
                    let l = md.add_listener_local().property(move |_subject, key, _type, value| {
                        if let Some(k) = key {
                            if k.ends_with("audio.source") {
                                println!("{:7.3}s   default: {k} = {}", start.elapsed().as_secs_f64(),
                                    redact(value.unwrap_or("-")));
                            }
                        }
                        0
                    }).register();
                    h2.borrow_mut().insert(id, vec![Box::new(l), Box::new(md)]);
                }
                _ => {}
            }
        })
        .global_remove(move |id| {
            held.borrow_mut().remove(&id);
            if let Some(name) = interesting.borrow_mut().remove(&id) {
                println!("{:7.3}s - #{id} {name}", start.elapsed().as_secs_f64());
            }
        })
        .register();

    let ml = mainloop.clone();
    let timer = mainloop.loop_().add_timer(move |_| ml.quit());
    timer.update_timer(Some(Duration::from_secs(secs.max(1))), None).into_result()?;
    mainloop.run();
    Ok(())
}
