//! `make short`: someone talking becomes a vertical clip people watch to the end.
//!
//! 1. Listen: where is speech, which words, when.
//! 2. Cut: pauses come down to a breath.
//! 3. Look: where is the speaker's face, where do shots change.
//! 4. Frame: a 9:16 window that keeps the face inside.
//! 5. Write the captions as a film of their own.
//! 6. Encode once: picture, captions and sound together.
//! 7. Check the written file.

use super::cache::{Cache, short as few};
use super::{captions, listen, picture, sound};
use ffskill::analysis::{display_size, square_pixels};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use ffskill::decision::fps_value;
use ffskill::emit::emit;
use ffskill::probe::{Role, probe};
use ffskill::runner::{ffmpeg_base, make_temp_dir, refuse_env, remove_temp_dir, run_ffmpeg};
use ffskill::see;
use ffskill::state::{die, die_hint, info, note, st};
use senses::camera::{self, Move, Shot};
use senses::faces::{Face, Finder};
use senses::pace::{self, Pace, Part};
use senses::sentences::{self, Sentence};
use senses::voice;
use senses::whisper::Word;
use serde_json::{Value, json};

const TOOL: &str = "make short";
/// Looks at the picture per second.
const LOOKS: f64 = 5.0;

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(
            &["-o", "--output"],
            "output",
            Ty::Str,
            "the finished clip (default: NAME_short.mp4 beside the source)",
            Val::None,
        ),
        choice(
            &["--for"],
            "platform",
            &["shorts", "reels", "tiktok"],
            "shorts",
        ),
        opt(
            &["--captions"],
            "captions",
            Ty::Str,
            "a cue file (.srt, .vtt) to use instead of listening, or off",
            Val::None,
        ),
        opt(
            &["--language"],
            "language",
            Ty::Str,
            "the language spoken, as a code (en, ja); found out when left out",
            Val::None,
        ),
        opt(
            &["--model"],
            "model",
            Ty::Str,
            "the speech model: base, small, or a folder",
            Val::None,
        ),
        choice(&["--style"], "style", &["bold", "box"], "bold"),
        opt(
            &["--title"],
            "title",
            Ty::Str,
            "a line shown over the first seconds",
            Val::None,
        ),
        opt(
            &["--max-seconds"],
            "max_seconds",
            Ty::Float,
            "the longest the clip may be (1 to 600; default: what the platform takes)",
            Val::None,
        ),
        opt(
            &["--keep"],
            "keep",
            Ty::Str,
            "the sentences to keep, by number: 1-4,7",
            Val::None,
        ),
        opt(
            &["--drop"],
            "drop",
            Ty::Str,
            "the sentences to leave out, by number",
            Val::None,
        ),
        opt(
            &["--sentences"],
            "sentences",
            Ty::Flag,
            "only list what is said, numbered, and write nothing",
            Val::Bool(false),
        ),
        opt(
            &["--no-picture"],
            "no_picture",
            Ty::Flag,
            "do not write the before and after picture",
            Val::Bool(false),
        ),
        opt(
            &["--details"],
            "details",
            Ty::Flag,
            "say everything: each condition, each caption, the commands",
            Val::Bool(false),
        ),
        opt(
            &["--no-cache"],
            "no_cache",
            Ty::Flag,
            "listen and look again, and keep nothing",
            Val::Bool(false),
        ),
        opt(
            &["--keep-pauses"],
            "keep_pauses",
            Ty::Flag,
            "leave the pauses in",
            Val::Bool(false),
        ),
        opt(
            &["--lufs"],
            "lufs",
            Ty::Float,
            "loudness in LUFS (-30 to -5)",
            Val::Float(-14.0),
        ),
        choice(
            &["--preset"],
            "preset",
            &ffskill::decision::X264_PRESETS,
            "veryfast",
        ),
    ];
    o.extend(common(18));
    o
}

/// How long each step took, on stderr, when `FFMPEG_SKILL_TIMES` is set: for whoever makes it faster.
struct Clock(Option<std::time::Instant>);

impl Clock {
    fn start() -> Clock {
        Clock(std::env::var_os("FFMPEG_SKILL_TIMES").map(|_| std::time::Instant::now()))
    }
    fn lap(&mut self, step: &str) {
        if let Some(t) = &mut self.0 {
            eprintln!("  {:6.2} s  {step}", t.elapsed().as_secs_f64());
            *t = std::time::Instant::now();
        }
    }
}

/// The source as this job needs it.
struct Source {
    path: String,
    meta: Value,
    shown: (i64, i64),
    rate: (u32, u32),
    seconds: f64,
    sound: bool,
}

impl Source {
    fn frame(&self, t: f64) -> u64 {
        (t * self.rate.0 as f64 / self.rate.1 as f64)
            .round()
            .max(0.0) as u64
    }
    fn time(&self, frame: u64) -> f64 {
        frame as f64 * self.rate.1 as f64 / self.rate.0 as f64
    }
}

