//! Đo bằng đúng code của app: tách đoạn, `Tts`, `Stt`, bộ lọc im lặng.
//!   bench stt <models> <auto|cpu> <ra.json> <tập.json>...     nhận dạng các tập có sẵn
//!   bench tts <models> <giọng> <texts.json> <ra.json> [wav/]  đọc từng câu rồi cho STT nghe lại
use lar_core::text;
use lar_daemon::{
    stt::{Stt, has_speech},
    tts::{Flow, Tts},
};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Instant};

fn read_wav(p: &str) -> anyhow::Result<Vec<f32>> {
    let b = fs::read(p)?;
    let i = b.windows(4).position(|x| x == b"data").unwrap() + 8;
    Ok(b[i..].as_chunks::<2>().0.iter().map(|x| i16::from_le_bytes(*x) as f32 / 32768.0).collect())
}
fn write_wav(p: &Path, pcm: &[f32], rate: u32) -> std::io::Result<()> {
    let n = pcm.len() as u32 * 2;
    let mut w = vec![];
    w.extend(b"RIFF");
    w.extend((36 + n).to_le_bytes());
    w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    w.extend(rate.to_le_bytes());
    w.extend((rate * 2).to_le_bytes());
    w.extend(b"\x02\0\x10\0data");
    w.extend(n.to_le_bytes());
    w.extend(pcm.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    fs::write(p, w)
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let models = Path::new(&a[2]);
    match a[1].as_str() {
        "stt" => {
            let mut stt = Stt::load(models, &a[3])?;
            let mut out = vec![];
            for f in &a[5..] {
                let rows: Vec<Value> = serde_json::from_slice(&fs::read(f)?)?;
                for r in rows {
                    let pcm = read_wav(r["wav"].as_str().unwrap())?;
                    let lang = if r["set"] == "en" { "en" } else { "vi" };
                    let t = Instant::now();
                    let hyp = if has_speech(&pcm) { stt.run(&pcm, lang)? } else { String::new() };
                    out.push(json!({"set": r["set"], "ref": r["ref"], "hyp": hyp, "ms": ms(t), "dur": pcm.len() as f64 / 16e3}));
                }
            }
            println!("{}: {} clip", stt.backend, out.len());
            fs::write(&a[4], serde_json::to_vec(&out)?)?;
        }
        "tts" => {
            let mut tts = Tts::load(&models.join("zerotts"), &a[3], 4)?;
            tts.seed(1);
            let mut judges = [Stt::load(models, "gpu")?, Stt::load(models, "cpu")?];
            let rows: Vec<Value> = serde_json::from_slice(&fs::read(&a[4])?)?;
            let mut out = vec![];
            for (i, x) in rows.iter().enumerate() {
                let (t, mut first, mut pcm) = (Instant::now(), None, vec![]);
                for c in text::chunks(x["text"].as_str().unwrap()) {
                    tts.speak(&c, &mut |p| {
                        first.get_or_insert_with(|| ms(t));
                        pcm.extend_from_slice(p);
                        Flow::Continue
                    })?;
                }
                let made = ms(t);
                let k16: Vec<f32> = pcm.chunks(3).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
                let hyp: Vec<String> = judges.iter_mut().map(|s| s.run(&k16, "vi")).collect::<Result<_, _>>()?;
                if let Some(d) = a.get(6) {
                    fs::create_dir_all(d)?;
                    write_wav(&Path::new(d).join(format!("{}-{i:02}.wav", a[3])), &pcm, 48_000)?;
                }
                let dur = pcm.len() as f64 / 48e3;
                out.push(json!({"text": x["text"], "ref": x["text"], "en": x["en"], "hyp": hyp, "first_ms": first, "rtf": made / 1e3 / dur, "dur": dur}));
            }
            println!("{}: {} câu", a[3], out.len());
            fs::write(&a[5], serde_json::to_vec(&out)?)?;
        }
        _ => anyhow::bail!("xem đầu file"),
    }
    Ok(())
}
