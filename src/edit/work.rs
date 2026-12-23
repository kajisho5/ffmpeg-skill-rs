//! From wishes to frames: which frames of each input, the frame they are shown in, and what of the
//! file can be taken over as it is.

use super::out::{self, Kind};
use super::wish::{Fit, Input, Size, Wish, usual};
use crate::make::cache::Cache;
use crate::make::facts;
use crate::make::listen;
use crate::make::sound;
use crate::make::source::Source;
use editing::captions::Frame;
use editing::edit::Edit;
use editing::facts::{Face, Seen};
use editing::pace::{self, Pace};
use editing::plan::{Window, framed, whole};
use ffskill::state::{die, die_hint, note, st};
use senses::voice;

/// How a part's picture fills the frame.
pub enum Shown {
    /// The window of it that is shown; None while it is not looked for yet ([`look`]).
    Window(Option<Window>),
    /// All of it: scaled to the frame, whose shape it has or is given.
    All,
    Bars,
    Blur,
}

pub struct Part {
    pub src: Source,
    /// First and last-plus-one frame of each stretch used, on the source's own grid.
    pub pieces: Vec<(u64, u64)>,
    /// How many frames of the output it fills.
    pub frames: u64,
    pub shown: Shown,
}

impl Part {
    /// The stretches in seconds of the source.
    pub fn stretches(&self) -> Vec<(f64, f64)> {
        self.pieces
            .iter()
            .map(|p| (self.src.time(p.0), self.src.time(p.1)))
            .collect()
    }
}

pub struct Work {
    pub kind: Kind,
    pub output: String,
    pub parts: Vec<Part>,
    pub frame: Frame,
    /// The picture, or the sound, needs no encoding.
    pub keep_picture: bool,
    pub keep_sound: bool,
    pub did: Vec<String>,
    /// The faces as they stand in the output's frame, by its frame number: letters keep off them.
    pub faces: Vec<(u64, Face)>,
}

/// What was looked for in the pictures: the window of each cropped input, and the faces in the output.
#[derive(Default)]
pub struct Looked {
    windows: Vec<Option<Window>>,
    faces: Vec<(u64, Face)>,
}

impl Work {
    pub fn seconds(&self) -> f64 {
        self.frame.seconds(self.frame.frames)
    }
    /// It is one input from its beginning to its end, at its own speed.
    fn whole(&self, w: &Wish) -> bool {
        let p = &self.parts[0];
        self.parts.len() == 1
            && w.speed == 1.0
            && p.pieces.len() == 1
            && p.pieces[0].0 == 0
            && p.pieces[0].1 >= p.src.frame(p.src.seconds)
    }
}

fn clock(t: f64) -> String {
    if t < 60.0 {
        return format!("{t:.1} s");
    }
    format!("{}:{:04.1}", (t / 60.0) as u64, t % 60.0)
}

/// The stretches of an input that are used.
fn stretches(w: &Wish, i: &Input, src: &Source, did: &mut Vec<String>) -> Vec<(f64, f64)> {
    let end = src.seconds;
    let mut kept = i.only.clone();
    if let Some(n) = w.last {
        kept = vec![((end - n).max(0.0), end)];
    } else if w.from.is_some() || w.to.is_some() || w.long.is_some() {
        let from = w.from.unwrap_or(0.0);
        let to = w.to.or(w.long.map(|l| from + l)).unwrap_or(end);
        kept = vec![(from, to)];
    }
    if let Some(k) = kept.iter().find(|k| k.0 >= end) {
        die_hint(
            format!(
                "{} begins at {}, and {} is over at {}",
                "the stretch",
                clock(k.0),
                i.path,
                clock(end)
            ),
            "ffmpeg-skill probe FILE shows its length",
        );
    }
    // a hundredth over the end is a rounding, more is worth a word
    if let Some(k) = kept.iter().find(|k| k.1 > end + 0.05) {
        note(format!(
            "{} ends at {}, before the {} asked for",
            i.path,
            clock(end),
            clock(k.1)
        ));
    }
    if kept.is_empty() {
        kept.push((0.0, end));
    } else if kept.len() == 1 {
        did.push(format!(
            "{} to {} of {}",
            clock(kept[0].0),
            clock(kept[0].1.min(end)),
            clock(end)
        ));
    } else {
        did.push(format!("{} stretches of {}", kept.len(), clock(end)));
    }
    if !w.cut.is_empty() {
        for (a, b) in &w.cut {
            kept = kept
                .into_iter()
                .flat_map(|k| [(k.0, k.1.min(*a)), (k.0.max(*b), k.1)])
                .filter(|k| k.1 - k.0 > 0.01)
                .collect();
        }
        let out: f64 = w.cut.iter().map(|c| c.1.min(end) - c.0.min(end)).sum();
        did.push(format!("took out {out:.1} s"));
    }
    if w.no_pauses && src.sound {
        let pcm = sound::for_the_ear(src, None);
        let said = pace::sounding(&pcm, &voice::chances(&pcm));
        if said.is_empty() {
            note("there is nothing to hear in this sound: no pause was taken out");
        } else {
            let before: f64 = kept.iter().map(|k| k.1.min(end) - k.0).sum();
            let talk = pace::keep(&said, &[], end, &Pace::default());
            kept = kept
                .iter()
                .flat_map(|k| {
                    talk.iter()
                        .map(|t| (t.0.max(k.0), t.1.min(k.1)))
                        .collect::<Vec<_>>()
                })
                .filter(|k| k.1 - k.0 > 0.01)
                .collect();
            let after: f64 = kept.iter().map(|k| k.1 - k.0).sum();
            did.push(format!("took {:.1} s of pauses out", before - after));
        }
    }
    kept
}