/// The frame rate to deliver: the source's own as a fraction, 60 at most, a round one when the
/// source's wavers.
fn rate_of(v: &Value) -> (u32, u32) {
    let fps = v["fps"].as_f64().filter(|f| *f > 1.0).unwrap_or(30.0);
    let read = |k: &str| {
        let t = v[k].as_str()?;
        let (n, d) = t.split_once('/')?;
        let (n, d): (u32, u32) = (n.parse().ok()?, d.parse().ok()?);
        (d > 0 && n > 0).then_some((n, d))
    };
    let wavers = v["variable_frame_rate_suspected"] == true;
    if !wavers
        && let Some((n, d)) = read("r_frame_rate").or_else(|| read("avg_frame_rate"))
        && (n as f64 / d as f64 - fps).abs() < 0.01
        && fps <= 60.01
    {
        return (n, d);
    }
    let known = [
        (24000, 1001),
        (24, 1),
        (25, 1),
        (30000, 1001),
        (30, 1),
        (50, 1),
        (60000, 1001),
        (60, 1),
    ];
    let near = known.into_iter().min_by(|a, b| {
        let off = |r: &(u32, u32)| (r.0 as f64 / r.1 as f64 - fps.min(60.0)).abs();
        off(a).total_cmp(&off(b))
    });
    match near {
        // a phone's 29.6 on average is 30 with frames missing
        Some((n, d)) if (n as f64 / d as f64 - fps.min(60.0)).abs() < 1.6 => (n, d),
        _ => fps_value(&format!("{}", fps.min(60.0)))
            .ok()
            .and_then(|r| r.exact)
            .and_then(|(n, d)| Some((u32::try_from(n).ok()?, u32::try_from(d).ok()?)))
            .unwrap_or((30, 1)),
    }
}

fn source(path: &str) -> Source {
    let meta = probe(path, Role::Input);
    let v = &meta["video"];
    if v.is_null() {
        die("this file has no picture; make short needs a video of someone talking");
    }
    let shown = display_size(v);
    let seconds = meta["duration"]
        .as_f64()
        .or(v["duration"].as_f64())
        .unwrap_or(0.0);
    if shown.0 < 16 || shown.1 < 16 || seconds < 0.5 {
        die(format!(
            "there is not enough here to make a clip of: {}x{}, {seconds:.2} s",
            shown.0, shown.1
        ));
    }
    let (rate, sound) = (rate_of(v), !meta["audio"].is_null());
    Source {
        path: path.into(),
        shown,
        rate,
        seconds,
        sound,
        meta,
    }
}

/// `between(n,a,b)*value` for each stretch, added up: one flat sum, so its length never makes it too
/// deep for ffmpeg to read.
fn sum(parts: impl Iterator<Item = String>) -> String {
    let all: Vec<String> = parts.collect();
    if all.is_empty() {
        "0".into()
    } else {
        all.join("+")
    }
}

fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

/// Where the crop's left edge is, in pixels of a picture `width` wide, as an expression of the
/// frame's number.
fn left_edge(moves: &[Move], width: f64) -> String {
    let still = moves.iter().all(|m| m.x0 == moves[0].x0 && m.x1 == m.x0);
    if still {
        return number((moves[0].x0 * width).round());
    }
    sum(moves.iter().map(|m| {
        let (a, b, last) = (m.x0 * width, m.x1 * width, m.to - 1);
        let on = format!("between(n,{},{last})", m.from);
        if m.x0 == m.x1 || m.to <= m.from + 1 {
            format!("{on}*{}", number(a))
        } else {
            let each = (b - a) / (m.to - m.from) as f64;
            format!("{on}*({}+(n-{})*{each:.6})", number(a), m.from)
        }
    }))
}

/// The longest clip each app takes, in seconds, and what covers its picture (parts of the frame).
fn app(name: &str) -> (f64, ffskill::platforms::Safe) {
    let safe = ffskill::platforms::frame_and_safe(name).map(|f| f.1);
    let most = match name {
        "tiktok" => 600.0,
        _ => 180.0,
    };
    (
        most,
        safe.unwrap_or(ffskill::platforms::Safe {
            top: 0.15,
            bottom: 0.22,
            left: 0.06,
            right: 0.17,
        }),
    )
}

/// What there is to hear: the words, where somebody speaks, and who wrote the words down.
struct Heard {
    words: Vec<Word>,
    speech: Vec<(f64, f64)>,
    language: String,
    from: String,
    /// The words are known (heard or given), even if there are none.
    known: bool,
}

fn heard(src: &Source, asked: Option<&str>, a: &ffskill::args::Parsed, cache: &Cache) -> Heard {
    let language = a.str("language").filter(|l| !l.is_empty());
    let mut out = Heard {
        words: vec![],
        speech: vec![],
        language: String::new(),
        from: String::new(),
        known: false,
    };
    let off = asked == Some("off");
    let file = asked.filter(|_| !off);
    let model = if file.is_some() {
        None
    } else {
        listen::model(a.str("model").filter(|m| !m.is_empty()).as_deref())
    };
    if file.is_none()
        && model.is_none()
        && let Some(m) = a.str("model").filter(|m| !m.is_empty())
    {
        die_hint(
            format!("the speech model {m:?} is not here"),
            format!("ffmpeg-skill setup speech --model {m}"),
        );
    }
    if src.sound {
        let on = json!({"model": model.as_ref().map(|m| &m.0), "language": language});
        if let Some(kept) = cache.get("heard", &on)
            && let Some(h) = from_json(&kept)
        {
            out = h;
        } else {
            let pcm = sound::for_the_ear(&src.path);
            let chances = voice::chances(&pcm);
            if let Some(m) = &model {
                let said = listen::hear(&pcm, m, language.as_deref());
                (out.words, out.language, out.from, out.known) =
                    (said.words, said.language, said.from, true);
            }
            out.speech = pace::speech(&pcm, &chances, &out.words);
            cache.put("heard", &on, &to_json(&out));
        }
    }
    if let Some(f) = file {
        let said = listen::from_file(f, language.as_deref().unwrap_or(""));
        (out.words, out.language, out.from, out.known) =
            (said.words, said.language, said.from, true);
    }
    // a listener that heard nothing knows better than a detector that a tune woke up
    out.speech = match (out.known, out.words.is_empty()) {
        (true, true) => vec![],
        (true, false) => pace::worded(out.speech, &out.words),
        _ => out.speech,
    };
    out
}

