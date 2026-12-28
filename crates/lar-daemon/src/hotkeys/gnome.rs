//! Phím tắt tùy chỉnh của GNOME, cho phiên Wayland chưa có portal GlobalShortcuts.
//!
//! GNOME chạy `lar key <việc>` khi nhấn, chạy lại theo autorepeat khi giữ, và không báo khi nhả.
use super::{End, KEYS, Keys, pretty, repeat_delay, show};
use crate::app::App;
use anyhow::{Context, Result};
use lar_core::log;
use std::{process::Command, sync::Arc};
use tokio::sync::mpsc::UnboundedReceiver;

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST: &str = "custom-keybindings";

fn gsettings(args: &[&str]) -> Result<String> {
    let o = Command::new("gsettings").args(args).output().context("gsettings")?;
    anyhow::ensure!(o.status.success(), "gsettings {}: {}", args[0], String::from_utf8_lossy(&o.stderr).trim());
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned())
}
fn unquote(s: &str) -> &str {
    s.trim_matches(|c| c == '\'' || c == '"')
}
fn list() -> Result<Vec<String>> {
    Ok(parse_list(&gsettings(&["get", SCHEMA, LIST])?))
}
/// "['/a/', '/b/']" hoặc "@as []".
fn parse_list(s: &str) -> Vec<String> {
    s.split('\'').skip(1).step_by(2).map(str::to_owned).collect()
}
fn set_list(l: &[String]) -> Result<()> {
    gsettings(&["set", SCHEMA, LIST, &format!("[{}]", l.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", "))]).map(drop)
}
fn item(path: &str) -> String {
    format!("{SCHEMA}.custom-keybinding:{path}")
}
fn get(path: &str, key: &str) -> String {
    gsettings(&["get", &item(path), key]).map(|s| unquote(&s).to_owned()).unwrap_or_default()
}
fn path(id: &str) -> String {
    format!("/org/gnome/settings-daemon/plugins/media-keys/{LIST}/listenandrepeak-{id}/")
}
/// Phím do app này tạo, hoặc do người dùng tự gán cho `lar`.
fn job(command: &str) -> Option<&'static str> {
    let mut w = command.split_whitespace();
    let exe = w.next()?;
    if exe != "lar" && !exe.ends_with("/lar") {
        return None;
    }
    let id = w.next().map(|a| if a == "key" { w.next().unwrap_or("") } else { a })?;
    KEYS.iter().map(|k| k.0).find(|k| *k == id && w.next().is_none())
}

pub fn available() -> bool {
    list().is_ok()
}

/// Gỡ phím của app khỏi GNOME, để một lần bấm không chạy hai lần.
pub fn remove() {
    let Ok(all) = list() else { return };
    let (ours, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| job(&get(p, "command")).is_some());
    if ours.is_empty() {
        return;
    }
    log!("gỡ {} phím tắt GNOME cũ", ours.len());
    if let Err(e) = set_list(&rest) {
        log!("không gỡ được: {e:#}");
    }
    for p in ours {
        let _ = gsettings(&["reset-recursively", &item(&p)]);
    }
}

/// Tạo phím còn thiếu. Phím người dùng đã đổi trong Cài đặt thì giữ nguyên.
fn bind() -> Result<Vec<(String, String)>> {
    let exe = std::env::current_exe()?.display().to_string();
    let mut all = list()?;
    let mut out = vec![];
    for (id, what, key) in KEYS {
        let old: Vec<String> = all.iter().filter(|p| job(&get(p, "command")) == Some(id)).cloned().collect();
        let p = path(id);
        let key = old.first().map(|o| get(o, "binding")).unwrap_or_else(|| {
            let (mods, k) = key.rsplit_once('+').unwrap_or(("", key));
            mods.split('+').map(|m| match m { "CTRL" => "<Control>", "ALT" => "<Alt>", _ => "<Shift>" }).collect::<String>() + k
        });
        for (k, v) in [("name", what), ("command", &format!("{exe} key {id}")), ("binding", &key)] {
            if get(&p, k) != v {
                gsettings(&["set", &item(&p), k, v])?;
            }
        }
        if old != [p.clone()] {
            all.retain(|x| !old.contains(x));
            all.push(p);
            set_list(&all)?;
        }
        out.push((id.to_owned(), pretty(&key)));
    }
    Ok(out)
}

pub async fn session(app: &Arc<App>, cmd: &mut UnboundedReceiver<String>) -> Result<End> {
    let bound = bind()?;
    log!("phím tắt GNOME: {bound:?}");
    show(app, bound);
    let mut keys = Keys::new(app, repeat_delay(), false);
    loop {
        tokio::select! {
            Some(id) = cmd.recv() => keys.down(&id),
            _ = keys.wait() => keys.tick(),
            _ = app.ask_hotkeys.notified() => {
                show(app, bind()?);
                // Người dùng đổi phím ở đây.
                if let Ok(mut c) = Command::new("gnome-control-center").arg("keyboard").spawn() {
                    std::thread::spawn(move || c.wait());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nhan_ra_phim_cua_minh() {
        assert_eq!(job("/usr/bin/lar key speak"), Some("speak"));
        assert_eq!(job("/usr/bin/lar dictate"), Some("dictate"));
        assert_eq!(job("lar speak"), Some("speak"));
        assert_eq!(job("lar speak xin chào"), None);
        assert_eq!(job("/usr/bin/solar speak"), None);
        assert_eq!(job("flameshot gui"), None);
        assert_eq!(job(""), None);
    }
    #[test]
    fn doc_danh_sach_cua_gsettings() {
        assert_eq!(parse_list("@as []"), Vec::<String>::new());
        assert_eq!(parse_list("['/a/0/', '/a/1/']"), ["/a/0/", "/a/1/"]);
    }
}
