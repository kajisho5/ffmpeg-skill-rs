//! The captions of a job as a film of their own: letters with nothing behind them, frame for frame
//! as long as the video.

use ffskill::state::die;
use senses::film::Film;
use senses::letters::{Ink, Letters, Line, Style, plate};
use senses::pages::{self, Page, Shape};
use senses::whisper::Word;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// The frame the captions are for.
#[derive(Clone, Copy)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rate: (u32, u32),
    pub frames: u64,
}

impl Frame {
    pub fn seconds(&self, frame: u64) -> f64 {
        frame as f64 * self.rate.1 as f64 / self.rate.0 as f64
    }
    pub fn at(&self, seconds: f64) -> u64 {
        ((seconds * self.rate.0 as f64 / self.rate.1 as f64)
            .round()
            .max(0.0) as u64)
            .min(self.frames)
    }
}

pub struct Look {
    pub style: Style,
    pub accent: Ink,
    pub plate: Option<Ink>,
}

impl Look {
    /// `bold` (white, the word being said lit up) or `box` (the same on a dark plate).
    pub fn named(name: &str, size: f32) -> Option<Look> {
        let accent = Ink(255, 214, 10, 1.0);
        let style = Style::caption(size);
        Some(match name {
            "bold" => Look {
                style,
                accent,
                plate: None,
            },
            "box" => Look {
                style: Style {
                    edge: 0.0,
                    drop_ink: Ink::NONE,
                    ..style
                },
                accent,
                plate: Some(Ink(10, 10, 12, 0.8)),
            },
            _ => return None,
        })
    }
}

pub struct Made {
    /// Where the film's top left corner goes in the frame.
    pub at: (u32, u32),
    pub pages: Vec<Page>,
    /// The box the letters fill in the frame at their widest: x, y, width, height.
    pub letters: (u32, u32, u32, u32),
    pub missing: String,
}

/// How big the letters are in a frame this wide.
pub fn size_for(frame: &Frame, unspaced: bool) -> f32 {
    frame.width.min(frame.height) as f32 * if unspaced { 0.068 } else { 0.072 }
}

