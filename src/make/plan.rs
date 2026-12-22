//! From what is so and what is wanted to what will be done, down to the frame. Nothing is read or
//! written here, so a plan costs a moment: the review page asks for one after every press.

use super::captions::{self, Frame};
use super::edit::Edit;
use super::facts::Heard;
use super::source::Source;
use ffskill::platforms::Safe;
use ffskill::see::Seen;
use senses::breaks;
use senses::camera::{self, Path, Shot};
use senses::faces::Face;
use senses::letters::Letters;
use senses::pace::{self, Pace, Part};
use senses::pages::Page;
use senses::whisper::Word;

pub struct Plan {
    pub frame: Frame,
    /// First and last-plus-one frame of each kept piece of the source.
    pub pieces: Vec<(u64, u64)>,
    /// The same in seconds.
    pub kept: Vec<(f64, f64)>,
    pub window: Window,
    /// The faces as they stand in the finished frame, by its frame number.
    pub faces: Vec<(u64, Face)>,
    pub pages: Vec<Page>,
    pub look: captions::Look,
    /// Heights of the captions' and the title's middle, in parts of the frame.
    pub captions_at: f64,
    pub title: Option<captions::Title>,
}

/// The part of the source's picture that is shown.
pub struct Window {
    /// It moves from side to side; else up and down.
    pub across: bool,
    /// How much of the picture's width (or height) it covers.
    pub part: f64,
    pub path: Path,
}

impl Plan {
    pub fn seconds(&self) -> f64 {
        self.frame.seconds(self.frame.frames)
    }
}

/// The stretches of the source an edit keeps, before they are put on whole frames.
pub fn kept(src: &Source, h: &Heard, e: &Edit) -> Vec<(f64, f64)> {
    let plain = Pace::default();
    let pace = if e.pauses {
        Pace {
            longest: f64::INFINITY,
            ..plain
        }
    } else {
        plain
    };
    let chosen = chosen(h, e);
    if chosen.iter().all(|c| *c) {
        return if h.speech.is_empty() || e.pauses {
            vec![(0.0, src.seconds)]
        } else {
            pace::keep(&h.speech, &h.words, src.seconds, &pace)
        };
    }
    pace::keep_parts(
        &h.speech,
        &h.words,
        src.seconds,
        &pace,
        &parts(&chosen, &h.words, src.seconds),
    )
}

/// Which words stay.
pub fn chosen(h: &Heard, e: &Edit) -> Vec<bool> {
    let mut stays = vec![e.keep.is_none(); h.words.len()];
    for n in e.keep.iter().flatten() {
        if let Some(s) = h.sentences.get(n - 1) {
            stays[s.from..s.to].fill(true);
        }
    }
    for (a, b) in &e.cut {
        stays[*a..=*b].fill(false);
    }
    stays
}

/// Every run of words that stay as a part of the sound.
fn parts(stays: &[bool], words: &[Word], seconds: f64) -> Vec<Part> {
    let mut out = vec![];
    let mut i = 0;
    while i < words.len() {
        if !stays[i] {
            i += 1;
            continue;
        }
        let from = i;
        while i < words.len() && stays[i] {
            i += 1;
        }
        let (first, last) = (&words[from], &words[i - 1]);
        let before = if from > 0 { words[from - 1].end } else { 0.0 };
        let after = words.get(i).map_or(seconds, |w| w.start);
        // a word's own edges are known to a few hundredths: the middle of the gap is safe
        out.push(Part {
            start: if from > 0 {
                ((before + first.start) / 2.0).max(first.start - 0.1)
            } else {
                0.0
            },
            end: if i < words.len() {
                ((last.end + after) / 2.0).min(last.end + 0.25)
            } else {
                seconds
            },
            before,
            after,
        });
    }
    out
}

/// To whole frames; two that touch become one.
fn whole(src: &Source, kept: &[(f64, f64)]) -> Vec<(u64, u64)> {
    let last = src.frame(src.seconds).max(1);
    let mut out: Vec<(u64, u64)> = vec![];
    for (from, to) in kept {
        let (x, y) = (src.frame(*from), src.frame(*to).min(last));
        match out.last_mut() {
            Some(p) if x <= p.1 => p.1 = p.1.max(y),
            _ if y > x => out.push((x, y)),
            _ => {}
        }
    }
    if out.is_empty() {
        out.push((0, last));
    }
    out
}

