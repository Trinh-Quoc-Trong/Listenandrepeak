//! Trạng thái mic: lịch sử dùng lưu trên đĩa, cộng danh sách đang cắm.
use lar_core::log;
use crate::audio::Source;
use lar_core::{config::write_atomic, ipc::MicInfo, mic};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_USES: usize = 200;
/// Mic câm được thử lại sau 10 phút.
const SILENT_FOR: u64 = 600;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    connected_at: u64,
    uses: Vec<u64>,
    #[serde(skip)]
    silent_at: Option<u64>,
}

pub struct Mics {
    path: PathBuf,
    log: BTreeMap<String, Entry>,
    now: Vec<Source>,
    current: Option<String>,
    /// Lần liệt kê đầu tiên không tính là "vừa cắm".
    started: bool,
}

pub fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Mics {
    pub fn load(path: PathBuf) -> Mics {
        let log = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Mics { path, log, now: vec![], current: None, started: false }
    }

    /// Gọi khi đã liệt kê xong lúc khởi động.
    pub fn settled(&mut self) {
        self.started = true;
    }

    pub fn update(&mut self, sources: Vec<Source>, t: u64) {
        for s in &sources {
            let known = self.now.iter().any(|o| o.id == s.id);
            let e = self.log.entry(s.id.clone()).or_default();
            if !known && (self.started || e.connected_at == 0) {
                e.connected_at = t;
                e.silent_at = None;
            }
        }
        log!("mic đang có: {:?}", sources.iter().map(|s| &s.id).collect::<Vec<_>>());
        self.now = sources;
        self.save();
    }

    fn scored(&self, pinned: &str, t: u64) -> Vec<mic::Mic> {
        self.now
            .iter()
            .map(|s| {
                let e = self.log.get(&s.id);
                mic::Mic {
                    id: s.id.clone(),
                    kind: s.kind,
                    usable: true,
                    silent: e.and_then(|e| e.silent_at).is_some_and(|x| t.saturating_sub(x) < SILENT_FOR),
                    pinned: s.id == pinned,
                    used_days_ago: e.map_or(vec![], |e| e.uses.iter().map(|u| t.saturating_sub(*u) as f64 / 86400.0).collect()),
                    connected_at: e.filter(|_| s.kind != mic::Kind::Builtin).map(|e| e.connected_at),
                }
            })
            .collect()
    }

    pub fn choose(&mut self, pinned: &str, t: u64) -> Option<Source> {
        self.current = mic::choose(&self.scored(pinned, t), self.current.as_deref());
        self.now.iter().find(|s| Some(&s.id) == self.current.as_ref()).cloned()
    }

    pub fn list(&mut self, pinned: &str, t: u64) -> Vec<MicInfo> {
        let active = self.choose(pinned, t).map(|s| s.id);
        let sc = mic::scores(&self.scored(pinned, t));
        let mut v: Vec<MicInfo> = self
            .now
            .iter()
            .map(|s| MicInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                score: sc.iter().find(|x| x.0 == s.id).map_or(0.0, |x| x.1),
                active: Some(&s.id) == active.as_ref(),
            })
            .collect();
        v.sort_by(|a, b| b.score.total_cmp(&a.score));
        v
    }

    /// Chỉ tính là "đã dùng" khi có tiếng nói.
    pub fn used(&mut self, id: &str, t: u64) {
        let e = self.log.entry(id.into()).or_default();
        e.uses.push(t);
        let extra = e.uses.len().saturating_sub(MAX_USES);
        e.uses.drain(..extra);
        e.silent_at = None;
        self.save();
    }
    pub fn silent(&mut self, id: &str, t: u64) {
        self.log.entry(id.into()).or_default().silent_at = Some(t);
    }
    fn save(&mut self) {
        // Thiết bị đã rút mà chưa từng dùng thì không cần nhớ.
        self.log.retain(|id, e| !e.uses.is_empty() || self.now.iter().any(|s| s.id == *id));
        if let Ok(b) = serde_json::to_vec_pretty(&self.log)
            && let Err(e) = write_atomic(&self.path, &b)
        {
            log!("không lưu được lịch sử mic: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lar_core::mic::Kind;
    fn s(id: &str, kind: Kind) -> Source {
        Source { id: id.into(), name: id.into(), kind }
    }
    #[test]
    fn cam_mic_moi_va_nho_qua_lan_khoi_dong() {
        let p = std::env::temp_dir().join(format!("lar-mics-{}/m.json", std::process::id()));
        let (pci, usb, bt) = (s("pci", Kind::Builtin), s("usb", Kind::Usb), s("bt", Kind::Bluetooth));
        let mut m = Mics::load(p.clone());
        m.update(vec![pci.clone()], 1000);
        m.settled();
        assert_eq!(m.choose("", 1000).unwrap().id, "pci");
        m.update(vec![pci.clone(), usb.clone()], 2000);
        assert_eq!(m.choose("", 2000).unwrap().id, "usb");
        for i in 0..5 {
            m.used("usb", 2000 + i);
        }
        m.update(vec![pci.clone(), usb.clone(), bt.clone()], 3000);
        assert_eq!(m.choose("", 3000).unwrap().id, "usb", "mic quen thắng mic vừa kết nối");
        assert_eq!(m.choose("pci", 3000).unwrap().id, "pci", "mic ghim luôn thắng");
        m.update(vec![pci.clone()], 4000);
        assert_eq!(m.choose("", 4000).unwrap().id, "pci");
        // Khởi động lại: thời điểm kết nối cũ được giữ.
        let mut m = Mics::load(p.clone());
        m.update(vec![pci.clone(), usb.clone(), bt], 9000);
        assert_eq!(m.choose("", 9000).unwrap().id, "usb");
        m.silent("usb", 9000);
        assert_ne!(m.choose("", 9001).unwrap().id, "usb");
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
