//! tts_bench <thư mục model> <texts.json> <thư mục ra>: đo như bench/run_tts.py, ghi WAV 16 kHz.
use lar_daemon::tts::{Flow, Tts};
use std::{path::Path, time::Instant};
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let t = Instant::now();
    let mut tts = Tts::load(Path::new(&a[1]), "maichi", 4)?;
    println!("load {} ms", t.elapsed().as_millis());
    tts.seed(1);
    let texts: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&a[2])?)?;
    let (mut first, mut rtf, mut rows) = (vec![], vec![], vec![]);
    std::fs::create_dir_all(&a[3])?;
    for (i, x) in texts.iter().enumerate() {
        let (t, mut f, mut pcm) = (Instant::now(), None, vec![]);
        tts.speak(x["text"].as_str().unwrap(), &mut |c| {
            f.get_or_insert_with(|| t.elapsed().as_secs_f64() * 1e3);
            pcm.extend_from_slice(c);
            Flow::Continue
        })?;
        let dur = pcm.len() as f64 / 48000.0;
        first.push(f.unwrap());
        rtf.push(t.elapsed().as_secs_f64() / dur);
        let p = std::fs::canonicalize(&a[3])?.join(format!("{i}.wav"));
        let s16: Vec<u8> = pcm.chunks(3).flat_map(|c| ((c.iter().sum::<f32>() / c.len() as f32).clamp(-1.0, 1.0) * 32767.0).to_i16()).collect();
        let mut w = vec![];
        w.extend(b"RIFF"); w.extend((36 + s16.len() as u32).to_le_bytes()); w.extend(b"WAVEfmt "); w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes()); w.extend(1u16.to_le_bytes()); w.extend(16000u32.to_le_bytes()); w.extend(32000u32.to_le_bytes());
        w.extend(2u16.to_le_bytes()); w.extend(16u16.to_le_bytes()); w.extend(b"data"); w.extend((s16.len() as u32).to_le_bytes()); w.extend(s16);
        std::fs::write(&p, w)?;
        rows.push(serde_json::json!({"ref": x["norm"], "wav": p, "dur": dur}));
    }
    first.sort_by(f64::total_cmp); rtf.sort_by(f64::total_cmp);
    println!("TTFA p50 {:.0} p95 {:.0} ms, RTF p50 {:.2}", first[first.len()/2], first[first.len()*95/100], rtf[rtf.len()/2]);
    std::fs::write("bench/data/tts-rust.json", serde_json::to_string(&rows)?)?;
    Ok(())
}
trait I { fn to_i16(self) -> [u8; 2]; }
impl I for f32 { fn to_i16(self) -> [u8; 2] { (self as i16).to_le_bytes() } }