/// Each face with its place and size along the way the window moves.
fn along(f: &Face, across: bool) -> Face {
    if across {
        return f.clone();
    }
    Face {
        x: f.y,
        y: f.x,
        w: f.h,
        h: f.w,
        ..f.clone()
    }
}

fn shots(src: &Source, pieces: &[(u64, u64)], seen: &Seen, e: &Edit, across: bool) -> Vec<Shot> {
    let mut out = vec![];
    let mut before = 0;
    let cuts: Vec<u64> = seen.cuts.iter().map(|t| src.frame(*t)).collect();
    let hands: Vec<(u64, u64, f64)> = e
        .look_at
        .iter()
        .map(|l| (src.frame(l.0), src.frame(l.1), l.2))
        .collect();
    for (from, to) in pieces {
        let mut edges = vec![*from, *to];
        let inner = cuts
            .iter()
            .copied()
            .chain(hands.iter().flat_map(|h| [h.0, h.1]));
        edges.extend(inner.filter(|n| from < n && n < to));
        edges.sort_unstable();
        edges.dedup();
        for w in edges.windows(2) {
            let (a, b) = (w[0], w[1]);
            let faces = |l: &ffskill::see::Look| {
                l.faces.iter().map(|f| along(f, across)).collect::<Vec<_>>()
            };
            let mut looks: Vec<(u64, Vec<Face>)> = seen
                .looks
                .iter()
                .map(|l| (src.frame(l.t), l))
                .filter(|(n, _)| a <= *n && *n < b)
                .map(|(n, l)| (before + n - from, faces(l)))
                .collect();
            if looks.is_empty() {
                // shorter than the time between two looks: the nearest one tells
                let middle = (a + b) / 2;
                let near = seen
                    .looks
                    .iter()
                    .min_by_key(|l| src.frame(l.t).abs_diff(middle));
                looks.extend(near.map(|l| (before + middle - from, faces(l))));
            }
            // a choice holds for the shot of the source it was made in
            let shot = |n: u64| cuts.iter().filter(|c| **c <= n).count();
            let who = e
                .follow
                .iter()
                .rfind(|f| shot(src.frame(f.0)) == shot(a))
                .map(|f| f.1);
            let held = hands.iter().rfind(|h| h.0 <= a && b <= h.1).map(|h| h.2);
            out.push(Shot {
                from: before + a - from,
                to: before + b - from,
                seen: looks,
                held,
                who,
            });
        }
        before += to - from;
    }
    out
}

/// The first of `places` where a band `tall` high meets no face and nothing `taken`; where all of them
/// do, the one that covers least. Everything is in parts of the frame, `span` in its frames.
fn free(
    places: &[f64],
    tall: f64,
    faces: &[(u64, Face)],
    span: (u64, u64),
    taken: Option<(f64, f64)>,
) -> f64 {
    let near: Vec<&Face> = faces
        .iter()
        .filter(|(n, _)| span.0 <= *n && *n < span.1)
        .map(|(_, f)| f)
        .collect();
    // how much of a face it lies on; a forehead or a chin just touched is no harm
    let covers = |y: f64| {
        let (a, b) = (y - tall / 2.0, y + tall / 2.0);
        let over: Vec<f64> = near
            .iter()
            .map(|f| b.min((f.y + f.h) as f64) - a.max(f.y as f64))
            .filter(|o| *o > 0.15 * tall)
            .collect();
        if taken.is_some_and(|(p, q)| b > p && a < q) {
            f64::INFINITY
        } else if 10 * over.len() > near.len() {
            over.iter().sum()
        } else {
            0.0
        }
    };
    let mut best = (places[0], covers(places[0]));
    for y in &places[1..] {
        let c = covers(*y);
        if c < best.1 {
            best = (*y, c);
        }
    }
    best.0
}

