//! Đo độ trễ STT khi GPU nguội: `stt_lat <models> <auto|gpu|cpu> <giây nghỉ> <wav 16 kHz>...`
use std::{path::Path, time::{Duration, Instant}};
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let t = Instant::now();
    let mut s = lar_daemon::stt::Stt::load(Path::new(&a[1]), &a[2])?;
    println!("nạp {:?} {}", t.elapsed(), s.backend);
    for w in &a[4..] {
        std::thread::sleep(Duration::from_secs_f32(a[3].parse()?));
        // Giả lập 3 s thu âm có giữ GPU thức.
        let mut cost = vec![];
        for _ in 0..4 {
            let t = Instant::now();
            s.keep_awake();
            cost.push(t.elapsed().as_millis());
            std::thread::sleep(Duration::from_millis(700));
        }
        let b = std::fs::read(w)?;
        let i = b.windows(4).position(|x| x == b"data").unwrap() + 8;
        let pcm: Vec<f32> = b[i..].as_chunks::<2>().0.iter().map(|x| i16::from_le_bytes(*x) as f32 / 32768.0).collect();
        let t = Instant::now();
        let r = s.run(&pcm, "vi")?;
        println!("{:5.1} s audio → {:4} ms, {} ký tự, giữ thức {cost:?} ms", pcm.len() as f32 / 16000.0, t.elapsed().as_millis(), r.chars().count());
    }
    Ok(())
}
