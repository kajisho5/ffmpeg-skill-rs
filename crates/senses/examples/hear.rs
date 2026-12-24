//! hear MODEL_FOLDER FILE.f32 [LANGUAGE [BEFORE]]: the words in raw 16 kHz mono f32 samples, as if the
//! text BEFORE had been said just before. LANGUAGE `-` finds it out.
use senses::whisper::Listener;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let l = Listener::open(std::path::Path::new(&a[1])).unwrap();
    let before = |_: &str| a.get(4).cloned().unwrap_or_default();
    eprintln!("open {:.2?}", t.elapsed());
    let raw = std::fs::read(&a[2]).unwrap();
    let pcm: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let t = std::time::Instant::now();
    let h = l
        .listen_after(
            &pcm,
            a.get(3).map(String::as_str).filter(|l| *l != "-"),
            before,
            |s, _| eprintln!("  heard to {s:.1} s"),
        )
        .unwrap();
    eprintln!(
        "{} words, {}, {:.2?} for {:.1} s",
        h.words.len(),
        h.language,
        t.elapsed(),
        pcm.len() as f64 / 16000.0
    );
    println!(
        "{}",
        h.words
            .iter()
            .map(|w| format!("{:.2}-{:.2} {} ({:.2})", w.start, w.end, w.text, w.sure))
            .collect::<Vec<_>>()
            .join(" | ")
    );
}