fn to_json(h: &Heard) -> Value {
    json!({
        "language": h.language,
        "from": h.from,
        "known": h.known,
        "words": h.words.iter().map(|w| json!([w.text, few(w.start), few(w.end), few(w.sure as f64)])).collect::<Vec<_>>(),
        "speech": h.speech.iter().map(|s| json!([few(s.0), few(s.1)])).collect::<Vec<_>>(),
    })
}

fn from_json(v: &Value) -> Option<Heard> {
    let pair = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
    let word = |w: &Value| {
        Some(Word {
            text: w[0].as_str()?.into(),
            start: w[1].as_f64()?,
            end: w[2].as_f64()?,
            sure: w[3].as_f64()? as f32,
        })
    };
    Some(Heard {
        words: v["words"]
            .as_array()?
            .iter()
            .map(word)
            .collect::<Option<_>>()?,
        speech: v["speech"]
            .as_array()?
            .iter()
            .map(pair)
            .collect::<Option<_>>()?,
        language: v["language"].as_str()?.into(),
        from: v["from"].as_str()?.into(),
        known: v["known"].as_bool()?,
    })
}

/// The faces and the cuts of the kept stretches.
fn seen(src: &Source, kept: &[(f64, f64)], cache: &Cache) -> see::Seen {
    // stretches a few seconds apart are read in one go
    let mut runs: Vec<(f64, f64)> = vec![];
    for k in kept {
        match runs.last_mut() {
            Some(r) if k.0 - r.1 < 5.0 => r.1 = k.1,
            _ => runs.push(*k),
        }
    }
    let mut finder: Option<Finder> = None;
    let mut all = see::Seen::default();
    for (from, to) in runs {
        let on = json!({"from": few(from), "to": few(to), "rate": LOOKS});
        let read = |v: &Value| -> Option<see::Seen> {
            let face = |f: &Value| -> Option<Face> {
                let n: Vec<f32> = f
                    .as_array()?
                    .iter()
                    .map(|x| x.as_f64().map(|x| x as f32))
                    .collect::<Option<_>>()?;
                (n.len() == 15).then(|| Face {
                    score: n[0],
                    x: n[1],
                    y: n[2],
                    w: n[3],
                    h: n[4],
                    marks: std::array::from_fn(|i| (n[5 + 2 * i], n[6 + 2 * i])),
                })
            };
            Some(see::Seen {
                looks: v["looks"]
                    .as_array()?
                    .iter()
                    .map(|l| {
                        Some(see::Look {
                            t: l[0].as_f64()?,
                            faces: l[1].as_array()?.iter().map(face).collect::<Option<_>>()?,
                        })
                    })
                    .collect::<Option<_>>()?,
                cuts: v["cuts"]
                    .as_array()?
                    .iter()
                    .map(Value::as_f64)
                    .collect::<Option<_>>()?,
            })
        };
        let part = match cache.get("seen", &on).as_ref().and_then(read) {
            Some(s) => s,
            None => {
                if finder.is_none() {
                    info("looking for the speaker ...");
                }
                let s = see::look(
                    finder.get_or_insert_with(Finder::new),
                    &src.path,
                    src.shown,
                    from,
                    to,
                    LOOKS,
                );
                let face = |f: &Face| -> Value {
                    let mut n = vec![f.score, f.x, f.y, f.w, f.h];
                    n.extend(f.marks.iter().flat_map(|m| [m.0, m.1]));
                    n.into_iter()
                        .map(|v| json!((v * 1e4).round() / 1e4))
                        .collect()
                };
                cache.put(
                    "seen",
                    &on,
                    &json!({
                        "looks": s.looks.iter().map(|l| json!([few(l.t), l.faces.iter().map(face).collect::<Vec<_>>()])).collect::<Vec<_>>(),
                        "cuts": s.cuts.iter().map(|c| few(*c)).collect::<Vec<_>>(),
                    }),
                );
                s
            }
        };
        all.looks.extend(part.looks);
        all.cuts.extend(part.cuts);
    }
    all
}

