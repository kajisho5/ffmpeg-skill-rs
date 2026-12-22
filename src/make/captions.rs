//! The words on the picture. They are drawn here, letter by letter, as a film of their own: nothing
//! behind them, frame for frame as long as the clip, laid over it in the one encode. The review page
//! shows the very same pictures.

use ffskill::state::die;
use senses::breaks;
use senses::film::Film;
use senses::letters::{Ink, Letters, Line, Style, plate};
use senses::pages::{self, Page, Shape};
use senses::whisper::Word;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// The finished clip: its size, its rate as a fraction and how many frames it has.
#[derive(Clone, Copy, Debug)]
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

#[derive(Clone, Debug)]
pub struct Look {
    pub style: Style,
    pub accent: Ink,
    pub plate: Option<Ink>,
}

impl Look {
    /// `box` is letters on a dark plate; anything else is `bold`, white letters with a dark edge. In
    /// both the word being said is lit up.
    pub fn named(name: &str, size: f32) -> Look {
        let accent = Ink(255, 214, 10, 1.0);
        let style = Style::caption(size);
        if name == "box" {
            return Look {
                style: Style {
                    edge: 0.0,
                    drop_ink: Ink::NONE,
                    ..style
                },
                accent,
                plate: Some(Ink(10, 10, 12, 0.8)),
            };
        }
        Look {
            style,
            accent,
            plate: None,
        }
    }

    fn step(&self) -> f32 {
        self.style.size * 1.28
    }

    /// Room for what the letters throw around them.
    fn around(&self) -> f32 {
        let s = &self.style;
        (s.edge + s.soft * 3.0 + s.drop + s.size * 0.35).ceil()
    }
}

/// How big the letters are in this frame.
pub fn size_for(frame: &Frame, unspaced: bool) -> f32 {
    frame.width.min(frame.height) as f32 * if unspaced { 0.068 } else { 0.072 }
}

/// The words as pages. `room`: the part of the frame's width the letters may take.
pub fn pages(
    words: &[Word],
    language: &str,
    frame: &Frame,
    look: &Look,
    room: f64,
    letters: &mut Letters,
) -> Vec<Page> {
    let shape = Shape {
        // a line across a wide frame is read more slowly than a short one
        widest: (frame.width as f64 * room).min(frame.height as f64 * 0.9) as f32,
        lines: 2,
        liked: 1.5,
        longest: 3.2,
    };
    pages::pages(words, language, &shape, |t| letters.width(t, &look.style))
}

/// The size of the band the captions are drawn in.
pub fn band(frame: &Frame, look: &Look) -> (u32, u32) {
    (
        frame.width,
        ((2.0 * look.step() + 2.0 * look.around()) as u32).next_multiple_of(2),
    )
}

/// Where the top of a band `h` high goes, for its middle to be at `middle`.
pub fn top(frame: &Frame, h: u32, middle: f64) -> u32 {
    ((frame.height as f64 * middle - h as f64 / 2.0).max(0.0) as u32)
        .min(frame.height.saturating_sub(h))
        & !1
}

/// A page with its letters in place, ready to be drawn with any of its words lit up.
pub struct Set {
    lines: Vec<(Line, f32)>,
    size: (u32, u32),
    pub missing: Vec<char>,
}

/// Put a page's letters in place.
pub fn set(page: &Page, frame: &Frame, look: &Look, room: f64, letters: &mut Letters) -> Set {
    let widest = frame.width as f32 * room as f32;
    let lines: Vec<(Line, f32)> = page
        .lines
        .iter()
        .map(|l| {
            let texts: Vec<&str> = l.iter().map(|u| u.text.as_str()).collect();
            let line = letters.line(&texts, &look.style);
            // a single word wider than the room is drawn smaller
            let k = (widest * 1.04 / line.width.max(1.0)).min(1.0);
            (line, k)
        })
        .collect();
    let mut missing: Vec<char> = lines
        .iter()
        .flat_map(|l| l.0.missing.iter().copied())
        .collect();
    missing.sort_unstable();
    missing.dedup();
    Set {
        lines,
        size: band(frame, look),
        missing,
    }
}

fn blank((w, h): (u32, u32)) -> Pixmap {
    Pixmap::new(w, h).unwrap_or_else(|| die("a picture for the letters does not fit in memory"))
}

fn paint(solid: f32) -> PixmapPaint {
    PixmapPaint {
        opacity: solid,
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    }
}

