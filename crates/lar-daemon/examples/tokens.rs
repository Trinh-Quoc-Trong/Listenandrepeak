//! In token id của từng dòng stdin, để so với bản Python.
use std::io::BufRead;
fn main() -> anyhow::Result<()> {
    let tts = lar_daemon::tts::Tts::load(std::path::Path::new(&std::env::args().nth(1).unwrap()), "maichi", 4)?;
    for l in std::io::stdin().lock().lines() { println!("{:?}", tts.token_ids(&l?)?); }
    Ok(())
}