/// The chosen sentences as parts of the sound, those that follow each other in one.
fn parts(chosen: &[usize], all: &[Sentence], words: &[Word], seconds: f64) -> Vec<Part> {
    let mut out: Vec<(usize, usize)> = vec![];
    for n in chosen {
        match out.last_mut() {
            Some(o) if o.1 + 1 == *n => o.1 = *n,
            _ => out.push((*n, *n)),
        }
    }
    out.into_iter()
        .map(|(a, b)| {
            let (first, last) = (&all[a - 1], &all[b - 1]);
            let before = if first.from > 0 {
                words[first.from - 1].end
            } else {
                0.0
            };
            let after = words.get(last.to).map_or(seconds, |w| w.start);
            // a word's own edges are known to a few hundredths: the middle of the gap is safe
            let middle = |x: f64, y: f64| (x + y) / 2.0;
            Part {
                start: if first.from > 0 {
                    middle(before, first.start).max(first.start - 0.1)
                } else {
                    0.0
                },
                end: if last.to < words.len() {
                    middle(last.end, after).min(last.end + 0.25)
                } else {
                    seconds
                },
                before,
                after,
            }
        })
        .collect()
}

/// `needs_choice`: the clip would be too long, and which words matter is not for a program to say.
fn ask(
    input: &str,
    all: &[Sentence],
    kept: &[(f64, f64)],
    long: f64,
    most: f64,
    only_list: bool,
) -> ! {
    let own = |s: &Sentence| pace::moved_near(s.end, kept) - pace::moved_near(s.start, kept);
    let list: Vec<Value> = all
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"n": i + 1, "start": few(s.start), "end": few(s.end), "seconds": few(own(s)), "text": s.text}))
        .collect();
    let next = ["ffmpeg-skill", "make", "short", input, "--keep", "NUMBERS"];
    let over = long - most;
    let why = format!(
        "without its pauses this is {long:.1} s, {over:.1} s more than {most:.0} s; name the sentences to keep"
    );
    if st().json {
        let mut doc = serde_json::Map::new();
        doc.insert(
            "status".into(),
            json!(if only_list {
                "completed"
            } else {
                "needs_choice"
            }),
        );
        if !only_list {
            doc.insert("exit_code".into(), json!(NEEDS_CHOICE));
            doc.insert(
                "needs".into(),
                json!({"what": "keep", "why": why, "max_seconds": most, "over_seconds": few(over)}),
            );
        }
        doc.insert("seconds".into(), few(long));
        doc.insert("sentences".into(), json!(list));
        doc.insert("next".into(), json!(next));
        println!("{}", ffskill::pretty(&Value::Object(doc)));
    } else {
        for (i, s) in all.iter().enumerate() {
            println!(
                "{:3}  {:6.1} s  {:4.1} s  {}",
                i + 1,
                s.start,
                own(s),
                s.text
            );
        }
        if !only_list {
            eprintln!("{why}: {}", next.join(" "));
        }
    }
    std::process::exit(if only_list { 0 } else { NEEDS_CHOICE });
}

/// Nothing was written: the caller has to choose first.
const NEEDS_CHOICE: i32 = 3;

/// The first of `places` (heights of a band `tall` high, all in parts of the frame) where the band
/// meets no face; the last when all do.
fn free(
    places: &[f64],
    tall: f64,
    faces: &[(u64, Face)],
    span: (u64, u64),
    taken: Option<(f64, f64)>,
) -> f64 {
    let meets = |y: f64| {
        let (a, b) = (y - tall / 2.0, y + tall / 2.0);
        let near: Vec<&Face> = faces
            .iter()
            .filter(|(n, _)| span.0 <= *n && *n < span.1)
            .map(|(_, f)| f)
            .collect();
        // a forehead or a chin just touched is no harm
        let hit = near
            .iter()
            .filter(|f| b.min((f.y + f.h) as f64) - a.max(f.y as f64) > 0.15 * tall)
            .count();
        let other = taken.is_some_and(|(p, q)| b > p && a < q);
        other || 10 * hit > near.len()
    };
    places
        .iter()
        .copied()
        .find(|y| !meets(*y))
        .unwrap_or(places[places.len() - 1])
}

