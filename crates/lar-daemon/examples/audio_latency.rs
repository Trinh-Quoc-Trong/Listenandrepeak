//! Độ trễ khứ hồi của lớp âm thanh: phát tiếng click vào `lar-feed`, nghe lại qua `lar-mic`.
//!   LAR_TEST_SINK=lar-feed tests/sandbox.sh env LAR_TEST_SINK=lar-feed target/release/examples/audio_latency
use lar_daemon::audio::{Audio, PLAY_RATE};
use std::{thread::sleep, time::{Duration, Instant}};

fn stats(what: &str, mut v: Vec<f64>) {
    v.sort_by(f64::total_cmp);
    println!("{what}: p50 {:.0} ms, p95 {:.0} ms, max {:.0} ms ({} lần)", v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1], v.len());
}

fn main() -> anyhow::Result<()> {
    let audio = Audio::start(|_| {})?;
    sleep(Duration::from_millis(500));
    let click: Vec<f32> = (0..PLAY_RATE / 10).map(|i| (i as f32 * 0.13).sin() * 0.5).collect();
    let (mut open, mut cold, mut warm) = (vec![], vec![], vec![]);
    for i in 0..15 {
        let t = Instant::now();
        let r = audio.record("lar-mic");
        r.rx.recv_timeout(Duration::from_secs(3))?;
        open.push(t.elapsed().as_secs_f64() * 1e3);
        sleep(Duration::from_millis(300));
        // Lần đầu: loa vừa nghỉ. Lần hai: loa đang mở.
        for v in [&mut cold, &mut warm] {
            while r.rx.try_recv().is_ok() {}
            let t = Instant::now();
            audio.begin();
            audio.push(&click, &|| false);
            loop {
                let (at, pcm) = r.rx.recv_timeout(Duration::from_secs(3))?;
                if pcm.iter().any(|x| x.abs() > 0.05) {
                    v.push((at - t).as_secs_f64() * 1e3);
                    break;
                }
            }
            sleep(Duration::from_millis(400 + fastrand::u64(0..40)));
        }
        audio.stop_record(&r);
        if i < 14 { sleep(Duration::from_millis(if i % 3 == 0 { 5500 } else { 200 })) }
    }
    stats("mở mic đến khúc đầu", open);
    stats("phát đến lúc app nghe thấy, loa vừa nghỉ", cold);
    stats("phát đến lúc app nghe thấy, loa đang mở", warm);
    Ok(())
}