fn even(v: f64) -> u32 {
    ((v / 2.0).round() * 2.0).max(2.0) as u32
}

/// The output's frame for a picture shown `sw` x `sh`, and how the picture goes into it.
fn frame_for(w: &Wish, (sw, sh): (f64, f64)) -> ((u32, u32), Fit) {
    let own = sw / sh;
    // a size that is asked for in full is a shape already
    let full = matches!(w.size, Some(Size::Exact(..)));
    let asked = w
        .shape
        .or_else(|| w.place.filter(|_| !full).and_then(|p| shape_of(p.frame)));
    let ratio = asked.map_or(own, |s| s.0 as f64 / s.1 as f64);
    let size = match w.size {
        Some(Size::Exact(a, b)) => (even(a as f64), even(b as f64)),
        Some(Size::Short(n)) if ratio >= 1.0 => (even(n as f64 * ratio), even(n as f64)),
        Some(Size::Short(n)) => (even(n as f64), even(n as f64 / ratio)),
        Some(Size::Width(n)) => (even(n as f64), even(n as f64 / ratio)),
        Some(Size::Height(n)) => (even(n as f64 * ratio), even(n as f64)),
        Some(Size::Part(p)) => {
            let (a, b) = inside(sw, sh, ratio);
            (even(a * p), even(b * p))
        }
        None => {
            let (a, b) = inside(sw, sh, ratio);
            match asked.and_then(usual) {
                // the size such a frame is delivered in, unless that only blows a small picture up
                Some(u) if w.place.is_some() || u.0 as f64 <= 2.0 * a => u,
                _ => (even(a), even(b)),
            }
        }
    };
    let fit = w.fit.unwrap_or(if full && w.shape.is_none() {
        Fit::Bars
    } else {
        Fit::Crop
    });
    (size, fit)
}

