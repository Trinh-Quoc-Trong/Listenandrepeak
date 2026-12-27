//! Các bản đã đọc, lưu trên đĩa để nghe lại mà không phải chạy model.
//!
//! Mỗi bản có hai file: `<id>.opus` (audio) và `<id>.json` (text, giọng, độ dài).
//! File `.json` được ghi sau cùng, nên bản nào có `.json` thì audio của nó đã đủ.
use lar_core::log;
use crate::clip::Clip;
use anyhow::{Context, Result};
use lar_core::{config::write_atomic, ipc::HistoryItem};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub const LIMIT: u64 = 200 * 1000 * 1000;

#[derive(Clone, Serialize, Deserialize)]
struct Meta {
    #[serde(skip)]
    id: u64,
    #[serde(skip)]
    bytes: u64,
    text: String,
    voice: String,
    /// Giây Unix của lần đọc gần nhất.
    at: u64,
    ms: u64,
    chunks_done: usize,
    /// Bản cũ chưa có trường này.
    #[serde(default)]
    marks: Vec<usize>,
    complete: bool,
}

pub struct History {
    dir: PathBuf,
    limit: u64,
    /// Mới nhất đứng đầu.
    items: Vec<Meta>,
    last_id: u64,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl History {
    pub fn load(dir: PathBuf, limit: u64) -> History {
        let mut h = History { dir, limit, items: vec![], last_id: 0 };
        for e in fs::read_dir(&h.dir).into_iter().flatten().flatten() {
            let p = e.path();
            let id = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok());
            let ext = p.extension().and_then(|s| s.to_str());
            let (Some(id), Some(ext @ ("json" | "opus" | "tmp"))) = (id, ext) else { continue };
            // Phần còn lại của một lần ghi dở: thiếu file kia thì bỏ.
            let other = p.with_extension(if ext == "json" { "opus" } else { "json" });
            if ext == "tmp" || !other.exists() {
                let _ = fs::remove_file(&p);
                continue;
            }
            if ext != "json" {
                continue;
            }
            match fs::read(&p).map_err(anyhow::Error::from).and_then(|b| Ok(serde_json::from_slice::<Meta>(&b)?)) {
                Ok(mut m) => {
                    m.id = id;
                    m.bytes = size(&p) + size(&other);
                    h.last_id = h.last_id.max(id);
                    h.items.push(m);
                }
                Err(e) => {
                    log!("bỏ bản đọc hỏng {id}: {e:#}");
                    let _ = fs::remove_file(&p);
                    let _ = fs::remove_file(&other);
                }
            }
        }
        h.sort();
        h.prune();
        h
    }
    fn sort(&mut self) {
        self.items.sort_by_key(|m| std::cmp::Reverse((m.at, m.id)));
    }
    fn path(&self, id: u64, ext: &str) -> PathBuf {
        self.dir.join(format!("{id}.{ext}"))
    }

    pub fn new_id(&mut self) -> u64 {
        self.last_id = now_ms().max(self.last_id + 1);
        self.last_id
    }

    pub fn save(&mut self, c: &Clip) -> Result<()> {
        if c.chunks_done() == 0 {
            return Ok(());
        }
        let ogg = c.write_ogg(vec![])?;
        let m = Meta {
            id: c.id,
            bytes: 0,
            text: c.text.clone(),
            voice: c.voice.clone(),
            at: now_ms() / 1000,
            ms: c.ready_ms(),
            chunks_done: c.chunks_done(),
            marks: c.marks(),
            complete: c.complete(),
        };
        // Text người dùng đọc là dữ liệu riêng: chỉ mình họ được mở thư mục này.
        fs::create_dir_all(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        }
        let r = write_atomic(&self.path(c.id, "opus"), &ogg).and_then(|()| self.write_meta(&m));
        if let Err(e) = r {
            self.erase(c.id);
            self.items.retain(|x| x.id != c.id);
            return Err(e).context("không lưu được bản đọc");
        }
        let bytes = size(&self.path(c.id, "opus")) + size(&self.path(c.id, "json"));
        self.items.retain(|x| x.id != c.id);
        self.items.push(Meta { bytes, ..m });
        self.sort();
        self.prune();
        Ok(())
    }
    fn write_meta(&self, m: &Meta) -> std::io::Result<()> {
        write_atomic(&self.path(m.id, "json"), &serde_json::to_vec(m).map_err(std::io::Error::other)?)
    }

    /// Xóa bản cũ nhất cho đến khi tổng dung lượng dưới giới hạn. Luôn giữ bản mới nhất.
    fn prune(&mut self) {
        while self.items.len() > 1 && self.bytes() > self.limit {
            if let Some(m) = self.items.pop() {
                self.erase(m.id);
            }
        }
    }
    fn erase(&self, id: u64) {
        for ext in ["json", "opus"] {
            let _ = fs::remove_file(self.path(id, ext));
        }
    }