/// Draw `words` (on the finished video's clock) into the film `out`. `room`: the part of the frame's
/// width the letters may take. `middle`: the height their middle is put at, 0 the top and 1 the
/// bottom.
pub fn draw(
    words: &[Word],
    language: &str,
    frame: &Frame,
    look: &Look,
    room: f64,
    middle: f64,
    out: &str,
) -> Option<Made> {
    let mut letters = Letters::new(language, &[]);
    let style = look.style.clone();
    let shape = Shape {
        widest: frame.width as f32 * room as f32,
        lines: 2,
        liked: 1.5,
        longest: 3.2,
    };
    let pages = pages::pages(words, language, &shape, |t| letters.width(t, &style));
    if pages.is_empty() {
        return None;
    }
    let step = style.size * 1.28;
    let around = (style.edge + style.soft * 3.0 + style.drop + style.size * 0.35).ceil();
    let (w, h) = (
        frame.width,
        ((2.0 * step + 2.0 * around) as u32).next_multiple_of(2),
    );
    let top = ((frame.height as f64 * middle - h as f64 / 2.0).max(0.0) as u32)
        .min(frame.height.saturating_sub(h))
        & !1;
    let failed =
        |e: std::io::Error| -> ! { die(format!("could not write the captions' film: {e}")) };
    let file = std::fs::File::create(out).unwrap_or_else(|e| failed(e));
    let mut film =
        Film::new(std::io::BufWriter::new(file), w, h, frame.rate).unwrap_or_else(|e| failed(e));
    let empty = Pixmap::new(w, h)?;
    let mut missing = String::new();
    let mut seen = (w, 0u32, h, 0u32);
    let mut now = 0u64;
    let show = |film: &mut Film<_>, p: &Pixmap, n: u64| {
        film.show(p, n as u32).unwrap_or_else(|e| failed(e));
    };
    for page in &pages {
        let (from, to) = (frame.at(page.start).max(now), frame.at(page.end));
        if to <= from {
            continue;
        }
        show(&mut film, &empty, from - now);
        let mut lines: Vec<(Line, f32)> = page
            .lines
            .iter()
            .map(|l| {
                let texts: Vec<&str> = l.iter().map(|u| u.text.as_str()).collect();
                let line = letters.line(&texts, &style);
                (line, 1.0)
            })
            .collect();
        for (l, k) in &mut lines {
            for c in &l.missing {
                if !missing.contains(*c) {
                    missing.push(*c);
                }
            }
            // a single word wider than the room is drawn smaller
            *k = (shape.widest * 1.04 / l.width.max(1.0)).min(1.0);
        }
        let block = lines.len() as f32 * step;
        let first = h as f32 / 2.0 - block / 2.0 + step * 0.5 + style.size * 0.36;
        let mut draw_state = |active: Option<usize>| -> Pixmap {
            let mut p = empty.clone();
            let mut before = 0;
            for (i, (line, k)) in lines.iter().enumerate() {
                let n = line.words.len();
                let y = first + i as f32 * step;
                let mut on = Pixmap::new(w, h).unwrap_or_else(|| empty.clone());
                let x = (w as f32 - line.width) / 2.0;
                if let Some(ink) = look.plate {
                    let (s, side) = (style.size, style.size * 0.32);
                    plate(
                        &mut on,
                        x - side,
                        y - s * 0.95,
                        line.width + 2.0 * side,
                        s * 1.3,
                        s * 0.26,
                        ink,
                    );
                }
                letters.draw(&mut on, line, x, y, &style, |j| {
                    if Some(before + j) == active {
                        look.accent
                    } else {
                        style.ink
                    }
                });
                let t = if *k < 1.0 {
                    let (cx, cy) = (w as f32 / 2.0, y - style.size * 0.36);
                    Transform::from_translate(cx, cy)
                        .pre_scale(*k, *k)
                        .pre_translate(-cx, -cy)
                } else {
                    Transform::identity()
                };
                p.draw_pixmap(0, 0, on.as_ref(), &smooth(1.0), t, None);
                before += n;
            }
            p
        };
        let mut n = from;
        while n < to {
            // the middle of a frame decides which word it shows
            let active = page.active(frame.seconds(n) + 0.5 * frame.seconds(1));
            let mut until = n + 1;
            while until < to && page.active(frame.seconds(until) + 0.5 * frame.seconds(1)) == active
            {
                until += 1;
            }
            let picture = draw_state(active);
            if n == from {
                bounds(&picture, &mut seen);
            }
            // a new page arrives in three frames: small and faint, a little too big, right
            for (k, (size, solid)) in [(0.88f32, 0.55f32), (1.03, 1.0)].into_iter().enumerate() {
                if n == from + k as u64 && n < until && to - from > 6 {
                    let mut p = empty.clone();
                    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
                    let t = Transform::from_translate(cx, cy)
                        .pre_scale(size, size)
                        .pre_translate(-cx, -cy);
                    p.draw_pixmap(0, 0, picture.as_ref(), &smooth(solid), t, None);
                    show(&mut film, &p, 1);
                    n += 1;
                }
            }
            show(&mut film, &picture, until - n);
            n = until;
        }
        now = to;
    }
    show(&mut film, &empty, frame.frames - now);
    film.finish().unwrap_or_else(|e| failed(e));
    let (x0, x1, y0, y1) = seen;
    Some(Made {
        at: (0, top),
        pages,
        letters: (x0, top + y0, x1.saturating_sub(x0), y1.saturating_sub(y0)),
        missing,
    })
}

fn smooth(solid: f32) -> PixmapPaint {
    PixmapPaint {
        opacity: solid,
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    }
}

/// Widen `seen` (x0, x1, y0, y1) to what is clearly visible in `p`.
fn bounds(p: &Pixmap, seen: &mut (u32, u32, u32, u32)) {
    let w = p.width();
    for (i, c) in p.pixels().iter().enumerate() {
        if c.alpha() > 200 {
            let (x, y) = (i as u32 % w, i as u32 / w);
            seen.0 = seen.0.min(x);
            seen.1 = seen.1.max(x + 1);
            seen.2 = seen.2.min(y);
            seen.3 = seen.3.max(y + 1);
        }
    }
}