pub fn main() {
    refuse_env("make");
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let mut clock = Clock::start();
    let src = source(&a.input);
    clock.lap("probe");
    let output = text("output")
        .unwrap_or_else(|| ffskill::decision::default_output_ext(&a.input, "short", "mp4"));
    let platform = text("platform").unwrap_or_else(|| "shorts".into());
    let (app_most, safe) = app(&platform);
    let most = a.float("max_seconds").unwrap_or(app_most);
    let lufs = a.float("lufs").unwrap_or(-14.0);
    let asked = text("captions");
    let off = asked.as_deref() == Some("off");
    let cache = Cache::about(&src.path, !a.flag("no_cache"));
    let mut did: Vec<String> = vec![];
    let mut not_done: Vec<Value> = vec![];

    // 1. listen, and look at the same time where the source is short enough to look at all of it
    let look_at_all = src.seconds <= 180.0 && !a.flag("sentences");
    let (h, all_seen) = std::thread::scope(|s| {
        let eyes = look_at_all.then(|| s.spawn(|| seen(&src, &[(0.0, src.seconds)], &cache)));
        let h = heard(&src, asked.as_deref(), &a, &cache);
        (h, eyes.and_then(|e| e.join().ok()))
    });
    clock.lap("listen and look");
    if src.sound && !h.known && !off {
        not_done.push(json!({
            "what": "captions",
            "why": "no speech model is here yet, so the words are not known",
            "run": "ffmpeg-skill setup speech",
        }));
    }
    let words = &h.words;
    let all = sentences::sentences(words, &h.language, 20.0);

    // 2. cut
    let pace = Pace::default();
    let pauses = if a.flag("keep_pauses") {
        Pace {
            longest: f64::INFINITY,
            ..pace
        }
    } else {
        pace
    };
    let whole = if h.speech.is_empty() {
        if src.sound {
            not_done.push(
                json!({"what": "pauses", "why": "nobody speaks in this sound, so nothing was cut"}),
            );
        }
        vec![(0.0, src.seconds)]
    } else if a.flag("keep_pauses") {
        vec![(0.0, src.seconds)]
    } else {
        pace::keep(&h.speech, words, src.seconds, &pauses)
    };
    let length = |k: &[(f64, f64)]| k.iter().map(|x| x.1 - x.0).sum::<f64>();
    let (keep, drop) = (text("keep"), text("drop"));
    if (keep.is_some() || drop.is_some() || a.flag("sentences")) && all.is_empty() {
        die_hint(
            "there are no sentences to choose from: the words of this video are not known",
            if h.known {
                "nothing was heard in it"
            } else {
                "ffmpeg-skill setup speech, or --captions FILE.srt"
            },
        );
    }
    if a.flag("sentences") {
        ask(&a.input, &all, &whole, length(&whole), most, true);
    }
    let chosen: Option<Vec<usize>> = (keep.is_some() || drop.is_some()).then(|| {
        let read = |flag: &str, list: &str| {
            sentences::numbers(list, all.len()).unwrap_or_else(|e| {
                die_hint(
                    format!("{flag} {list}: {e}"),
                    "--sentences lists them, numbered",
                )
            })
        };
        let mut in_: Vec<usize> = keep
            .as_deref()
            .map_or((1..=all.len()).collect(), |k| read("--keep", k));
        in_.sort_unstable();
        in_.dedup();
        if let Some(d) = &drop {
            let out = read("--drop", d);
            in_.retain(|n| !out.contains(n));
        }
        if in_.is_empty() {
            die("--drop leaves no sentence");
        }
        in_
    });
    let keep = match &chosen {
        Some(c) => pace::keep_parts(
            &h.speech,
            words,
            src.seconds,
            &pauses,
            &parts(c, &all, words, src.seconds),
        ),
        None => whole,
    };
    if length(&keep) > most + 0.05 {
        if all.len() > 1 {
            ask(&a.input, &all, &keep, length(&keep), most, false);
        }
        die_hint(
            format!(
                "this is {:.1} s without its pauses, more than the {most:.0} s it may be, and there are no sentences to choose from",
                length(&keep)
            ),
            "cut it first with ffmpeg-skill cut, or raise --max-seconds",
        );
    }
    // to whole frames; two that touch become one
    let last = src.frame(src.seconds).max(1);
    let mut pieces: Vec<(u64, u64)> = vec![];
    for (from, to) in keep {
        let (x, y) = (src.frame(from), src.frame(to).min(last));
        match pieces.last_mut() {
            Some(p) if x <= p.1 => p.1 = p.1.max(y),
            _ if y > x => pieces.push((x, y)),
            _ => {}
        }
    }
    if pieces.is_empty() {
        pieces.push((0, last));
    }
    let kept: Vec<(f64, f64)> = pieces
        .iter()
        .map(|p| (src.time(p.0), src.time(p.1)))
        .collect();
    let frames: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    let taken = src.seconds - src.time(frames);
    if let Some(c) = &chosen {
        did.push(format!("kept {} of {} sentences", c.len(), all.len()));
    }
    if taken > 0.3 {
        did.push(format!(
            "took out {taken:.1} s ({:.1} s became {:.1} s)",
            src.seconds,
            src.time(frames)
        ));
    }

    // 3. look
    let (w, height) = (1080u32, 1920u32);
    let wide = (src.shown.1 as f64 * w as f64 / height as f64 / src.shown.0 as f64).min(1.0);
    let see::Seen { looks, cuts } = all_seen.unwrap_or_else(|| seen(&src, &kept, &cache));
    let mut shots: Vec<Shot> = vec![];
    let mut before = 0;
    for (from, to) in &pieces {
        let mut edges = vec![*from];
        edges.extend(
            cuts.iter()
                .map(|t| src.frame(*t))
                .filter(|n| from < n && n < to),
        );
        edges.push(*to);
        for e in edges.windows(2) {
            let inside = |n: u64| e[0] <= n && n < e[1];
            let mut seen: Vec<(u64, Vec<Face>)> = looks
                .iter()
                .map(|l| (src.frame(l.t), l.faces.clone()))
                .filter(|(n, _)| inside(*n))
                .collect();
            if seen.is_empty() {
                // shorter than the time between two looks: the nearest one tells
                let middle = (e[0] + e[1]) / 2;
                let near = looks.iter().min_by_key(|l| src.frame(l.t).abs_diff(middle));
                seen.extend(near.map(|l| (middle, l.faces.clone())));
            }
            for s in &mut seen {
                s.0 = before + s.0 - from;
            }
            shots.push(Shot {
                from: before + e[0] - from,
                to: before + e[1] - from,
                seen,
            });
        }
        before += to - from;
    }

    // 4. frame
    let path = camera::plan(&shots, wide, src.rate.0 as f64 / src.rate.1 as f64);
    if path.with_face > 0 {
        did.push(format!(
            "kept the face in the frame in {} of {} looks",
            path.in_frame, path.with_face
        ));
    } else {
        not_done.push(json!({"what": "framing", "why": "no face was found, so the frame shows the middle of the picture"}));
    }
    // the faces as they stand in the finished frame
    let in_frame: Vec<(u64, Face)> = shots
        .iter()
        .flat_map(|s| s.seen.iter())
        .flat_map(|(n, faces)| {
            let left = camera::at(&path.moves, *n) as f32;
            faces.iter().map(move |f| {
                let mut f = f.clone();
                (f.x, f.w) = ((f.x - left) / wide as f32, f.w / wide as f32);
                (*n, f)
            })
        })
        .filter(|(_, f)| f.x < 1.0 && f.x + f.w > 0.0)
        .collect();

    clock.lap("plan");

    // 5. captions and title
    let work = make_temp_dir("make-");
    let at = |name: &str| format!("{work}/{name}");
    let frame = captions::Frame {
        width: w,
        height,
        rate: src.rate,
        frames,
    };
    let room = 1.0 - 2.0 * safe.left.max(safe.right);
    let moved: Vec<Word> = words
        .iter()
        .filter(|x| {
            kept.iter()
                .any(|k| x.start < k.1 && k.0 < x.end.max(x.start + 0.01))
        })
        .map(|x| Word {
            start: pace::moved_near(x.start, &kept),
            end: pace::moved_near(x.end, &kept),
            ..x.clone()
        })
        .collect();
    let mut films: Vec<(String, (u32, u32))> = vec![];
    let mut made = None;
    if !off && !moved.is_empty() {
        let size = captions::size_for(&frame, senses::breaks::unspaced(&h.language));
        let look = captions::Look::named(&text("style").unwrap_or_default(), size)
            .unwrap_or_else(|| die("no such caption style"));
        let tall = 2.6 * size as f64 / height as f64;
        let low = 1.0 - safe.bottom - tall / 2.0 - 0.005;
        let middle = free(&[0.68, low, 0.62], tall, &in_frame, (0, frames), None);
        made = captions::draw(
            &moved,
            &h.language,
            &frame,
            &look,
            room,
            middle,
            &at("captions.mov"),
        );
        if let Some(m) = &made {
            films.push((at("captions.mov"), m.at));
            did.push(format!("wrote {} captions from {}", m.pages.len(), h.from));
            if !m.missing.is_empty() {
                note(format!(
                    "no font on this machine has {}: those letters are missing in the captions",
                    m.missing
                ));
            }
        }
    }
    if let Some(t) = text("title") {
        let shown = frame.at(3.0).min(frames);
        let taken = made.as_ref().map(|m| {
            (
                m.letters.1 as f64 / height as f64,
                (m.letters.1 + m.letters.3) as f64 / height as f64,
            )
        });
        let place = |tall: f64| {
            free(
                &[safe.top + tall / 2.0 + 0.01, 0.46, 0.54, 0.24],
                tall,
                &in_frame,
                (0, shown),
                taken,
            )
        };
        let title = captions::title(
            &t,
            &h.language,
            &frame,
            shown,
            room,
            place,
            &at("title.mov"),
        );
        did.push("put the title over the first seconds".into());
        films.push((at("title.mov"), title));
    }

    clock.lap("captions");

    // 6. sound and picture
    let mut measured = None;
    let mut finished = vec![];
    if src.sound {
        let mut n = 0;
        let sample = |f: u64| (src.time(f) * sound::RATE as f64).round() as u64;
        let spans: Vec<(u64, u64)> = pieces
            .iter()
            .map(|(x, y)| {
                // the lengths add up on the finished clip's own clock, so nothing drifts
                let long = sample(n + y - x) - sample(n);
                n += y - x;
                (sample(*x), sample(*x) + long)
            })
            .collect();
        let cut = sound::cut(&src.path, &spans);
        let (level, heard) = sound::deliver(&cut, lufs, -1.0, &work, &at("sound.m4a"));
        match level {
            Some(l) => did.push(format!("set the loudness to {:.1} LUFS", l.lufs)),
            None => not_done
                .push(json!({"what": "loudness", "why": "the sound is too quiet to measure"})),
        }
        measured = level;
        finished = heard;
    }
    clock.lap("sound");
    let crf = a.int("crf").unwrap_or(18).to_string();
    let preset = text("preset").unwrap_or_else(|| "veryfast".into());
    let sound_file = src.sound.then(|| at("sound.m4a"));
    let cmd = encode(
        &src,
        &pieces,
        &path.moves,
        wide,
        &films,
        sound_file,
        (&crf, &preset),
        &output,
    );
    st().duration_hint = Some(src.time(frames));
    // while the picture is encoded, the finished sound is listened to once more: the pauses left are
    // heard in it, not worked out from what was cut
    let listen_again = src.sound && !a.flag("keep_pauses") && !h.speech.is_empty() && !st().dry_run;
    let longest = std::thread::scope(|s| {
        let ear = listen_again.then(|| {
            s.spawn(|| {
                let pcm = sound::thinned(&finished);
                let said = pace::speech(&pcm, &voice::chances(&pcm), &[]);
                said.windows(2).map(|p| p[1].0 - p[0].1).fold(0.0, f64::max)
            })
        });
        run_ffmpeg(cmd, true);
        ear.and_then(|e| e.join().ok())
    });
    if std::env::var("FFMPEG_SKILL_TIMES").is_ok_and(|v| v == "keep") {
        eprintln!(
            "kept {work}: {}",
            st().commands.last().cloned().unwrap_or_default()
        );
        st().temp_dirs.retain(|d| *d != work);
    } else {
        remove_temp_dir(&work);
    }
    clock.lap("encode");

    // 7. check
    let mut conditions = vec![];
    let mut sheet = Value::Null;
    if !st().dry_run {
        let out = probe(&output, Role::Output);
        let v = &out["video"];
        let got = out["duration"].as_f64().unwrap_or(0.0);
        // `got` null is "not measured", and never a pass
        let mut say = |name: &str, want: Value, got: Value, ok: bool| {
            let result = match (&got, ok) {
                (Value::Null, _) => "not measured",
                (_, true) => "pass",
                _ => "fail",
            };
            conditions.push(json!({"name": name, "want": want, "got": got, "result": result}));
        };
        say(
            "frame",
            json!("1080x1920"),
            json!(format!("{}x{}", v["width"], v["height"])),
            v["width"] == 1080 && v["height"] == 1920,
        );
        say(
            "max_seconds",
            json!(most),
            few(got),
            got <= most + 0.05 && (got - src.time(frames)).abs() < 0.15,
        );
        if src.sound {
            // measured on the encoded track, which the clip then holds as it is
            match measured {
                Some(l) => {
                    say(
                        "loudness",
                        json!(lufs),
                        few(l.lufs),
                        (l.lufs - lufs).abs() <= 1.0,
                    );
                    say("true_peak", json!(-1.0), few(l.peak), l.peak <= -1.0);
                }
                None => say("loudness", json!(lufs), Value::Null, false),
            }
            if let Some(longest) = longest {
                say("longest_pause", json!(0.6), few(longest), longest <= 0.6);
            }
        }
        if path.with_face > 0 {
            let part = path.in_frame as f64 / path.with_face as f64;
            say("face_in_frame", json!(1.0), few(part), part >= 0.98);
        }
        if let Some(m) = &made {
            let (x, y, cw, ch) = m.letters;
            let (fw, fh) = (w as f64, height as f64);
            let clear = x as f64 >= safe.left * fw - 1.0
                && (x + cw) as f64 <= (1.0 - safe.right.min(safe.left * 2.5)) * fw + 1.0
                && y as f64 >= safe.top * fh
                && (y + ch) as f64 <= (1.0 - safe.bottom) * fh + 1.0;
            say(
                "captions",
                json!("clear of the app's buttons"),
                json!({"x": x, "y": y, "width": cw, "height": ch}),
                clear,
            );
        }
        if !a.flag("no_picture") {
            let name = format!("{}.png", ffskill::captions::splitext_root(&output));
            ffskill::runner::refuse_existing_outputs(std::slice::from_ref(&name));
            let moment = src.time(pieces[0].0 + (pieces[0].1 - pieces[0].0) / 2);
            let shown = picture::Shown {
                source: &src.path,
                size: src.shown,
                seconds: src.seconds,
                result: &output,
                result_seconds: got,
                kept: &kept,
                moment,
                window: (wide < 1.0).then(|| {
                    (
                        camera::at(&path.moves, (pieces[0].1 - pieces[0].0) / 2),
                        wide,
                    )
                }),
                language: &h.language,
                lines: did.clone(),
            };
            if picture::draw(&shown, &name).is_some() {
                sheet = json!(name);
            }
        }
    }
    let passed = !conditions.is_empty() && conditions.iter().all(|c| c["result"] == "pass");
    clock.lap("check and picture");
    if a.flag("details") {
        let mut extra = vec![
            ("job".to_string(), json!("short")),
            ("passed".into(), json!(passed)),
            ("did".into(), json!(did)),
            ("not_done".into(), json!(not_done)),
            ("conditions".into(), json!(conditions)),
            ("picture".into(), sheet),
            ("platform".into(), json!(platform)),
            ("source_seconds".into(), few(src.seconds)),
            (
                "kept".into(),
                json!(
                    kept.iter()
                        .map(|(x, y)| json!([few(*x), few(*y)]))
                        .collect::<Vec<_>>()
                ),
            ),
        ];
        if h.known {
            extra.push(("language".into(), json!(h.language)));
            extra.push(("sentences".into(), json!(all.len())));
        }
        if let Some(m) = &made {
            extra.push((
                "captions".into(),
                json!(
                    m.pages
                        .iter()
                        .map(|p| json!([few(p.start), few(p.end), p.text()]))
                        .collect::<Vec<_>>()
                ),
            ));
        }
        st().json = true;
        emit(&output, extra);
        return;
    }
    answer(
        &output,
        src.time(frames),
        passed,
        &did,
        &not_done,
        &conditions,
        &sheet,
    );
}