/// What of the picture's width the letters may take.
pub fn room(safe: &Safe) -> f64 {
    1.0 - 2.0 * safe.left.max(safe.right)
}

pub fn plan(src: &Source, h: &Heard, seen: &Seen, e: &Edit, letters: &mut Letters) -> Plan {
    let pieces = whole(src, &kept(src, h, e));
    let kept: Vec<(f64, f64)> = pieces
        .iter()
        .map(|p| (src.time(p.0), src.time(p.1)))
        .collect();
    let frames: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    let (w, hh) = e.size();
    let frame = Frame {
        width: w,
        height: hh,
        rate: src.rate,
        frames,
    };
    let fps = src.rate.0 as f64 / src.rate.1 as f64;

    // the largest window of the frame's shape inside the picture
    let shape = (w as f64 / hh as f64) / (src.shown.0 as f64 / src.shown.1 as f64);
    let (across, part) = if shape <= 1.0 {
        (true, shape)
    } else {
        (false, 1.0 / shape)
    };
    let shots = shots(src, &pieces, seen, e, across);
    let path = camera::plan(&shots, part, fps);
    let faces: Vec<(u64, Face)> = shots
        .iter()
        .flat_map(|s| s.seen.iter())
        .flat_map(|(n, faces)| {
            let edge = camera::at(&path.moves, *n) as f32;
            faces.iter().map(move |f| {
                let mut f = f.clone();
                (f.x, f.w) = ((f.x - edge) / part as f32, f.w / part as f32);
                (*n, along(&f, across))
            })
        })
        .filter(|(_, f)| f.x < 1.0 && f.x + f.w > 0.0 && f.y < 1.0 && f.y + f.h > 0.0)
        .collect();

    // the words on the finished clip's clock, as they should be written
    let stays = chosen(h, e);
    let words: Vec<Word> = h
        .words
        .iter()
        .enumerate()
        .filter(|(i, x)| {
            stays[*i]
                && kept
                    .iter()
                    .any(|k| x.start < k.1 && k.0 < x.end.max(x.start + 0.01))
        })
        .filter_map(|(i, x)| {
            let text = e.fix.get(&i).cloned().unwrap_or_else(|| x.text.clone());
            (!text.trim().is_empty()).then(|| Word {
                text,
                start: pace::moved_near(x.start, &kept),
                end: pace::moved_near(x.end, &kept),
                sure: x.sure,
            })
        })
        .collect();
    let safe = e.safe();
    let unspaced = breaks::unspaced(&h.language);
    let size = captions::size_for(&frame, unspaced);
    let mut look = captions::Look::named(&e.style, size);
    if let Some(a) = e.accent() {
        look.accent = a;
    }
    let pages = if e.captions && !words.is_empty() {
        captions::pages(&words, &h.language, &frame, &look, room(&safe), letters)
    } else {
        vec![]
    };
    let upright = hh > w;
    let tall = 2.6 * size as f64 / hh as f64;
    let low = 1.0 - safe.bottom - tall / 2.0 - 0.005;
    let captions_at = e.captions_at.unwrap_or_else(|| {
        let places = if upright && safe.bottom > 0.1 {
            [0.68, low, 0.62]
        } else {
            [low, low - 0.03, low - 0.06]
        };
        free(&places, tall, &faces, (0, frames), None)
    });
    let title = e
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|t| {
            let mut title =
                captions::Title::laid_out(t.trim(), &h.language, &frame, room(&safe), letters);
            title.frames = frame.at(3.0).min(frames);
            let taken =
                (!pages.is_empty()).then_some((captions_at - tall / 2.0, captions_at + tall / 2.0));
            let tall = title.height() as f64 / hh as f64;
            let top = safe.top + tall / 2.0 + 0.01;
            title.at = e.title_at.unwrap_or_else(|| {
                let places = if upright {
                    [top, 0.46, 0.54, 0.24]
                } else {
                    [top, low, 0.5, 0.3]
                };
                free(&places, tall, &faces, (0, title.frames), taken)
            });
            title
        });
    Plan {
        frame,
        pieces,
        kept,
        window: Window { across, part, path },
        faces,
        pages,
        look,
        captions_at,
        title,
    }
}
