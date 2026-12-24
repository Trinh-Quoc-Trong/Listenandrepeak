//! Đo STT qua transcribe.cpp: stt-bench <tên> <model.gguf> <vulkan|cpu> <vi|en|auto> [--vocab a,b] <manifest.json>...
use std::time::Instant;
use transcribe_cpp::{Backend, Model, ModelOptions, RunOptions};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn pcm(p: &str) -> R<Vec<f32>> {
    Ok(hound::WavReader::open(p)?.into_samples::<i16>().map(|s| s.map(|v| v as f32 / 32768.0)).collect::<Result<_, _>>()?)
}
fn main() -> R<()> {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let mut vocabulary = vec![];
    if let Some(i) = a.iter().position(|x| x == "--vocab") {
        vocabulary = a[i + 1].split(',').map(str::to_owned).collect();
        a.drain(i..i + 2);
    }
    let backend = if a[2] == "cpu" { Backend::Cpu } else { Backend::Vulkan };
    let t = Instant::now();
    let model = Model::load_with(&a[1], &ModelOptions { backend, ..Default::default() })?;
    let mut s = model.session()?;
    eprintln!("{} load {} ms", a[0], t.elapsed().as_millis());
    for m in &a[4..] {
        let set = std::path::Path::new(m).file_stem().unwrap().to_str().unwrap().to_owned();
        let lang = if a[3] == "auto" { None } else if set == "en" { Some("en".into()) } else { Some(a[3].clone()) };
        let o = RunOptions { language: lang, vocabulary: vocabulary.clone(), ..Default::default() };
        let mut rows: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(m)?)?;
        s.run(&pcm(rows[0]["wav"].as_str().unwrap())?, &o)?; // làm nóng
        for r in &mut rows {
            let x = pcm(r["wav"].as_str().unwrap())?;
            let t = Instant::now();
            let res = s.run(&x, &o);
            r["ms"] = (t.elapsed().as_secs_f64() * 1e3).into();
            r["hyp"] = match res { Ok(v) => v.text, Err(e) => { eprintln!("lỗi {e}"); String::new() } }.into();
        }
        std::fs::write(format!("out/{}__{set}.json", a[0]), serde_json::to_string(&rows)?)?;
    }
    Ok(())
}