/// The result in as few words as tell it: what was made, whether every check passed, what was done,
/// and only what needs a look. `--details` has the rest.
fn answer(
    output: &str,
    seconds: f64,
    passed: bool,
    did: &[String],
    not_done: &[Value],
    conditions: &[Value],
    sheet: &Value,
) {
    let dry = st().dry_run;
    let odd: Vec<&Value> = conditions
        .iter()
        .filter(|c| c["result"] != "pass")
        .collect();
    let notes = st().notes.clone();
    if st().json {
        let mut doc = serde_json::Map::new();
        doc.insert("status".into(), json!("completed"));
        doc.insert("output".into(), json!(output));
        doc.insert("seconds".into(), few(seconds));
        if dry {
            doc.insert("dry_run".into(), json!(true));
        } else {
            doc.insert("passed".into(), json!(passed));
        }
        doc.insert("did".into(), json!(did));
        for (k, v) in [
            ("not_done", json!(not_done)),
            ("not_passed", json!(odd)),
            ("notes", json!(notes)),
        ] {
            if v.as_array().is_some_and(|a| !a.is_empty()) {
                doc.insert(k.into(), v);
            }
        }
        if !sheet.is_null() {
            doc.insert("picture".into(), sheet.clone());
        }
        println!("{}", Value::Object(doc));
        return;
    }
    println!("{output}");
    let checks = match (dry, odd.len()) {
        (true, _) => "nothing written (dry run)".into(),
        (_, 0) => format!("all {} checks passed", conditions.len()),
        (_, n) => format!("{n} of {} checks did not pass", conditions.len()),
    };
    eprintln!("1080x1920, {seconds:.1} s, {checks}");
    for d in did {
        eprintln!("- {d}");
    }
    for c in odd {
        eprintln!(
            "! {}: {} (wanted {})",
            c["name"].as_str().unwrap_or(""),
            c["got"],
            c["want"]
        );
    }
    for n in not_done {
        let run = n["run"]
            .as_str()
            .map_or(String::new(), |r| format!(" -> {r}"));
        eprintln!(
            "! no {}: {}{run}",
            n["what"].as_str().unwrap_or(""),
            n["why"].as_str().unwrap_or("")
        );
    }
    if let Some(p) = sheet.as_str() {
        eprintln!("before and after: {p}");
    }
}