    pub fn open(&mut self, id: u64) -> Result<Clip> {
        let m = self.items.iter().find(|m| m.id == id).cloned().context("bản đọc này đã bị xóa")?;
        let r = fs::File::open(self.path(id, "opus"))
            .map_err(anyhow::Error::from)
            .and_then(|f| Clip::from_ogg(id, m.text, m.voice, m.chunks_done, m.marks, std::io::BufReader::new(f)));
        if r.is_err() {
            self.delete(id);
        }
        r.context("file nghe lại bị hỏng, app đã xóa nó")
    }
    pub fn find(&self, text: &str, voice: &str) -> Option<u64> {
        self.items.iter().find(|m| m.voice == voice && m.text == text).map(|m| m.id)
    }
    /// Đưa lên đầu danh sách khi người dùng đọc lại đúng text đó.
    pub fn touch(&mut self, id: u64) {
        let Some(m) = self.items.iter_mut().find(|m| m.id == id) else { return };
        m.at = now_ms() / 1000;
        let m = m.clone();
        if let Err(e) = self.write_meta(&m) {
            log!("không cập nhật được bản đọc: {e}");
        }
        // Cùng một giây thì so theo `id`, nên phải đưa lên đầu trực tiếp.
        self.items.retain(|x| x.id != id);
        self.items.insert(0, m);
    }
    pub fn delete(&mut self, id: u64) {
        self.erase(id);
        self.items.retain(|m| m.id != id);
    }
    pub fn clear(&mut self) {
        for m in std::mem::take(&mut self.items) {
            self.erase(m.id);
        }
    }
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|m| m.bytes).sum()
    }
    pub fn list(&self) -> Vec<HistoryItem> {
        self.items
            .iter()
            .map(|m| HistoryItem { id: m.id, title: title(&m.text), voice: m.voice.clone(), at: m.at, ms: m.ms, complete: m.complete })
            .collect()
    }
}

fn size(p: &std::path::Path) -> u64 {
    fs::metadata(p).map_or(0, |m| m.len())
}

/// Một dòng ngắn để hiện trong danh sách.
pub fn title(text: &str) -> String {
    let mut s = String::new();
    for w in text.split_whitespace() {
        if !s.is_empty() {
            s.push(' ');
        }
        s.push_str(w);
        if s.chars().count() > 160 {
            return s.chars().take(160).collect::<String>() + "…";
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::tests::made;
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lar-hist-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }
    #[test]
    fn luu_mo_lai_va_tim_theo_text() {
        let d = dir("a");
        let mut h = History::load(d.clone(), LIMIT);
        let id = h.new_id();
        h.save(&made(id, "Xin chào.", 1.0)).unwrap();
        let mut h = History::load(d.clone(), LIMIT);
        assert_eq!(h.list().len(), 1);
        assert_eq!(h.find("Xin chào.", "maichi"), Some(id));
        assert_eq!(h.find("Xin chào.", "giahuy"), None);
        assert_eq!(h.open(id).unwrap().ready_ms(), 1000);
        assert!(h.new_id() > id);
        h.clear();
        assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn qua_gioi_han_thi_xoa_ban_cu_nhat() {
        let d = dir("b");
        let mut h = History::load(d.clone(), LIMIT);
        let ids: Vec<u64> = (0..5).map(|_| h.new_id()).collect();
        for (i, id) in ids.iter().enumerate() {
            h.save(&made(*id, &format!("Câu {i}."), 1.0)).unwrap();
        }
        let one = h.bytes() / 5;
        // Đọc lại câu cũ nhất thì nó không còn là bản cũ nhất.
        h.touch(ids[0]);
        h.limit = one * 3 + one / 2;
        h.prune();
        let left: Vec<u64> = h.list().iter().map(|x| x.id).collect();
        assert_eq!(left, [ids[0], ids[4], ids[3]]);
        assert!(h.bytes() <= h.limit);
        h.limit = 1;
        h.save(&made(9_999_999_999_999, "Bản quá lớn.", 1.0)).unwrap();
        assert_eq!(h.list().len(), 1, "luôn giữ bản vừa đọc");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn file_hong_hoac_ghi_do_khong_lam_hong_danh_sach() {
        let d = dir("c");
        let mut h = History::load(d.clone(), LIMIT);
        let (a, b, c) = (h.new_id(), h.new_id(), h.new_id());
        for id in [a, b, c] {
            h.save(&made(id, &format!("Câu {id}."), 0.5)).unwrap();
        }
        fs::remove_file(h.path(a, "json")).unwrap();
        fs::write(h.path(b, "json"), "{hỏng").unwrap();
        fs::write(h.path(c, "opus"), "OggS rác").unwrap();
        fs::write(d.join("ghi-chu.txt"), "file lạ").unwrap();
        let mut h = History::load(d.clone(), LIMIT);
        assert_eq!(h.list().iter().map(|x| x.id).collect::<Vec<_>>(), [c]);
        assert!(h.open(c).is_err());
        assert!(h.list().is_empty());
        assert!(d.join("ghi-chu.txt").exists(), "không xóa file không phải của app");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn thu_muc_chi_doc_thi_bao_loi() {
        let d = dir("d");
        fs::write(&d, "không phải thư mục").unwrap();
        let mut h = History::load(d.clone(), LIMIT);
        assert!(h.save(&made(1, "Câu.", 0.5)).is_err());
        assert!(h.list().is_empty());
        fs::remove_file(d).unwrap();
    }
}