/// `p` drawn `size` times as big around its middle, `solid` seen through.
fn scaled(p: &Pixmap, size: f32, solid: f32) -> Pixmap {
    let mut out = blank((p.width(), p.height()));
    let (cx, cy) = (p.width() as f32 / 2.0, p.height() as f32 / 2.0);
    let t = Transform::from_translate(cx, cy)
        .pre_scale(size, size)
        .pre_translate(-cx, -cy);
    out.draw_pixmap(0, 0, p.as_ref(), &paint(solid), t, None);
    out
}

/// The page with the unit `active` lit up.
pub fn picture(set: &Set, look: &Look, active: Option<usize>, letters: &mut Letters) -> Pixmap {
    let style = &look.style;
    let mut p = blank(set.size);
    let (w, h) = (set.size.0 as f32, set.size.1 as f32);
    let block = set.lines.len() as f32 * look.step();
    let first = h / 2.0 - block / 2.0 + look.step() * 0.5 + style.size * 0.36;
    let mut before = 0;
    for (i, (line, k)) in set.lines.iter().enumerate() {
        let y = first + i as f32 * look.step();
        let mut on = blank(set.size);
        let x = (w - line.width) / 2.0;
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
        letters.draw(&mut on, line, x, y, style, |j| {
            if Some(before + j) == active {
                look.accent
            } else {
                style.ink
            }
        });
        let (cx, cy) = (w / 2.0, y - style.size * 0.36);
        let t = Transform::from_translate(cx, cy)
            .pre_scale(*k, *k)
            .pre_translate(-cx, -cy);
        let t = if *k < 1.0 { t } else { Transform::identity() };
        p.draw_pixmap(0, 0, on.as_ref(), &paint(1.0), t, None);
        before += line.words.len();
    }
    p
}

/// What a film is written with, and what it said when it could not be.
struct Reel(Film<std::io::BufWriter<std::fs::File>>);

impl Reel {
    fn new(out: &str, size: (u32, u32), rate: (u32, u32)) -> Reel {
        let film = std::fs::File::create(out)
            .and_then(|f| Film::new(std::io::BufWriter::new(f), size.0, size.1, rate));
        Reel(film.unwrap_or_else(|e| die(format!("could not write the letters' film: {e}"))))
    }
    fn show(&mut self, p: &Pixmap, frames: u64) {
        if let Err(e) = self.0.show(p, frames as u32) {
            die(format!("could not write the letters' film: {e}"));
        }
    }
    fn finish(self) {
        if let Err(e) = self.0.finish() {
            die(format!("could not write the letters' film: {e}"));
        }
    }
}

/// What the written film holds.
pub struct Written {
    /// The box the letters fill at their widest, in the band: x, y, width, height.
    pub filled: (u32, u32, u32, u32),
    /// Letters no font of this machine has.
    pub missing: String,
}

/// Write the pages as a film the size of [`band`].
pub fn film(
    pages: &[Page],
    frame: &Frame,
    look: &Look,
    room: f64,
    letters: &mut Letters,
    out: &str,
) -> Written {
    let size = band(frame, look);
    let mut reel = Reel::new(out, size, frame.rate);
    let empty = blank(size);
    let mut missing = String::new();
    let mut seen = (size.0, 0u32, size.1, 0u32);
    let mut now = 0u64;
    for page in pages {
        let (from, to) = (frame.at(page.start).max(now), frame.at(page.end));
        if to <= from {
            continue;
        }
        reel.show(&empty, from - now);
        let set = set(page, frame, look, room, letters);
        for c in &set.missing {
            if !missing.contains(*c) {
                missing.push(*c);
            }
        }
        // the middle of a frame decides which word it shows
        let active = |n: u64| page.active(frame.seconds(n) + 0.5 * frame.seconds(1));
        let mut n = from;
        while n < to {
            let word = active(n);
            let until = (n + 1..to).find(|m| active(*m) != word).unwrap_or(to);
            let p = picture(&set, look, word, letters);
            if n == from {
                widen(&p, &mut seen);
            }
            // a new page arrives in three frames: small and faint, a little too big, right
            for (k, (big, solid)) in [(0.88f32, 0.55f32), (1.03, 1.0)].into_iter().enumerate() {
                if n == from + k as u64 && n < until && to - from > 6 {
                    reel.show(&scaled(&p, big, solid), 1);
                    n += 1;
                }
            }
            reel.show(&p, until - n);
            n = until;
        }
        now = to;
    }
    reel.show(&empty, frame.frames - now);
    reel.finish();
    let (x0, x1, y0, y1) = seen;
    Written {
        filled: (
            x0.min(x1),
            y0.min(y1),
            x1.saturating_sub(x0),
            y1.saturating_sub(y0),
        ),
        missing,
    }
}