fn shape_of(name: &str) -> Option<(u32, u32)> {
    let (a, b) = name.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// The largest frame of a shape inside a picture.
fn inside(sw: f64, sh: f64, ratio: f64) -> (f64, f64) {
    if sw / sh > ratio {
        (sh * ratio, sh)
    } else {
        (sw, sw / ratio)
    }
}

/// The picture as it is shown after it is turned.
fn turned(w: &Wish, src: &Source) -> (i64, i64) {
    let (a, b) = src.shown;
    if w.turn % 180 == 90 { (b, a) } else { (a, b) }
}

pub fn plan(w: &Wish) -> Work {
    let output = w.output.clone().unwrap_or_else(|| {
        let first = &w.inputs[0].path;
        let stem = ffskill::captions::splitext_root(first);
        let own = out::ext(first);
        let ext = match &w.ext {
            Some(e) => e.clone(),
            None if w.at.is_some() => "jpg".into(),
            None if out::kind(first) == Some(Kind::Video) => own,
            None => "mp4".into(),
        };
        format!("{stem}_edit.{ext}")
    });
    let kind = out::kind(&output).unwrap_or_else(|| {
        die_hint(
            format!("{output} does not say what to make"),
            "its extension does: mp4, mov, mkv, webm, gif, jpg, png, webp, mp3, m4a, wav, flac, ogg, opus",
        )
    });
    let mut did = vec![];
    let sources: Vec<Source> = w.inputs.iter().map(|i| Source::any(&i.path)).collect();
    let pictured = kind != Kind::Sound;
    if pictured && let Some(s) = sources.iter().find(|s| s.shown.0 == 0) {
        die_hint(
            format!("{} has no picture", s.path),
            "a sound goes into .mp3, .m4a or .wav, or under a video with --audio",
        );
    }
    // the first input's frame and rate are the output's
    let lead = &sources[0];
    let shown = turned(w, lead);
    let (size, fit) = if pictured {
        frame_for(w, (shown.0 as f64, shown.1 as f64))
    } else {
        ((2, 2), Fit::Stretch)
    };
    let mut rate = w.fps.as_ref().map_or(lead.rate, |f| {
        let (n, d) = f
            .exact
            .unwrap_or_else(|| ffskill::decision::exact_rate(f.value));
        (n as u32, d as u32)
    });
    if kind == Kind::Gif && w.fps.is_none() {
        rate = (12, 1);
    }
    let size = if kind == Kind::Gif && w.size.is_none() && size.0 > 480 {
        (480, even(480.0 * size.1 as f64 / size.0 as f64))
    } else {
        size
    };
    let mut parts = vec![];
    for (i, src) in w.inputs.iter().zip(sources) {
        let mut pieces = if kind == Kind::Still || src.still {
            let at =
                w.at.or(w.from)
                    .unwrap_or(if src.still { 0.0 } else { src.seconds / 2.0 });
            if at > src.seconds + 0.05 && !src.still {
                die(format!(
                    "{} is over at {}: there is no picture at {}",
                    i.path,
                    clock(src.seconds),
                    clock(at)
                ));
            }
            let n = src.frame(at).min(src.frame(src.seconds).saturating_sub(1));
            vec![(n, n + 1)]
        } else {
            whole(&src, &stretches(w, i, &src, &mut did))
        };
        if pieces.is_empty() {
            die("nothing is left of the video");
        }
        let mut n: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
        if src.still && kind != Kind::Still {
            // a picture stands for three seconds, or as long as it is asked to
            let long = i.only.first().map_or(3.0, |o| o.1 - o.0);
            n = src.frame(long).max(1);
            pieces = vec![(0, n)];
        }
        let seconds = src.time(n) / w.speed;
        let frames = if kind == Kind::Still {
            1
        } else {
            (seconds * rate.0 as f64 / rate.1 as f64).round().max(1.0) as u64
        };
        let shown = if pictured {
            shown_as(w, &src, size, fit)
        } else {
            Shown::All
        };
        parts.push(Part {
            src,
            pieces,
            frames,
            shown,
        });
    }
    let frame = Frame {
        width: size.0,
        height: size.1,
        rate,
        frames: parts.iter().map(|p| p.frames).sum(),
    };
    let mut work = Work {
        kind,
        output,
        parts,
        frame,
        faces: vec![],
        keep_picture: false,
        keep_sound: false,
        did,
    };
    keep(w, &mut work);
    if w.captions.as_deref() == Some("auto") {
        can_listen(w, &work);
    }
    work
}

/// Words that have to be heard need something to hear and something that hears. Said before anything
/// is made, and in a dry run too.
fn can_listen(w: &Wish, work: &Work) {
    if w.audio.is_none() && !work.parts.iter().any(|p| p.src.sound) {
        die_hint(
            "--captions auto writes what is said, and there is no sound here",
            "--captions FILE.srt",
        );
    }
    if listen::model(None).is_none() {
        die_hint(
            "there is no speech model on this machine yet, so nothing can be written down",
            "ffmpeg-skill setup speech, or --captions FILE.srt",
        );
    }
}

/// Look at the pictures, where a wish needs that: a frame that follows a face, or letters that keep
/// off one.
pub fn look(w: &Wish, work: &Work) -> Looked {
    let frame = (work.frame.width, work.frame.height);
    let mut out = Looked::default();
    let mut before = 0;
    for p in &work.parts {
        let cropped = matches!(p.shown, Shown::Window(None));
        let written = w.title.is_some() || w.captions.is_some();
        let seen = if (cropped && !w.centre || written)
            && w.turn == 0
            && !p.src.still
            && p.src.seconds >= 0.5
            && !st().dry_run
        {
            facts::seen(&p.src, &p.stretches(), &Cache::about(&p.src.path, true))
        } else {
            Seen::default()
        };
        let mut clip = p.src.clip.clone();
        clip.shown = turned(w, &p.src);
        let nobody = Seen::default();
        let (window, mut faces) = framed(
            &clip,
            &p.pieces,
            if w.centre { &nobody } else { &seen },
            &Edit::default(),
            frame,
        );
        if !cropped {
            // the whole picture is shown: where it lies in the frame, in parts of that
            let (own, wanted) = (
                clip.shown.0 as f64 / clip.shown.1 as f64,
                frame.0 as f64 / frame.1 as f64,
            );
            let (kx, ky) = match p.shown {
                Shown::All => (1.0, 1.0),
                _ if own > wanted => (1.0, wanted / own),
                _ => (own / wanted, 1.0),
            };
            let (dx, dy) = ((1.0 - kx) / 2.0, (1.0 - ky) / 2.0);
            let place = |v: f32, k: f64, d: f64| (v as f64 * k + d) as f32;
            let mut frames = 0;
            faces.clear();
            for (a, b) in &p.pieces {
                for l in &seen.looks {
                    let n = p.src.frame(l.t);
                    if *a <= n && n < *b {
                        faces.extend(l.faces.iter().map(|f| {
                            let f = Face {
                                x: place(f.x, kx, dx),
                                y: place(f.y, ky, dy),
                                w: f.w * kx as f32,
                                h: f.h * ky as f32,
                                ..f.clone()
                            };
                            (frames + n - a, f)
                        }));
                    }
                }
                frames += b - a;
            }
        }
        // from the source's frames to the output's
        let all: u64 = p.pieces.iter().map(|x| x.1 - x.0).sum();
        let k = p.frames as f64 / all.max(1) as f64;
        out.faces.extend(
            faces
                .into_iter()
                .map(|(n, f)| (before + (n as f64 * k) as u64, f)),
        );
        out.windows.push(cropped.then_some(window));
        before += p.frames;
    }
    out
}

impl Work {
    pub fn settle(&mut self, w: &Wish, looked: Looked) {
        for (p, win) in self.parts.iter_mut().zip(looked.windows) {
            if win.is_some() {
                p.shown = Shown::Window(win);
            }
        }
        self.faces = looked.faces;
        say(w, self);
    }
}

fn shown_as(w: &Wish, src: &Source, (fw, fh): (u32, u32), fit: Fit) -> Shown {
    let (sw, sh) = turned(w, src);
    let (own, wanted) = (sw as f64 / sh as f64, fw as f64 / fh as f64);
    // 854x480 is 16:9 to everybody
    if (own / wanted - 1.0).abs() < 0.01 {
        return Shown::All;
    }
    match fit {
        Fit::Stretch => Shown::All,
        Fit::Bars => Shown::Bars,
        Fit::Blur => Shown::Blur,
        Fit::Crop => Shown::Window(None),
    }
}

/// What can be taken over without encoding it again.
fn keep(w: &Wish, work: &mut Work) {
    let whole = work.kind != Kind::Still && work.whole(w);
    let p = &work.parts[0];
    let same_frame = (work.frame.width as i64, work.frame.height as i64) == p.src.shown
        && matches!(p.shown, Shown::All);
    work.keep_picture = whole
        && work.kind == Kind::Video
        && same_frame
        && w.turn == 0
        && w.mirror == (false, false)
        && w.fps.is_none()
        && !w.gray
        && w.captions.is_none()
        && w.title.is_none()
        && w.logo.is_none()
        && w.fade == (0.0, 0.0)
        && w.most_bytes.is_none()
        && w.crf.is_none()
        && w.preset.is_none()
        && !w.smaller
        && !p.src.still
        && out::holds_picture(&work.output, &p.src);
    work.keep_sound = whole
        && matches!(work.kind, Kind::Video | Kind::Sound)
        && p.src.sound
        && !w.mute
        && w.gain == 0.0
        && w.lufs.is_none()
        && w.place.is_none()
        && w.audio.is_none()
        && w.music.is_none()
        && w.fade == (0.0, 0.0)
        && w.most_bytes.is_none()
        && out::holds_sound(&work.output, &p.src);
}

/// What was done, in the fewest words that tell it.
fn say(w: &Wish, work: &mut Work) {
    let shown = turned(w, &work.parts[0].src);
    let mut did = std::mem::take(&mut work.did);
    if work.parts.len() > 1 {
        did.insert(0, format!("joined {} files", work.parts.len()));
    }
    let f = &work.frame;
    if work.kind != Kind::Sound && (f.width as i64, f.height as i64) != shown {
        let how = match &work.parts[0].shown {
            Shown::Window(Some(win)) if win.path.with_face > 0 => {
                format!(
                    ", the face in it in {} of {} looks",
                    win.path.in_frame, win.path.with_face
                )
            }
            Shown::Window(_) => ", cropped to the middle".to_string(),
            Shown::Bars => ", with bars".into(),
            Shown::Blur => ", with its own picture blurred at the sides".into(),
            Shown::All => String::new(),
        };
        did.push(format!(
            "{}x{} from {}x{}{how}",
            f.width, f.height, shown.0, shown.1
        ));
    }
    if w.turn > 0 {
        did.push(format!("turned by {} degrees", w.turn));
    }
    if w.speed != 1.0 {
        did.push(format!("{}x speed", ffskill::py::g(w.speed)));
    }
    work.did = did;
}
