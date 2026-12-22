//! letters BACKGROUND.png OUT.png LANGUAGE "line one|line two" ACTIVE_WORD STYLE [FONT]: one caption over a picture.
use senses::letters::{Ink, Letters, Style, plate};
use tiny_skia::Pixmap;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut on = Pixmap::decode_png(&std::fs::read(&a[1]).unwrap()).unwrap();
    let t = std::time::Instant::now();
    let mut l = Letters::new(
        &a[3],
        &[
            "/tmp/claude-0/-home-user-ffmpeg-skill/a72671d8-6f4b-55d8-a7e0-cf4a2d328e78/scratchpad/v5/fonts",
        ],
    );
    eprintln!("fonts {:.1?}", t.elapsed());
    let cjk = senses::breaks::unspaced(&a[3]);
    let size = on.width() as f32 * if cjk { 0.068 } else { 0.072 };
    let mut s = Style::caption(size);
    if let Some(f) = a.get(7) {
        s.family = f.clone();
    }
    let active: usize = a[5].parse().unwrap();
    let accent = Ink::hex("#ffd60a").unwrap();
    let t = std::time::Instant::now();
    let mut n = 0;
    for (i, text) in a[4].split('|').enumerate() {
        let words = if cjk {
            senses::breaks::pieces(text, &a[3])
        } else {
            text.split_inclusive(' ').map(String::from).collect()
        };
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let line = l.line(&words, &s);
        if !line.missing.is_empty() {
            eprintln!("missing {:?}", line.missing);
        }
        let x = (on.width() as f32 - line.width) / 2.0;
        let y = on.height() as f32 * 0.66 + i as f32 * size * 1.28;
        let here = active.checked_sub(n).filter(|k| *k < words.len());
        n += words.len();
        match a[6].as_str() {
            "pill" => {
                if let Some(k) = here {
                    let (from, to) = line.words[k];
                    plate(
                        &mut on,
                        x + from - size * 0.16,
                        y - size * 0.86,
                        to - from + size * 0.32,
                        size * 1.14,
                        size * 0.22,
                        Ink::hex("#6d5dfc").unwrap(),
                    );
                }
                l.draw(&mut on, &line, x, y, &s, |_| Ink::WHITE);
            }
            "box" => {
                plate(
                    &mut on,
                    x - size * 0.3,
                    y - size * 0.92,
                    line.width + size * 0.6,
                    size * 1.26,
                    size * 0.24,
                    Ink(10, 10, 12, 0.78),
                );
                s.edge = 0.0;
                s.drop_ink = Ink::NONE;
                l.draw(&mut on, &line, x, y, &s, |w| {
                    if Some(w) == here { accent } else { Ink::WHITE }
                });
            }
            _ => l.draw(&mut on, &line, x, y, &s, |w| {
                if Some(w) == here { accent } else { Ink::WHITE }
            }),
        }
    }
    eprintln!("drawn {:.1?}", t.elapsed());
    std::fs::write(&a[2], on.encode_png().unwrap()).unwrap();
}