/// Widen `seen` (x0, x1, y0, y1) to what is clearly visible in `p`.
fn widen(p: &Pixmap, seen: &mut (u32, u32, u32, u32)) {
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

/// A title over the first seconds: dark letters on light plates, one for each line.
#[derive(Clone, Debug)]
pub struct Title {
    lines: Vec<String>,
    style: Style,
    widest: f32,
    width: u32,
    /// How long it stays.
    pub frames: u64,
    /// The height of its middle, in parts of the frame.
    pub at: f64,
}

impl Title {
    /// As few lines as hold it, about equally long.
    pub fn laid_out(
        text: &str,
        language: &str,
        frame: &Frame,
        room: f64,
        letters: &mut Letters,
    ) -> Title {
        let size = frame.width.min(frame.height) as f32 * 0.074;
        let ink = Ink(20, 20, 24, 1.0);
        let style = Style {
            edge: 0.0,
            drop_ink: Ink::NONE,
            ink,
            ..Style::caption(size)
        };
        let widest =
            (frame.width as f32 * room as f32).min(frame.height as f32 * 0.95) - size * 0.7;
        let parts = breaks::pieces(text, language);
        let space = letters.width("a b", &style) - letters.width("ab", &style);
        let wide: Vec<f32> = parts
            .iter()
            .map(|p| {
                letters.width(p.trim_end(), &style) + if p.ends_with(' ') { space } else { 0.0 }
            })
            .collect();
        let total: f32 = wide.iter().sum();
        let wanted = (total / widest).ceil().max(1.0);
        let goal = (total / wanted * 1.12).min(widest);
        let mut lines = vec![String::new()];
        let mut now = 0.0;
        for (p, w) in parts.iter().zip(&wide) {
            let most = if lines.len() as f32 >= wanted {
                widest
            } else {
                goal
            };
            if now > 0.0 && now + w > most {
                lines.push(String::new());
                now = 0.0;
            }
            now += w;
            if let Some(l) = lines.last_mut() {
                l.push_str(p);
            }
        }
        for l in &mut lines {
            *l = l.trim().to_string();
        }
        Title {
            lines,
            style,
            widest,
            width: frame.width,
            frames: 0,
            at: 0.2,
        }
    }

    fn step(&self) -> f32 {
        self.style.size * 1.42
    }

    /// How tall the plates are together, in pixels.
    pub fn height(&self) -> f32 {
        self.lines.len() as f32 * self.step()
    }

    pub fn picture(&self, letters: &mut Letters) -> Pixmap {
        let (s, around) = (self.style.size, self.style.size * 0.8);
        let size = (
            self.width,
            ((self.height() + 2.0 * around) as u32).next_multiple_of(2),
        );
        let mut full = blank(size);
        for (i, l) in self.lines.iter().enumerate() {
            let line = letters.line(&[l], &self.style);
            let k = (self.widest / line.width.max(1.0)).min(1.0);
            let mut on = blank(size);
            let x = (size.0 as f32 - line.width) / 2.0;
            let y = around + (i as f32 + 0.5) * self.step() + s * 0.36;
            let white = Ink(255, 255, 255, 1.0);
            plate(
                &mut on,
                x - s * 0.35,
                y - s * 1.02,
                line.width + s * 0.7,
                self.step() + 1.0,
                s * 0.3,
                white,
            );
            letters.draw(&mut on, &line, x, y, &self.style, |_| self.style.ink);
            let (cx, cy) = (size.0 as f32 / 2.0, y - s * 0.36);
            let t = Transform::from_translate(cx, cy)
                .pre_scale(k, k)
                .pre_translate(-cx, -cy);
            full.draw_pixmap(0, 0, on.as_ref(), &paint(1.0), t, None);
        }
        full
    }

    /// Write it as a film; returns its size.
    pub fn film(&self, frame: &Frame, letters: &mut Letters, out: &str) -> (u32, u32) {
        let full = self.picture(letters);
        let size = (full.width(), full.height());
        let mut reel = Reel::new(out, size, frame.rate);
        let arrive = [(0.8, 0.5), (0.96, 0.9), (1.03, 1.0), (1.01, 1.0)];
        let leave = [0.75, 0.5, 0.25];
        let still = self
            .frames
            .saturating_sub((arrive.len() + leave.len()) as u64);
        if still > 0 {
            for (big, solid) in arrive {
                reel.show(&scaled(&full, big, solid), 1);
            }
            reel.show(&full, still);
            for solid in leave {
                reel.show(&scaled(&full, 1.0, solid), 1);
            }
        } else {
            reel.show(&full, self.frames);
        }
        reel.show(&blank(size), frame.frames - self.frames.min(frame.frames));
        reel.finish();
        size
    }
}
