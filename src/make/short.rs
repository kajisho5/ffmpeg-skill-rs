//! `make short`: someone talking becomes a vertical clip people watch to the end.
//!
//! 1. Listen: where is speech, which words, when.
//! 2. Cut: pauses come down to a breath.
//! 3. Look: where is the speaker's face, where do shots change.
//! 4. Frame: a 9:16 window that keeps the face inside.
//! 5. Write the captions as a film of their own.
//! 6. Encode once: picture, captions and sound together.
//! 7. Check the written file.

use super::{captions, listen, sound};
use ffskill::analysis::{display_size, square_pixels};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use ffskill::decision::fps_value;
use ffskill::emit::emit;
use ffskill::probe::{Role, probe};
use ffskill::runner::{ffmpeg_base, make_temp_dir, refuse_env, remove_temp_dir, run_ffmpeg};
use ffskill::see;
use ffskill::state::{die, die_hint, info, note, st};
use senses::camera::{self, Move, Shot};
use senses::faces::Finder;
use senses::pace::{self, Pace};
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
            "medium",
        ),
    ];
    o.extend(common(18));
    o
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

pub fn main() {
    refuse_env("make");
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let src = source(&a.input);
    let output = text("output")
        .unwrap_or_else(|| ffskill::decision::default_output_ext(&a.input, "short", "mp4"));
    let platform = text("platform").unwrap_or_else(|| "shorts".into());
    let lufs = a.float("lufs").unwrap_or(-14.0);
    if !(-30.0..=-5.0).contains(&lufs) {
        die_hint(
            format!("--lufs {lufs} is not a loudness to deliver"),
            "-14 is what the apps play at",
        );
    }
    let mut did: Vec<String> = vec![];
    let mut not_done: Vec<Value> = vec![];

    // 1. listen
    let asked = text("captions");
    let off = asked.as_deref() == Some("off");
    let language = text("language");
    let (mut pcm, mut chances) = (vec![], vec![]);
    if src.sound {
        pcm = sound::for_the_ear(&src.path);
        chances = voice::chances(&pcm);
    }
    let said = match &asked {
        Some(file) if !off => Some(listen::from_file(file, language.as_deref().unwrap_or(""))),
        _ if !src.sound => None,
        _ => match listen::model(a.str("model").as_deref()) {
            Some(m) => Some(listen::hear(&pcm, &m, language.as_deref())),
            None => {
                if !off {
                    not_done.push(json!({
                        "what": "captions",
                        "why": "no speech model is here yet, so the words are not known",
                        "run": "ffmpeg-skill setup speech",
                    }));
                }
                None
            }
        },
    };
    let words: Vec<Word> = said.as_ref().map(|s| s.words.clone()).unwrap_or_default();

    // 2. cut
    let speech = pace::worded(pace::speech(&pcm, &chances, &words), &words);
    let keep = if a.flag("keep_pauses") || speech.is_empty() {
        if src.sound && speech.is_empty() {
            not_done.push(
                json!({"what": "pauses", "why": "nobody speaks in this sound, so nothing was cut"}),
            );
        }
        vec![(0.0, src.seconds)]
    } else {
        pace::keep(&speech, &words, src.seconds, &Pace::default())
    };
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
    if pieces.len() > 1 || taken > 0.3 {
        did.push(format!(
            "cut {:.1} s of silence in {} places",
            taken,
            pieces.len() + 1
        ));
    }

    // 3. look
    let (w, h) = (1080u32, 1920u32);
    let wide = (src.shown.1 as f64 * w as f64 / h as f64 / src.shown.0 as f64).min(1.0);
    info("looking for the speaker ...");
    let finder = Finder::new();
    let mut looks: Vec<see::Look> = vec![];
    let mut cuts: Vec<f64> = vec![];
    // kept pieces a few seconds apart are read in one go
    let mut runs: Vec<(f64, f64)> = vec![];
    for k in &kept {
        match runs.last_mut() {
            Some(r) if k.0 - r.1 < 5.0 => r.1 = k.1,
            _ => runs.push(*k),
        }
    }
    for (from, to) in &runs {
        let seen = see::look(&finder, &src.path, src.shown, *from, *to, LOOKS);
        looks.extend(seen.looks);
        cuts.extend(seen.cuts);
    }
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
            let mut seen: Vec<(u64, Vec<_>)> = looks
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
            "kept the speaker's face in the frame in {} of {} looks",
            path.in_frame, path.with_face
        ));
    } else {
        not_done.push(json!({"what": "framing", "why": "no face was found, so the frame shows the middle of the picture"}));
    }

    // 5. captions
    let work = make_temp_dir("make-");
    let at = |name: &str| format!("{work}/{name}");
    let frame = captions::Frame {
        width: w,
        height: h,
        rate: src.rate,
        frames,
    };
    let moved: Vec<Word> = words
        .iter()
        .map(|x| Word {
            start: pace::moved_near(x.start, &kept),
            end: pace::moved_near(x.end, &kept),
            ..x.clone()
        })
        .collect();
    let spoken = said
        .as_ref()
        .map(|s| s.language.clone())
        .unwrap_or_default();
    let mut made = None;
    if !off && !moved.is_empty() {
        let size = captions::size_for(&frame, senses::breaks::unspaced(&spoken));
        let look = captions::Look::named(&text("style").unwrap_or_default(), size)
            .unwrap_or_else(|| die("no such caption style"));
        made = captions::draw(
            &moved,
            &spoken,
            &frame,
            &look,
            0.70,
            0.68,
            &at("captions.mov"),
        );
        if let Some(m) = &made {
            did.push(format!(
                "wrote {} captions from {}",
                m.pages.len(),
                said.as_ref().map_or("", |s| s.from.as_str())
            ));
            if !m.missing.is_empty() {
                note(format!(
                    "no font on this machine has {}: those letters are missing in the captions",
                    m.missing
                ));
            }
        }
    }

    // 6. sound and picture
    if src.sound {
        info("cutting the sound ...");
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
        sound::cut(&src.path, &spans, &at("sound.wav"));
        if sound::deliver(&at("sound.wav"), lufs, -1.0, &at("sound.m4a")).is_none() {
            not_done.push(json!({"what": "loudness", "why": "the sound is too quiet to measure"}));
        }
    }
    let first = pieces[0].0;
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
    let moving = path.moves.iter().any(|m| m.x0 != m.x1);
    let colours = "out_color_matrix=bt709:out_range=tv";
    let window = if wide >= 1.0 {
        // narrower than 9:16 already: the height gives
        format!("crop=iw:floor(iw*{h}/{w}/2)*2,scale={w}:{h}:flags=lanczos:{colours}")
    } else if moving {
        let full = (src.shown.0 as f64 * h as f64 / src.shown.1 as f64 / 2.0).round() * 2.0;
        format!(
            "scale={}:{h}:flags=lanczos:{colours},crop={w}:{h}:x='{}':y=0",
            number(full),
            left_edge(&path.moves, full)
        )
    } else {
        let cw = (src.shown.0 as f64 * wide / 2.0).round() * 2.0;
        format!(
            "crop={}:{}:x='{}':y=0,scale={w}:{h}:flags=lanczos:{colours}",
            number(cw),
            src.shown.1 / 2 * 2,
            left_edge(&path.moves, src.shown.0 as f64)
        )
    };
    let mut graph = format!(
        "[0:V:0]{square}fps={rate}:start_time=0,select='{choose}',setpts=N*{}/({}*TB),{window},setsar=1,format=yuv420p",
        src.rate.1, src.rate.0
    );
    let film = 1 + usize::from(src.sound);
    if let Some(m) = &made {
        graph.push_str(&format!(
            "[p];[{film}:v:0]scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[c];[p][c]overlay={}:{}:eof_action=pass:format=yuv420",
            m.at.0, m.at.1
        ));
    }
    graph.push_str("[v]");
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
    if src.sound {
        cmd.extend(["-i".into(), at("sound.m4a")]);
    }
    if made.is_some() {
        cmd.extend(["-i".into(), at("captions.mov")]);
    }
    cmd.extend(["-filter_complex".into(), graph, "-map".into(), "[v]".into()]);
    if src.sound {
        cmd.extend(["-map", "1:a:0", "-c:a", "copy"].map(String::from));
    }
    let crf = a.int("crf").unwrap_or(18);
    cmd.extend(
        [
            "-c:v",
            "libx264",
            "-crf",
            &crf.to_string(),
            "-preset",
            &text("preset").unwrap_or_else(|| "medium".into()),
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
            &output,
        ]
        .map(String::from),
    );
    st().duration_hint = Some(src.time(frames));
    run_ffmpeg(cmd, true);

    // 7. check
    let mut conditions = vec![];
    if !st().dry_run {
        let out = probe(&output, Role::Output);
        let v = &out["video"];
        let got = out["duration"].as_f64().unwrap_or(0.0);
        let mut say = |name: &str, want: Value, got: Value, ok: bool| {
            conditions.push(json!({"name": name, "want": want, "got": got, "result": if ok { "pass" } else { "fail" }}));
        };
        say(
            "frame",
            json!("1080x1920"),
            json!(format!("{}x{}", v["width"], v["height"])),
            v["width"] == 1080 && v["height"] == 1920,
        );
        say(
            "seconds",
            json!(src.time(frames)),
            json!(got),
            (got - src.time(frames)).abs() < 0.1,
        );
        if src.sound
            && let Some((i, p)) = sound::loudness(&output, "")
        {
            say("loudness", json!(lufs), json!(i), (i - lufs).abs() <= 1.0);
            say("true_peak", json!(-1.0), json!(p), p <= -1.0);
        }
        if path.with_face > 0 {
            let part = path.in_frame as f64 / path.with_face as f64;
            say(
                "face_in_frame",
                json!(1.0),
                json!((part * 1000.0).round() / 1000.0),
                part >= 0.98,
            );
        }
    }
    remove_temp_dir(&work);
    let passed = !conditions.is_empty() && conditions.iter().all(|c| c["result"] == "pass");
    let mut extra = vec![
        ("job".to_string(), json!("short")),
        ("platform".into(), json!(platform)),
        ("passed".into(), json!(passed)),
        ("did".into(), json!(did)),
        ("not_done".into(), json!(not_done)),
        ("conditions".into(), json!(conditions)),
        (
            "kept".into(),
            json!(
                kept.iter()
                    .map(|(x, y)| json!([round3(*x), round3(*y)]))
                    .collect::<Vec<_>>()
            ),
        ),
        ("source_seconds".into(), json!(round3(src.seconds))),
    ];
    if let Some(m) = &made {
        extra.push(("language".into(), json!(spoken)));
        extra.push((
            "captions".into(),
            json!(
                m.pages
                    .iter()
                    .map(|p| json!([round3(p.start), round3(p.end), p.text()]))
                    .collect::<Vec<_>>()
            ),
        ));
        let (x, y, cw, ch) = m.letters;
        extra.push((
            "caption_box".into(),
            json!({"x": x, "y": y, "width": cw, "height": ch}),
        ));
    }
    emit(&output, extra);
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