/// The one encode: the kept pieces, framed, with the films laid over them and the sound beside.
#[allow(clippy::too_many_arguments)]
fn encode(
    src: &Source,
    pieces: &[(u64, u64)],
    moves: &[Move],
    wide: f64,
    films: &[(String, (u32, u32))],
    sound: Option<String>,
    (crf, preset): (&str, &str),
    output: &str,
) -> Vec<String> {
    let (w, h) = (1080, 1920);
    let first = pieces[0].0;
    let frames: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    let rate = format!("{}/{}", src.rate.0, src.rate.1);
    let choose = sum(pieces
        .iter()
        .map(|(x, y)| format!("between(n,{},{})", x - first, y - 1 - first)));
    let square = square_pixels(&src.meta["video"]);
    let square = if square.is_empty() {
        String::new()
    } else {
        format!("{square},")
    };
    let colours = "out_color_matrix=bt709:out_range=tv";
    let window = if wide >= 1.0 {
        // narrower than 9:16 already: the height gives
        format!("crop=iw:floor(iw*{h}/{w}/2)*2,scale={w}:{h}:flags=lanczos:{colours}")
    } else if moves.iter().any(|m| m.x0 != m.x1) {
        // scaled before it is cropped, so a slow move goes by single pixels
        let full = (src.shown.0 as f64 * h as f64 / src.shown.1 as f64 / 2.0).round() * 2.0;
        format!(
            "scale={}:{h}:flags=lanczos:{colours},crop={w}:{h}:x='{}':y=0",
            number(full),
            left_edge(moves, full)
        )
    } else {
        let cw = (src.shown.0 as f64 * wide / 2.0).round() * 2.0;
        format!(
            "crop={}:{}:x='{}':y=0,scale={w}:{h}:flags=lanczos:{colours}",
            number(cw),
            src.shown.1 / 2 * 2,
            left_edge(moves, src.shown.0 as f64)
        )
    };
    let mut graph = format!(
        "[0:V:0]{square}fps={rate}:start_time=0,select='{choose}',setpts=N*{}/({}*TB),{window},setsar=1,format=yuv420p[p0]",
        src.rate.1, src.rate.0
    );
    let mut input = 1 + usize::from(sound.is_some());
    for (i, (_, (x, y))) in films.iter().enumerate() {
        graph.push_str(&format!(
            ";[{input}:v:0]scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[f{i}];[p{i}][f{i}]overlay={x}:{y}:eof_action=pass:format=yuv420[p{}]",
            i + 1
        ));
        input += 1;
    }
    let mut cmd = ffmpeg_base();
    if first > 0 {
        cmd.extend(["-ss".into(), format!("{:.6}", src.time(first))]);
    }
    let last_used = pieces[pieces.len() - 1].1;
    cmd.extend([
        "-t".into(),
        format!("{:.6}", src.time(last_used - first) + 0.5),
    ]);
    cmd.extend(["-i".into(), src.path.clone()]);
    for f in sound.iter().chain(films.iter().map(|f| &f.0)) {
        cmd.extend(["-i".into(), f.clone()]);
    }
    cmd.extend([
        "-filter_complex".into(),
        graph,
        "-map".into(),
        format!("[p{}]", films.len()),
    ]);
    if sound.is_some() {
        cmd.extend(["-map", "1:a:0", "-c:a", "copy"].map(String::from));
    }
    cmd.extend(
        [
            "-c:v",
            "libx264",
            "-crf",
            crf,
            "-preset",
            preset,
            "-profile:v",
            "high",
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-r",
            &rate,
            "-frames:v",
            &frames.to_string(),
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            output,
        ]
        .map(String::from),
    );
    cmd
}
